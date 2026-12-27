//! Calendars of a Microsoft 365 or Outlook account, through Microsoft Graph.
//!
//! Microsoft picks the ids of events. The app names a new one by itself and gives that name along as `transactionId`,
//! which every list repeats, so the name finds the event and a second attempt creates no second event.

mod access;
mod translate;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use access::Access;
use app::sync::{Credential, Fault, Found, Listing, Look, Offered, Place, Proposal, Provider, Resource};
use chrono::{DateTime, Days, NaiveDate, NaiveTime, SecondsFormat, TimeDelta, Utc};
use domain::Text;
use futures_util::stream::{self, StreamExt, TryStreamExt};
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, Method, Url};
use serde_json::{Map, Value, json};
use translate::{Changes, Extra, MARK, Original, REMINDERS, Single, changes, original, string, text};
use tokio::sync::Semaphore;
use uuid::Uuid;

pub use access::{Keys, SCOPES};

/// The name of the provider in an account.
pub const MICROSOFT: &str = "microsoft365";
const LARGEST_ANSWER: usize = 32 * 1024 * 1024;
const LARGEST_EVENT: usize = 1 << 20;
const MOST_EVENTS: usize = 50_000;
const MOST_CALENDARS: usize = 200;
/// Microsoft takes four requests at the same time for one mailbox.
const ROOM: usize = 4;
const AT_ONCE: usize = 3;
/// Events on a page, with all they say and with their versions only.
const FULL_PAGE: usize = 100;
const PAGE: usize = 1000;
/// Pages overlap, so an event deleted meanwhile does not push another one out of sight.
const OVERLAP: usize = 20;
/// Tells names of this app from those of others.
const HOME: &str = "microsoft:";
const OURS: &str = "trinday-";
const FIELDS: &str = "id,changeKey,transactionId,type,subject,body,start,end,originalStartTimeZone,location,isAllDay,showAs,sensitivity,isReminderOn,reminderMinutesBeforeStart,attendees,organizer,isOrganizer,responseStatus,recurrence,isCancelled,isOnlineMeeting,onlineMeetingProvider,onlineMeeting,lastModifiedDateTime";

pub struct Microsoft {
    api: Url,
    client: Client,
    access: Access,
    known: Mutex<Known>,
}

/// It can always be read again.
#[derive(Default)]
struct Known {
    /// By account and calendar.
    calendars: HashMap<(String, String), Extra>,
    /// The ids of events that got their name here, by account, calendar and name.
    ids: HashMap<(String, String, Uuid), String>,
    /// How many more requests each account may have at the same time.
    room: HashMap<String, Arc<Semaphore>>,
}

/// A slash would end the name in a path.
fn file(id: &str) -> String {
    id.replace('/', "~")
}
fn calendar_of(path: &str) -> Option<&str> {
    path.strip_suffix('/').filter(|id| !id.is_empty() && !id.contains('/'))
}
/// Calendar and name of an event.
fn split(path: &str) -> Option<(&str, &str)> {
    let (calendar, file) = path.rsplit_once('/')?;
    Some((calendar, file.strip_suffix(".ics")?)).filter(|(calendar, name)| !calendar.is_empty() && !name.is_empty())
}
/// The name this app gave an event.
fn ours(item: &Value) -> Option<Uuid> {
    Uuid::try_parse(string(item, "transactionId").strip_prefix(OURS)?).ok()
}
fn account(credential: &Credential) -> String {
    credential.account.expose().to_lowercase()
}

fn look(calendar: &str, name: &str, item: &Value, extra: &Extra) -> Look {
    // Without a text it counts as one that cannot be shown, and the others go on.
    let raw = text(item, name, extra).filter(|raw| raw.len() <= LARGEST_EVENT).unwrap_or_default();
    Look::Is(Resource { path: format!("{calendar}/{name}.ics"), etag: string(item, "changeKey").into(), raw: Text::from(raw.as_str()) })
}

fn own_properties() -> String {
    format!("singleValueExtendedProperties($filter=id eq '{MARK}' or id eq '{REMINDERS}')")
}

/// The colours that a calendar can have there without a value of its own.
fn color(calendar: &Value) -> Option<String> {
    let own = string(calendar, "hexColor");
    if own.len() == 7 && own.starts_with('#') {
        return Some(own.to_lowercase());
    }
    let named = match string(calendar, "color") {
        "lightBlue" => "#a6d1f5",
        "lightGreen" => "#87d28e",
        "lightOrange" => "#fcab73",
        "lightGray" => "#c0c0c0",
        "lightYellow" => "#f5e06a",
        "lightTeal" => "#4adacc",
        "lightPink" => "#f08cc0",
        "lightBrown" => "#cba287",
        "lightRed" => "#f88c9b",
        _ => return None,
    };
    Some(named.into())
}

impl Microsoft {
    pub fn new(keys: Keys) -> Result<Self, &'static str> {
        let client = Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(30));
        Ok(Self {
            api: Url::parse(&keys.api).map_err(|_| "the address of Microsoft Graph is wrong")?,
            client: client.build().map_err(|_| "no connection possible")?,
            access: Access::new(keys),
            known: Mutex::default(),
        })
    }

    async fn send(&self, credential: &Credential, method: Method, path: &[&str], query: &[(&str, String)], body: Option<Value>) -> Result<Value, Fault> {
        let mut url = self.api.clone();
        // Ids are escaped one by one, so none of them can lead anywhere else.
        url.path_segments_mut().map_err(|()| Fault::Refused)?.pop_if_empty().push("me").extend(path);
        let room = self.lock().room.entry(account(credential)).or_insert_with(|| Arc::new(Semaphore::new(ROOM))).clone();
        let _room = room.acquire().await.map_err(|_| Fault::Later(None))?;
        // A token can be taken back before it ends. Then a fresh one tells whether the user is still signed in.
        for fresh in [false, true] {
            let token = self.access.token(credential, fresh).await?;
            let mut request = self.client.request(method.clone(), url.clone()).bearer_auth(token.expose()).query(query);
            // Ids that stay the same when an event moves, and texts without markup.
            request = request.header("Prefer", "IdType=\"ImmutableId\"").header("Prefer", "outlook.body-content-type=\"text\"");
            if let Some(body) = &body {
                request = request.json(body);
            }
            let mut answer = request.send().await.map_err(|_| Fault::Later(None))?;
            let status = answer.status().as_u16();
            let after = answer.headers().get(RETRY_AFTER).and_then(|after| after.to_str().ok()?.trim().parse().ok()).map(Duration::from_secs);
            let mut body = vec![];
            while let Some(part) = answer.chunk().await.map_err(|_| Fault::Later(None))? {
                if body.len() + part.len() > LARGEST_ANSWER {
                    return Err(Fault::Later(None));
                }
                body.extend_from_slice(&part);
            }
            return match status {
                200..=299 if body.is_empty() => Ok(Value::Null),
                200..=299 => serde_json::from_slice(&body).map_err(|_| Fault::Later(None)),
                401 if !fresh => continue,
                401 => Err(Fault::SignIn),
                404 | 410 => Err(Fault::Missing),
                409 | 412 => Err(Fault::Changed),
                408 | 429 | 500..=599 => Err(Fault::Later(after)),
                _ => Err(Fault::Refused),
            };
        }
        Err(Fault::SignIn)
    }

    async fn get(&self, credential: &Credential, path: &[&str], query: &[(&str, String)]) -> Result<Value, Fault> {
        self.send(credential, Method::GET, path, query, None).await
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn remember(&self, credential: &Credential, calendar: &str, name: Uuid, id: &str) {
        let mut known = self.lock();
        if known.ids.len() > 200_000 {
            known.ids.clear();
        }
        known.ids.insert((account(credential), calendar.to_owned(), name), id.to_owned());
    }

    /// All events of a calendar, each as itself or as a series.
    async fn events(&self, credential: &Credential, calendar: &str, size: usize, query: &[(&str, String)]) -> Result<Vec<Value>, Fault> {
        let (mut found, mut seen, mut skip) = (vec![], HashSet::new(), 0);
        loop {
            // In an order that does not change, with new ones at the end.
            let mut query = query.to_vec();
            query.extend([("$orderby", "createdDateTime".into()), ("$top", size.to_string()), ("$skip", skip.to_string())]);
            let mut page = self.get(credential, &["calendars", calendar, "events"], &query).await?;
            let more = page["@odata.nextLink"].is_string();
            let Value::Array(items) = page["value"].take() else { return Err(Fault::Later(None)) };
            // A page with nothing new would come again and again.
            let step = items.len().saturating_sub(OVERLAP);
            found.extend(items.into_iter().filter(|item| seen.insert(string(item, "id").to_owned())));
            if found.len() > MOST_EVENTS {
                return Err(Fault::Refused);
            }
            if !more {
                break;
            }
            if step == 0 {
                return Err(Fault::Later(None));
            }
            skip += step;
        }
        let mut named = HashSet::new();
        for item in &found {
            // A copy of an event has its name as well, and is younger.
            if let Some(name) = ours(item).filter(|name| named.insert(*name)) {
                self.remember(credential, calendar, name, string(item, "id"));
            }
        }
        Ok(found)
    }

    /// The id behind a name. After a start of the server only a list knows it.
    async fn id(&self, credential: &Credential, calendar: &str, name: &str) -> Result<Option<String>, Fault> {
        let Some(name) = Uuid::try_parse(name).ok() else { return Ok(Some(name.replace('~', "/"))) };
        let key = (account(credential), calendar.to_owned(), name);
        let known = self.lock().ids.get(&key).cloned();
        if known.is_some() {
            return Ok(known);
        }
        self.events(credential, calendar, PAGE, &[("$select", "id,transactionId".into())]).await?;
        Ok(self.lock().ids.get(&key).cloned())
    }

    /// An event with all its changed and cancelled dates. What is selected holds for the changed dates too.
    async fn event(&self, credential: &Credential, calendar: &str, id: &str) -> Result<Option<Value>, Fault> {
        let query = [("$select", format!("{FIELDS},occurrenceId,originalStart,cancelledOccurrences,exceptionOccurrences")), ("$expand", format!("exceptionOccurrences,{}", own_properties()))];
        match self.get(credential, &["calendars", calendar, "events", id], &query).await {
            Err(Fault::Missing) => Ok(None),
            item => item.map(Some),
        }
    }

    async fn extra(&self, place: &Place, calendar: &str) -> Result<Extra, Fault> {
        // The main address can change while the account stays connected under the one before.
        let me = place.home.strip_prefix(HOME).filter(|me| !me.is_empty()).map_or_else(|| account(&place.credential), Into::into);
        let key = (me, calendar.to_owned());
        let known = self.lock().calendars.get(&key).cloned();
        if let Some(extra) = known {
            return Ok(extra);
        }
        let entry = self.get(&place.credential, &["calendars", calendar], &[]).await?;
        Ok(self.keep(&key.0, calendar, &entry))
    }

    fn keep(&self, me: &str, calendar: &str, entry: &Value) -> Extra {
        let extra = Extra { me: me.to_owned(), main: owner(entry) == me };
        let mut known = self.lock();
        if known.calendars.len() > 10_000 {
            known.calendars.clear();
        }
        known.calendars.insert((me.to_owned(), calendar.to_owned()), extra.clone());
        extra
    }
}

fn owner(calendar: &Value) -> String {
    string(&calendar["owner"], "address").to_lowercase()
}

impl Provider for Microsoft {
    /// Nobody types in access to Microsoft. It comes from signing in there.
    fn login(&self, _: &str, _: &str, _: &str) -> Option<(String, String)> {
        None
    }

    fn renewed(&self, credential: &Credential) -> Option<Text> {
        self.access.renewed(credential)
    }

    async fn find(&self, credential: &Credential, _: Option<&str>) -> Result<Found, Fault> {
        let mut answer = self.get(credential, &["calendars"], &[("$top", MOST_CALENDARS.to_string())]).await?;
        let complete = !answer["@odata.nextLink"].is_string();
        let Value::Array(items) = answer["value"].take() else { return Err(Fault::Later(None)) };
        let main = items.iter().find(|item| item["isDefaultCalendar"] == true).map(owner).filter(|main| !main.is_empty()).ok_or(Fault::Later(None))?;
        let calendars = items.iter().filter(|item| !string(item, "id").is_empty() && !string(item, "id").contains('/')).map(|item| {
            let id = string(item, "id");
            let extra = self.keep(&main, id, item);
            Offered {
                path: format!("{id}/"),
                name: string(item, "name").into(),
                color: color(item),
                writable: item["canEdit"] == true,
                shared: !extra.main,
                // Birthdays and holidays are the own ones of everyone too, but nobody can change them.
                wanted: extra.main && item["canEdit"] == true,
                calls: item["allowedOnlineMeetingProviders"].as_array().is_none_or(|all| all.iter().any(|one| one == translate::TEAMS)),
                // Microsoft does not say here whether anything changed, so every sync asks.
                marker: None,
            }
        });
        Ok(Found { calendars: calendars.collect(), home: format!("{HOME}{main}"), addresses: Some(vec![main]), complete })
    }

    /// Always everything there is. The first time with what it says, later only which version it has.
    async fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> Result<Listing, Fault> {
        let id = calendar_of(calendar).ok_or(Fault::Missing)?;
        let extra = self.extra(place, id).await?;
        let events = match since {
            None => self.events(&place.credential, id, FULL_PAGE, &[("$select", FIELDS.into()), ("$expand", own_properties())]).await?,
            Some(_) => self.events(&place.credential, id, PAGE, &[("$select", "id,changeKey,transactionId".into())]).await?,
        };
        let mut listing = Listing { items: vec![], gone: vec![], marker: Some("seen".into()), complete: true, known: vec![] };
        for item in events {
            // Someone may have copied an event together with its name.
            let own = ours(&item).filter(|name| self.lock().ids.get(&(account(&place.credential), id.to_owned(), *name)).is_some_and(|id| id == string(&item, "id")));
            let name = own.map_or_else(|| file(string(&item, "id")), |name| name.to_string());
            listing.items.push((format!("{id}/{name}.ics"), Some(string(&item, "changeKey").to_owned())));
            // The list does not tell which dates of a series are different.
            if since.is_none() && !item["recurrence"].is_object() && let Look::Is(resource) = look(id, &name, &item, &extra) {
                listing.known.push(resource);
            }
        }
        Ok(listing)
    }

    async fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
        let calendar = calendar_of(calendar).ok_or(Fault::Missing)?;
        let extra = &self.extra(place, calendar).await?;
        let one = |path: &String| {
            let path = path.clone();
            async move {
                let Some((_, name)) = split(&path).filter(|(of, _)| *of == calendar) else { return Ok(Look::Gone) };
                let Some(id) = self.id(&place.credential, calendar, name).await? else { return Ok(Look::Gone) };
                Ok(self.event(&place.credential, calendar, &id).await?.map_or(Look::Gone, |item| look(calendar, name, &item, extra)))
            }
        };
        stream::iter(paths.iter().map(one).collect::<Vec<_>>()).buffered(AT_ONCE).try_collect().await
    }

    async fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
        let (calendar, name) = split(path).ok_or(Fault::Refused)?;
        let credential = &place.credential;
        let extra = self.extra(place, calendar).await?;
        let Some(etag) = etag else { return self.create(credential, calendar, name, &extra, raw).await };
        let id = self.id(credential, calendar, name).await?.ok_or(Fault::Missing)?;
        let item = self.event(credential, calendar, &id).await?.ok_or(Fault::Missing)?;
        // Microsoft takes no conditions, so this is as close as it gets.
        if string(&item, "changeKey") != etag {
            return Err(Fault::Changed);
        }
        let mut changed = changes(&item, name, &extra, raw).ok_or(Fault::Refused)?;
        let moved = ["start", "recurrence"].iter().any(|name| changed.event.contains_key(*name));
        if changed.revived && !moved || answers(&changed) && !extra.main {
            return Err(Fault::Refused);
        }
        let event = ["calendars", calendar, "events", &id];
        let told = changed.answer;
        if let Some(answer) = changed.answer {
            self.answer(credential, &event, answer, true).await?;
        }
        if !changed.event.is_empty() {
            self.save(credential, Method::PATCH, &event, std::mem::take(&mut changed.event)).await?;
        }
        // Microsoft forgets changed dates when their series is planned anew, so what is there now counts.
        if moved {
            let item = self.event(credential, calendar, &id).await?.ok_or(Fault::Missing)?;
            changed = changes(&item, name, &extra, raw).ok_or(Fault::Refused)?;
            return self.dates(credential, &event, &item, changed.dates, told).await;
        }
        self.dates(credential, &event, &item, changed.dates, told).await
    }

    async fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> Result<(), Fault> {
        let (calendar, name) = split(path).ok_or(Fault::Missing)?;
        let credential = &place.credential;
        let extra = self.extra(place, calendar).await?;
        let id = self.id(credential, calendar, name).await?.ok_or(Fault::Missing)?;
        let item = self.event(credential, calendar, &id).await?.ok_or(Fault::Missing)?;
        if etag.is_some_and(|etag| etag != string(&item, "changeKey")) {
            return Err(Fault::Changed);
        }
        let event = ["calendars", calendar, "events", &id];
        // Guests hear from Microsoft that it is off. Who invited hears from the user, unless it is over.
        let response = string(&item["responseStatus"], "response");
        let open = ["accepted", "tentativelyAccepted", "notResponded"].contains(&response) && item["isCancelled"] != true;
        if extra.main && item["isOrganizer"] == false && open && !over(&item) {
            match self.answer(credential, &event, "decline", true).await {
                Ok(()) | Err(Fault::Missing | Fault::Refused) => {}
                failed => return failed,
            }
            // Declining can already have taken it away.
            return match self.send(credential, Method::DELETE, &event, &[], None).await {
                Err(Fault::Missing) => Ok(()),
                done => done.map(drop),
            };
        }
        self.send(credential, Method::DELETE, &event, &[], None).await.map(drop)
    }

    async fn propose(&self, place: &Place, path: &str, proposal: &Proposal) -> Result<(), Fault> {
        let (calendar, name) = split(path).ok_or(Fault::Missing)?;
        let credential = &place.credential;
        let id = self.id(credential, calendar, name).await?.ok_or(Fault::Missing)?;
        let item = self.event(credential, calendar, &id).await?.ok_or(Fault::Missing)?;
        // In calendars of others it would be their answer.
        if !self.extra(place, calendar).await?.main || item["isOrganizer"] != false || item["isCancelled"] == true {
            return Err(Fault::Refused);
        }
        let series = ["calendars", calendar, "events", &id];
        let date = match proposal.original {
            Some(at) => Some(self.instance(credential, &series, &item, Original::Time(at)).await?.ok_or(Fault::Missing)?),
            None => None,
        };
        let event = ["calendars", calendar, "events", date.as_deref().unwrap_or(&id), "tentativelyAccept"];
        let time = |at: DateTime<Utc>| json!({ "dateTime": at.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" });
        let body = json!({ "sendResponse": true, "proposedNewTime": { "start": time(proposal.start), "end": time(proposal.end) } });
        self.send(credential, Method::POST, &event, &[], Some(body)).await.map(drop)
    }
}

fn answers(changed: &Changes) -> bool {
    changed.answer.is_some() || changed.dates.iter().any(|date| date.answer.is_some())
}

fn over(item: &Value) -> bool {
    let (range, pattern) = (&item["recurrence"]["range"], &item["recurrence"]["pattern"]);
    let last = match string(range, "type") {
        "" => None,
        "endDate" => NaiveDate::parse_from_str(string(range, "endDate"), "%Y-%m-%d").ok(),
        "numbered" => {
            // At the latest. Counting its dates is not worth it.
            let step = match string(pattern, "type") {
                "daily" => 1,
                "weekly" => 7,
                "absoluteMonthly" | "relativeMonthly" => 31,
                _ => 366,
            };
            let days = step * pattern["interval"].as_u64().unwrap_or(1).max(1) * range["numberOfOccurrences"].as_u64().unwrap_or(u64::from(u16::MAX));
            NaiveDate::parse_from_str(string(range, "startDate"), "%Y-%m-%d").ok().and_then(|start| start.checked_add_days(Days::new(days)))
        }
        _ => return false,
    };
    if item["recurrence"].is_object() {
        return last.is_some_and(|last| last + Days::new(2) < DateTime::<Utc>::from(SystemTime::now()).date_naive());
    }
    let end = string(&item["end"], "dateTime");
    let now = DateTime::<Utc>::from(SystemTime::now()).format("%Y-%m-%dT%H:%M:%S").to_string();
    // Both are in UTC and in the same form.
    !end.is_empty() && end < now.as_str()
}

impl Microsoft {
    async fn answer(&self, credential: &Credential, event: &[&str], answer: &str, tell: bool) -> Result<(), Fault> {
        let path = [event, &[answer]].concat();
        self.send(credential, Method::POST, &path, &[], Some(json!({ "sendResponse": tell }))).await.map(drop)
    }

    /// Where nobody may have a call, the event matters more.
    async fn save(&self, credential: &Credential, method: Method, path: &[&str], mut event: Map<String, Value>) -> Result<Value, Fault> {
        match self.send(credential, method.clone(), path, &[], Some(event.clone().into())).await {
            Err(Fault::Refused) if event.remove("isOnlineMeeting").is_some() => {}
            done => return done,
        }
        event.remove("onlineMeetingProvider");
        if event.is_empty() {
            return Ok(Value::Null);
        }
        self.send(credential, method, path, &[], Some(event.into())).await
    }

    async fn create(&self, credential: &Credential, calendar: &str, name: &str, extra: &Extra, raw: &str) -> Result<(), Fault> {
        let own = Uuid::try_parse(name).map_err(|_| Fault::Refused)?;
        // An earlier attempt came through although nobody heard back.
        if self.lock().ids.contains_key(&(account(credential), calendar.to_owned(), own)) {
            return Err(Fault::Changed);
        }
        let made = changes(&Value::Null, name, extra, raw).ok_or(Fault::Refused)?;
        let mut event: Map<String, Value> = made.event;
        event.insert("transactionId".into(), format!("{OURS}{own}").into());
        let item = self.save(credential, Method::POST, &["calendars", calendar, "events"], event).await?;
        let id = Some(string(&item, "id")).filter(|id| !id.is_empty()).ok_or(Fault::Later(None))?.to_owned();
        self.remember(credential, calendar, own, &id);
        if made.dates.is_empty() {
            return Ok(());
        }
        let item = self.event(credential, calendar, &id).await?.ok_or(Fault::Missing)?;
        self.dates(credential, &["calendars", calendar, "events", &id], &item, made.dates, None).await
    }

    /// Changes single dates of a series. `told` is what the host just heard about all of it.
    async fn dates(&self, credential: &Credential, series: &[&str], item: &Value, dates: Vec<Single>, told: Option<&str>) -> Result<(), Fault> {
        // One that cannot be does not hold up the others.
        let mut refused = false;
        for date in dates {
            let id = match date.id {
                Some(id) => Some(id),
                None => self.instance(credential, series, item, date.original).await?,
            };
            let Some(id) = id else {
                refused |= !date.loose;
                continue;
            };
            let path = [&series[..series.len() - 1], &[id.as_str()]].concat();
            let done = async {
                if date.gone {
                    return self.send(credential, Method::DELETE, &path, &[], None).await.map(drop);
                }
                if let Some(answer) = date.answer {
                    self.answer(credential, &path, answer, told != Some(answer)).await?;
                }
                if !date.event.is_empty() {
                    self.send(credential, Method::PATCH, &path, &[], Some(date.event.into())).await?;
                }
                Ok(())
            };
            match done.await {
                Err(Fault::Missing) if date.loose => {}
                Err(Fault::Refused) => refused = true,
                done => done?,
            }
        }
        if refused { Err(Fault::Refused) } else { Ok(()) }
    }

    async fn instance(&self, credential: &Credential, series: &[&str], item: &Value, at: Original) -> Result<Option<String>, Fault> {
        let middle = match at {
            Original::Day(day) => day.and_time(NaiveTime::MIN).and_utc(),
            Original::Time(time) => time,
        };
        let edge = |days: i64| (middle + TimeDelta::days(days)).to_rfc3339_opts(SecondsFormat::Secs, true);
        let query = [("startDateTime", edge(-1)), ("endDateTime", edge(2)), ("$select", "id,originalStart,occurrenceId,start,isAllDay,type".into()), ("$top", "100".into())];
        let found = self.get(credential, &[series, &["instances"]].concat(), &query).await?;
        let same = found["value"].as_array().into_iter().flatten().find(|one| original(one, item) == Some(at));
        Ok(same.map(|one| string(one, "id").to_owned()))
    }
}
