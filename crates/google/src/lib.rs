//! Calendars of a Google account, through the Google Calendar API.

mod access;
mod translate;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use access::Access;
use app::sync::{Credential, Fault, Found, Listing, Look, Offered, Place, Provider, Resource};
use domain::Text;
use reqwest::header::{IF_MATCH, RETRY_AFTER};
use reqwest::{Client, Method, Url};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use translate::{CONFERENCE, Extra, changes, text};
use uuid::Uuid;

pub use access::{Keys, SCOPES};

/// The name of the provider in an account.
pub const GOOGLE: &str = "googleCalendar";
const LARGEST_ANSWER: usize = 32 * 1024 * 1024;
const LARGEST_EVENT: usize = 1 << 20;
const MOST_EVENTS: usize = 50_000;
const MOST_CALENDARS: usize = 200;

pub struct Google {
    api: Url,
    client: Client,
    access: Access,
    /// What the list of calendars said last about one, by account and calendar. It can always be read again.
    known: Mutex<HashMap<(String, String), Extra>>,
}

struct Call<'a> {
    method: Method,
    path: &'a [&'a str],
    query: Vec<(&'a str, String)>,
    etag: Option<&'a str>,
    body: Option<Value>,
}

fn get<'a>(path: &'a [&'a str], query: Vec<(&'a str, String)>) -> Call<'a> {
    Call { method: Method::GET, path, query, etag: None, body: None }
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
fn list(value: &Value) -> &[Value] {
    value["items"].as_array().map_or(&[], Vec::as_slice)
}

fn reasons(body: &Value, any: &[&str]) -> bool {
    body["error"]["errors"].as_array().into_iter().flatten().any(|error| any.contains(&string(error, "reason")))
}

/// Google takes ids of these characters. A UUID without hyphens is one, so both names lead to each other.
fn file(id: &str) -> String {
    match Uuid::try_parse(id).ok().filter(|uuid| uuid.simple().to_string() == id) {
        Some(uuid) => format!("{uuid}.ics"),
        None => format!("{id}.ics"),
    }
}
fn id_of(name: &str) -> String {
    match Uuid::try_parse(name).ok().filter(|uuid| uuid.to_string() == name) {
        Some(uuid) => uuid.simple().to_string(),
        None => name.to_owned(),
    }
}

/// The id of the calendar in its path, which ends with a slash.
fn calendar_of(path: &str) -> Option<&str> {
    path.strip_suffix('/').filter(|id| !id.is_empty() && !id.contains('/'))
}
/// Calendar and name of an event.
fn split(path: &str) -> Option<(&str, &str)> {
    let (calendar, file) = path.rsplit_once('/')?;
    Some((calendar, file.strip_suffix(".ics")?)).filter(|(calendar, name)| !calendar.is_empty() && !name.is_empty())
}

/// Changes with every change of the event or one of its dates.
fn version(items: &[Value]) -> String {
    let etags: BTreeMap<_, _> = items.iter().map(|item| (string(item, "id"), string(item, "etag"))).collect();
    let mut digest = Sha256::new();
    for (id, etag) in etags {
        digest.update(format!("{id}\n{etag}\n"));
    }
    digest.finalize().iter().take(16).fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A single event or a series, and not one of its dates.
fn is_main(item: &Value) -> bool {
    !item["recurringEventId"].is_string()
}
fn is_gone(items: &[Value]) -> bool {
    items.iter().find(|item| is_main(item)).is_none_or(|item| item["status"] == "cancelled")
}

fn look(calendar: &str, name: &str, items: &[Value], extra: &Extra) -> Look {
    if is_gone(items) {
        return Look::Gone;
    }
    // Without a text it counts as one that cannot be shown, and the others go on.
    let raw = text(items, name, extra).filter(|raw| raw.len() <= LARGEST_EVENT).unwrap_or_default();
    Look::Is(Resource { path: format!("{calendar}/{name}.ics"), etag: version(items), raw: Text::from(raw.as_str()) })
}

/// Someone invited to single dates of a series has only those. Each is an event of its own then.
fn alone(mut date: Value) -> Value {
    if let Some(date) = date.as_object_mut() {
        date.remove("recurringEventId");
        date.remove("originalStartTime");
    }
    date
}

impl Google {
    pub fn new(keys: Keys) -> Result<Self, &'static str> {
        let client = Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(30));
        Ok(Self {
            api: Url::parse(&keys.api).map_err(|_| "the address of the calendar API is wrong")?,
            client: client.build().map_err(|_| "no connection possible")?,
            access: Access::new(keys),
            known: Mutex::default(),
        })
    }

    async fn send(&self, credential: &Credential, call: Call<'_>) -> Result<Value, Fault> {
        let mut url = self.api.clone();
        // Ids are escaped one by one, so none of them can lead anywhere else.
        url.path_segments_mut().map_err(|()| Fault::Refused)?.pop_if_empty().extend(call.path);
        // A token can be taken back before it ends. Then a fresh one tells whether the user is still signed in.
        for fresh in [false, true] {
            let token = self.access.token(credential, fresh).await?;
            let mut request = self.client.request(call.method.clone(), url.clone()).bearer_auth(token.expose()).query(&call.query);
            if let Some(etag) = call.etag {
                request = request.header(IF_MATCH, etag);
            }
            if let Some(body) = &call.body {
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
            let body: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
            return match status {
                200..=299 => Ok(body),
                401 if !fresh => continue,
                401 => Err(Fault::SignIn),
                // The user gave access to less than asked for, so only asking again helps.
                403 if reasons(&body, &["insufficientPermissions"]) => Err(Fault::SignIn),
                403 if reasons(&body, &["rateLimitExceeded", "userRateLimitExceeded", "quotaExceeded"]) => Err(Fault::Later(after)),
                404 => Err(Fault::Missing),
                409 | 412 => Err(Fault::Changed),
                410 => Err(Fault::Marker),
                408 | 429 | 500..=599 => Err(Fault::Later(after)),
                _ => Err(Fault::Refused),
            };
        }
        Err(Fault::SignIn)
    }

    /// All pages of a list. The last one says more than the others.
    async fn pages(&self, credential: &Credential, path: &[&str], query: &[(&str, String)]) -> Result<(Vec<Value>, Value), Fault> {
        let (mut items, mut page) = (vec![], None);
        for _ in 0..1000 {
            let mut query = query.to_vec();
            query.extend(page.take().map(|page| ("pageToken", page)));
            let mut answer = self.send(credential, get(path, query)).await?;
            if let Value::Array(found) = answer["items"].take() {
                items.extend(found);
            }
            if items.len() > MOST_EVENTS {
                return Err(Fault::Refused);
            }
            match answer["nextPageToken"].as_str() {
                Some(next) => page = Some(next.to_owned()),
                None => return Ok((items, answer)),
            }
        }
        Err(Fault::Later(None))
    }

    /// The event by itself, or nothing.
    async fn main(&self, credential: &Credential, calendar: &str, id: &str) -> Result<Vec<Value>, Fault> {
        match self.send(credential, get(&["calendars", calendar, "events", id], vec![])).await {
            Err(Fault::Missing | Fault::Marker) => Ok(vec![]),
            main => Ok(vec![main?]),
        }
    }

    /// The event with all its changed dates. Google finds them only by the name it shares with others.
    async fn group(&self, credential: &Credential, calendar: &str, name: &str) -> Result<Vec<Value>, Fault> {
        let id = id_of(name);
        let Some(main) = self.main(credential, calendar, &id).await?.pop() else { return Ok(vec![]) };
        if !is_main(&main) {
            return Ok(vec![alone(main)]);
        }
        if !main["recurrence"].is_array() || main["status"] == "cancelled" {
            return Ok(vec![main]);
        }
        let query = [("iCalUID", string(&main, "iCalUID").to_owned()), ("showDeleted", "true".into()), ("maxResults", "2500".into())];
        let (items, _) = self.pages(credential, &["calendars", calendar, "events"], &query).await?;
        let dates = items.into_iter().filter(|item| item["recurringEventId"] == id.as_str());
        Ok(std::iter::once(main.clone()).chain(dates).collect())
    }

    fn remember(&self, credential: &Credential, calendar: &str, extra: Extra) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        // Nothing is lost when it is read again.
        if known.len() > 10_000 {
            known.clear();
        }
        known.insert((credential.account.expose().to_owned(), calendar.to_owned()), extra);
    }

    async fn extra(&self, credential: &Credential, calendar: &str) -> Result<Extra, Fault> {
        let key = (credential.account.expose().to_owned(), calendar.to_owned());
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner).get(&key).cloned();
        if let Some(extra) = known {
            return Ok(extra);
        }
        let entry = self.send(credential, get(&["users", "me", "calendarList", calendar], vec![])).await?;
        let extra = extra_of(credential, calendar, &entry);
        self.remember(credential, calendar, extra.clone());
        Ok(extra)
    }
}

fn extra_of(credential: &Credential, calendar: &str, entry: &Value) -> Extra {
    let me = credential.account.expose().to_lowercase();
    let reminders = entry["defaultReminders"].as_array().into_iter().flatten().filter_map(|one| one["minutes"].as_i64());
    Extra { main: calendar.to_lowercase() == me, me, reminders: reminders.collect() }
}

impl Provider for Google {
    /// Nobody types in access to Google. It comes from signing in there.
    fn login(&self, _: &str, _: &str, _: &str) -> Option<(String, String)> {
        None
    }

    async fn leave(&self, credential: &Credential) {
        let _ = self.access.revoke(credential).await;
    }

    async fn find(&self, credential: &Credential, _: Option<&str>) -> Result<Found, Fault> {
        let (items, _) = self.pages(credential, &["users", "me", "calendarList"], &[("maxResults", "250".into())]).await?;
        let main = items.iter().find(|item| item["primary"] == true).map(|item| string(item, "id").to_lowercase()).ok_or(Fault::Later(None))?;
        let complete = items.len() <= MOST_CALENDARS;
        let credential = Credential { account: Text::from(main.as_str()), ..credential.clone() };
        let shown = items.iter().filter(|item| item["deleted"] != true && ["owner", "writer", "reader"].contains(&string(item, "accessRole")));
        // A slash would end the id in a path.
        let calendars = shown.filter(|item| !string(item, "id").contains('/')).take(MOST_CALENDARS).map(|item| {
            let (id, owner) = (string(item, "id"), item["accessRole"] == "owner");
            // Administrators own the calendars of others too. Those have an address as their id.
            let own = item["primary"] == true || owner && id.ends_with("@group.calendar.google.com");
            self.remember(&credential, id, extra_of(&credential, id, item));
            let name = if string(item, "summaryOverride").is_empty() { string(item, "summary") } else { string(item, "summaryOverride") };
            Offered {
                path: format!("{id}/"),
                name: name.into(),
                color: Some(string(item, "backgroundColor")).filter(|color| color.len() == 7 && color.starts_with('#')).map(str::to_lowercase),
                writable: owner || item["accessRole"] == "writer",
                shared: !own,
                wanted: own,
                calls: true,
                // Google does not say here whether anything changed, so every sync asks.
                marker: None,
            }
        });
        Ok(Found { calendars: calendars.collect(), home: format!("google:{main}"), addresses: Some(vec![main]), complete })
    }

    async fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> Result<Listing, Fault> {
        let id = calendar_of(calendar).ok_or(Fault::Missing)?;
        // The same questions as for the first list, or the marker does not count.
        // Cancelled dates of a series are always listed, and with a marker everything that was deleted since.
        let mut query = vec![("maxResults", "2500".to_owned())];
        query.extend(since.map(|since| ("syncToken", since.to_owned())));
        let (items, last) = self.pages(&place.credential, &["calendars", id, "events"], &query).await?;
        let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for item in items {
            let main = item["recurringEventId"].as_str().unwrap_or(string(&item, "id")).to_owned();
            let group = groups.entry(main).or_default();
            // One that changed while the list was read comes twice.
            group.retain(|known| known["id"] != item["id"]);
            group.push(item);
        }
        let marker = last["nextSyncToken"].as_str().map(str::to_owned);
        let mut listing = Listing { items: vec![], gone: vec![], marker, complete: since.is_none(), known: vec![] };
        let extra = self.extra(&place.credential, id).await?;
        for (main, group) in groups {
            let name = file(&main);
            let path = format!("{id}/{name}");
            let whole = group.iter().any(is_main);
            let missing = if whole || since.is_none() { is_gone(&group) } else { is_gone(&self.main(&place.credential, id, &main).await?) };
            // Each date is either part of its series or an event of its own.
            for date in group.iter().filter(|item| !is_main(item)) {
                let one = file(string(date, "id"));
                let path = format!("{id}/{one}");
                match look(id, one.trim_end_matches(".ics"), &[alone(date.clone())], &extra) {
                    Look::Is(resource) if missing => {
                        listing.items.push((path, Some(resource.etag.clone())));
                        listing.known.push(resource);
                    }
                    _ => listing.gone.push(path),
                }
            }
            if missing {
                listing.gone.push(path);
                continue;
            }
            // Of a series only what changed is listed, and dates of a series the user is not invited to have none.
            let series = group.iter().any(|item| item["recurrence"].is_array());
            if whole && (since.is_none() || !series) && let Look::Is(resource) = look(id, name.trim_end_matches(".ics"), &group, &extra) {
                listing.items.push((path, Some(resource.etag.clone())));
                listing.known.push(resource);
            } else {
                listing.items.push((path, None));
            }
        }
        Ok(listing)
    }

    async fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
        let id = calendar_of(calendar).ok_or(Fault::Missing)?;
        let extra = self.extra(&place.credential, id).await?;
        let mut found = vec![];
        for path in paths {
            found.push(match split(path) {
                Some((calendar, name)) if calendar == id => look(id, name, &self.group(&place.credential, id, name).await?, &extra),
                _ => Look::Gone,
            });
        }
        Ok(found)
    }

    async fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
        match self.write(place, path, raw, etag).await {
            // Deleted between two requests.
            Err(Fault::Marker) => Err(Fault::Missing),
            done => done,
        }
    }

    async fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> Result<(), Fault> {
        let (calendar, name) = split(path).ok_or(Fault::Missing)?;
        let items = self.group(&place.credential, calendar, name).await?;
        if is_gone(&items) {
            return Err(Fault::Missing);
        }
        if etag.is_some_and(|etag| etag != version(&items)) {
            return Err(Fault::Changed);
        }
        let main = items.iter().find(|item| is_main(item)).unwrap_or(&Value::Null);
        // Guests learn that it is off, and who invited learns that the user does not come.
        let guests = items.iter().any(|item| item["attendees"].as_array().is_some_and(|guests| !guests.is_empty()));
        let path = ["calendars", calendar, "events", &id_of(name)];
        let call = Call { method: Method::DELETE, path: &path, query: tell(guests), etag: Some(string(main, "etag")), body: None };
        match self.send(&place.credential, call).await {
            Err(Fault::Marker) => Err(Fault::Missing),
            done => done.map(drop),
        }
    }
}

fn tell(guests: bool) -> Vec<(&'static str, String)> {
    vec![("sendUpdates", if guests { "all" } else { "none" }.to_owned())]
}

/// Google leaves video calls alone unless it is told that this is about one.
fn with_call(mut query: Vec<(&'static str, String)>, event: &Map<String, Value>) -> Vec<(&'static str, String)> {
    if event.contains_key(CONFERENCE) {
        query.push(("conferenceDataVersion", "1".into()));
    }
    query
}

impl Google {
    /// Where nobody may have a call, the event matters more.
    async fn save(&self, credential: &Credential, method: Method, path: &[&str], query: Vec<(&'static str, String)>, etag: Option<&str>, mut event: Map<String, Value>) -> Result<(), Fault> {
        let call = Call { method: method.clone(), path, query: with_call(query.clone(), &event), etag, body: Some(event.clone().into()) };
        match self.send(credential, call).await {
            Err(Fault::Refused) if event.remove(CONFERENCE).is_some() => {}
            done => return done.map(drop),
        }
        if event.is_empty() {
            return Ok(());
        }
        self.send(credential, Call { method, path, query, etag, body: Some(event.into()) }).await.map(drop)
    }

    async fn write(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
        let (calendar, name) = split(path).ok_or(Fault::Refused)?;
        let (credential, id) = (&place.credential, id_of(name));
        let extra = self.extra(credential, calendar).await?;
        let events = ["calendars", calendar, "events"];
        let Some(etag) = etag else {
            let made = changes(&[], name, &extra, raw).ok_or(Fault::Refused)?;
            let mut event = made.event;
            event.insert("id".into(), id.clone().into());
            self.save(credential, Method::POST, &events, tell(made.tell), None, event).await?;
            return self.dates(credential, calendar, &id, made.dates, made.tell).await;
        };
        let items = self.group(credential, calendar, name).await?;
        if is_gone(&items) {
            return Err(Fault::Missing);
        }
        if version(&items) != etag {
            return Err(Fault::Changed);
        }
        let mut changed = changes(&items, name, &extra, raw).ok_or(Fault::Refused)?;
        let tells = changed.tell;
        let moved = ["start", "recurrence"].iter().any(|name| changed.event.contains_key(*name));
        if !changed.event.is_empty() {
            let known = items.iter().find(|item| is_main(item)).map(|item| string(item, "etag"));
            let path = ["calendars", calendar, "events", &id];
            self.save(credential, Method::PATCH, &path, tell(changed.tell), known, changed.event).await?;
        }
        // Google decides what becomes of changed dates when their series changes, so what is there now counts.
        if moved && items.len() > 1 {
            let items = self.group(credential, calendar, name).await?;
            changed = changes(&items, name, &extra, raw).ok_or(Fault::Refused)?;
            for date in &changed.left {
                let path = ["calendars", calendar, "events", date];
                let body = Some(json!({ "status": "cancelled" }));
                match self.send(credential, Call { method: Method::PATCH, path: &path, query: tell(tells), etag: None, body }).await {
                    // It went with the change of the series.
                    Err(Fault::Missing | Fault::Marker | Fault::Refused) => {}
                    done => drop(done?),
                }
            }
        }
        self.dates(credential, calendar, &id, changed.dates, tells).await
    }

    /// Changes single dates of a series, each found by when it was planned first.
    async fn dates(&self, credential: &Credential, calendar: &str, id: &str, dates: Vec<(String, Map<String, Value>)>, guests: bool) -> Result<(), Fault> {
        for (original, changed) in dates {
            let query = vec![("originalStart", original), ("showDeleted", "true".into())];
            let found = self.send(credential, get(&["calendars", calendar, "events", id, "instances"], query)).await?;
            let one = list(&found).first().map(|one| string(one, "id").to_owned()).ok_or(Fault::Refused)?;
            let path = ["calendars", calendar, "events", &one];
            self.send(credential, Call { method: Method::PATCH, path: &path, query: tell(guests), etag: None, body: Some(json!(changed)) }).await?;
        }
        Ok(())
    }
}
