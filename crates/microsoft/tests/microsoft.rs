//! The provider against a stand-in for Microsoft Graph.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use app::sync::{Credential, Fault, Look, Place, Proposal, Provider};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use microsoft::{Keys, Microsoft};
use serde_json::{Value, json};

const NAME: &str = "7f1c0f5e-6f0b-4a0e-9a53-0d0c1b2a3f4e";
const CALENDAR: &str = "main/";

#[derive(Default)]
struct Data {
    no_calls: bool,
    events: Vec<Value>,
    tokens: u32,
    revoked: bool,
    /// Answers the next request about events with this.
    trouble: Option<StatusCode>,
    writes: Vec<(String, Value)>,
    /// Refresh tokens that were used.
    used: Vec<String>,
    version: u32,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Data>>);

impl Fake {
    fn data(&self) -> MutexGuard<'_, Data> {
        self.0.lock().unwrap()
    }
    async fn start(&self) -> Microsoft {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Microsoft::new(Keys { token_url: format!("{address}/token"), api: format!("{address}/v1.0"), ..Keys::new("id".into(), "secret".into(), "common") }).unwrap()
    }
    fn add(&self, mut event: Value) {
        let mut data = self.data();
        data.version += 1;
        event["changeKey"] = json!(format!("v{}", data.version));
        data.events.push(event);
    }
    fn writes(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.data().writes)
    }
}

async fn answer(State(fake): State<Fake>, method: Method, uri: Uri, Query(query): Query<HashMap<String, String>>, headers: HeaderMap, body: Bytes) -> Response {
    let mut data = fake.data();
    let fail = |status: StatusCode| (status, Json(json!({ "error": {} }))).into_response();
    if uri.path() == "/token" {
        if data.revoked {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))).into_response();
        }
        let body = String::from_utf8_lossy(&body).into_owned();
        data.used.push(body.split('&').find_map(|pair| pair.strip_prefix("refresh_token=")).unwrap().into());
        data.tokens += 1;
        return Json(json!({ "access_token": format!("t{}", data.tokens), "refresh_token": format!("next{}", data.tokens), "expires_in": 3600 })).into_response();
    }
    if headers["authorization"] != format!("Bearer t{}", data.tokens).as_str() {
        return fail(StatusCode::UNAUTHORIZED);
    }
    assert!(headers.get_all("prefer").iter().any(|value| value == "IdType=\"ImmutableId\""));
    let main = json!({ "id": "main", "name": "Kalender", "isDefaultCalendar": true, "canEdit": true, "allowedOnlineMeetingProviders": ["skypeForBusiness", "teamsForBusiness"], "hexColor": "", "color": "lightGreen", "owner": { "name": "Kim", "address": "Kim@example.com" } });
    let path: Vec<_> = uri.path().strip_prefix("/v1.0/me/calendars").unwrap_or_else(|| panic!("{uri}")).split('/').skip(1).collect();
    let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if method != Method::GET {
        data.writes.push((format!("{method} {}", path[1..].join("/")), sent.clone()));
    }
    if path.len() > 1 && let Some(status) = data.trouble.take() {
        return fail(status);
    }
    if data.no_calls && sent["isOnlineMeeting"] == true {
        return fail(StatusCode::BAD_REQUEST);
    }
    data.version += 1;
    let version = json!(format!("v{}", data.version));
    match path[..] {
        [] => Json(json!({ "value": [main, { "id": "team", "name": "Team", "canEdit": false, "allowedOnlineMeetingProviders": ["skypeForConsumer"], "hexColor": "#A6D1F5", "owner": { "address": "lee@example.com" } }, { "id": "days", "name": "Birthdays", "canEdit": false, "hexColor": "", "color": "auto", "owner": { "address": "kim@example.com" } }] })).into_response(),
        [_] => Json(main).into_response(),
        [_, "events"] if method == Method::POST => {
            let mut event = sent;
            event["id"] = json!(format!("made{}", data.events.len()));
            event["changeKey"] = version;
            if event["isOnlineMeeting"] == true {
                event["onlineMeeting"] = json!({ "joinUrl": "https://teams.microsoft.com/l/meetup-join/x" });
                if event["location"]["displayName"].as_str().unwrap_or_default().is_empty() {
                    event["location"] = json!({ "displayName": "Microsoft Teams-Besprechung" });
                }
            }
            data.events.push(event.clone());
            (StatusCode::CREATED, Json(event)).into_response()
        }
        [_, "events"] => {
            let (skip, top): (usize, usize) = (query["$skip"].parse().unwrap(), query["$top"].parse().unwrap());
            let mut answer = json!({ "value": data.events.iter().skip(skip).take(top).collect::<Vec<_>>() });
            if skip + top < data.events.len() {
                answer["@odata.nextLink"] = json!("there is more");
            }
            Json(answer).into_response()
        }
        [_, "events", id, "instances"] => {
            assert!(query["startDateTime"] < query["endDateTime"]);
            Json(json!({ "value": [
                { "id": format!("{id}-early"), "originalStart": "2027-01-11T09:00:00Z" },
                { "id": format!("{id}-hit"), "originalStart": "2027-01-18T09:00:00Z" }
            ] })).into_response()
        }
        [_, "events", _, "accept" | "tentativelyAccept" | "decline"] => StatusCode::ACCEPTED.into_response(),
        [_, "events", id] => {
            let Some(at) = data.events.iter().position(|event| event["id"] == id) else {
                // Single dates of a series are not kept here.
                return if method == Method::GET { fail(StatusCode::NOT_FOUND) } else { Json(json!({})).into_response() };
            };
            if method == Method::DELETE {
                data.events.remove(at);
                return StatusCode::NO_CONTENT.into_response();
            }
            if method == Method::PATCH {
                for (name, value) in sent.as_object().unwrap() {
                    data.events[at][name] = value.clone();
                }
                data.events[at]["changeKey"] = version;
            }
            // Only what was asked for comes back, also for the changed dates of a series.
            let mut event = data.events[at].clone();
            if let Some(select) = query.get("$select") {
                let only = |event: &mut Value| event.as_object_mut().unwrap().retain(|name, _| name == "id" || name == "singleValueExtendedProperties" || select.split(',').any(|one| one == name));
                only(&mut event);
                event["exceptionOccurrences"].as_array_mut().into_iter().flatten().for_each(only);
            }
            Json(event).into_response()
        }
        _ => panic!("{uri}"),
    }
}

fn credential() -> Credential {
    Credential { provider: "microsoft365".into(), server: String::new(), account: "kim@example.com".into(), password: "lasting".into() }
}
fn place() -> Place {
    Place { credential: credential(), home: String::new() }
}
fn time(at: &str) -> Value {
    json!({ "dateTime": format!("{at}.0000000"), "timeZone": "UTC" })
}
fn event(id: &str) -> Value {
    json!({
        "id": id, "subject": "Plan; B", "start": time("2027-01-11T09:00:00"), "end": time("2027-01-11T10:00:00"), "originalStartTimeZone": "W. Europe Standard Time",
        "isAllDay": false, "isOrganizer": true, "showAs": "busy", "body": { "contentType": "text", "content": "" }, "attendees": [], "responseStatus": { "response": "organizer" },
        "organizer": { "emailAddress": { "name": "Kim", "address": "kim@example.com" } }
    })
}
fn series(id: &str) -> Value {
    let mut series = event(id);
    series["recurrence"] = json!({
        "pattern": { "type": "weekly", "interval": 1, "daysOfWeek": ["monday"], "firstDayOfWeek": "sunday" },
        "range": { "type": "noEnd", "startDate": "2027-01-11", "recurrenceTimeZone": "W. Europe Standard Time" }
    });
    series
}
async fn fetched(microsoft: &Microsoft, name: &str) -> (String, String) {
    let mut looks = microsoft.fetch(&place(), CALENDAR, &[format!("{CALENDAR}{name}.ics")]).await.unwrap();
    let Some(Look::Is(one)) = looks.pop() else { panic!("not there") };
    (one.raw.expose().to_owned(), one.etag)
}
fn path(name: &str) -> String {
    format!("{CALENDAR}{name}.ics")
}

#[test]
fn only_an_app_for_every_organisation_asks_administrators() {
    let approval = |tenant| Keys::new("app".into(), "hidden".into(), tenant).approval("https://app.example.com/back");
    assert!(approval("common").is_some() && approval("organizations").is_some());
    assert_eq!((approval("4353fe0c-5a27-4df2-85c1-6623efc093cc"), approval("consumers")), (None, None));
}

#[tokio::test]
async fn finds_the_calendars_and_whose_they_are() {
    let found = Fake::default().start().await.find(&credential(), None).await.unwrap();
    assert_eq!((found.home.as_str(), found.addresses, found.complete), ("microsoft:kim@example.com", Some(vec!["kim@example.com".into()]), true));
    let all: Vec<_> = found.calendars.iter().map(|one| (one.path.as_str(), one.color.as_deref(), one.writable, one.shared, one.wanted)).collect();
    assert_eq!(all, [("main/", Some("#87d28e"), true, false, true), ("team/", Some("#a6d1f5"), false, true, false), ("days/", None, false, false, false)]);
    // Only a list without Teams rules it out.
    assert_eq!(found.calendars.iter().map(|one| one.calls).collect::<Vec<_>>(), [true, false, true]);
}

#[tokio::test]
async fn a_new_refresh_token_takes_the_place_of_the_old_one() {
    let fake = Fake::default();
    let microsoft = fake.start().await;
    microsoft.find(&credential(), None).await.unwrap();
    let next = microsoft.renewed(&credential()).unwrap();
    assert_eq!(next.expose(), "next1");
    assert!(microsoft.renewed(&credential()).is_none());
    // The same access goes on, and the next token comes from the new one.
    let later = Credential { password: next, ..credential() };
    microsoft.find(&later, None).await.unwrap();
    assert_eq!(fake.data().used, ["lasting"]);
    fake.data().tokens += 1;
    microsoft.find(&later, None).await.unwrap();
    assert_eq!(fake.data().used, ["lasting", "next1"]);
    fake.data().revoked = true;
    fake.data().tokens += 1;
    assert_eq!(microsoft.find(&later, None).await.err(), Some(Fault::SignIn));
}

#[tokio::test]
async fn lists_everything_over_many_pages() {
    let fake = Fake::default();
    for n in 0..230 {
        fake.add(event(&format!("e{n}")));
    }
    fake.add(series("s"));
    let microsoft = fake.start().await;
    let first = microsoft.list(&place(), CALENDAR, None).await.unwrap();
    assert_eq!((first.items.len(), first.known.len(), first.complete), (231, 230, true), "a series is looked up by itself");
    let again = microsoft.list(&place(), CALENDAR, first.marker.as_deref()).await.unwrap();
    assert_eq!((again.items == first.items, again.known.len(), again.complete), (true, 0, true));
}

#[tokio::test]
async fn reads_a_series_with_its_changed_and_cancelled_dates() {
    let fake = Fake::default();
    let mut all = series("s");
    all["cancelledOccurrences"] = json!(["OID.s.2027-07-05"]);
    let mut moved = event("s-moved");
    moved["originalStart"] = json!("2027-01-18T09:00:00Z");
    moved["start"] = time("2027-01-19T09:00:00");
    moved["end"] = time("2027-01-19T10:00:00");
    all["exceptionOccurrences"] = json!([moved]);
    fake.add(all);
    let (raw, _) = fetched(&fake.start().await, "s").await;
    for line in ["RRULE:FREQ=WEEKLY", "DTSTART;TZID=Europe/Berlin:20270111T100000", "EXDATE;TZID=Europe/Berlin:20270705T100000", "RECURRENCE-ID;TZID=Europe/Berlin:20270118T100000", "DTSTART;TZID=Europe/Berlin:20270119T100000", "SUMMARY:Plan\\; B"] {
        assert!(raw.contains(&format!("{line}\r\n")), "{line} in {raw}");
    }
}

#[tokio::test]
async fn a_new_event_keeps_its_name_and_comes_once() {
    let fake = Fake::default();
    let microsoft = fake.start().await;
    let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART;TZID=Europe/Berlin:20270111T100000\r\nDTEND;TZID=Europe/Berlin:20270111T110000\r\nSUMMARY:Neu\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    microsoft.put(&place(), &path(NAME), raw, None).await.unwrap();
    let writes = fake.writes();
    assert_eq!((writes.len(), writes[0].0.as_str()), (1, "POST events"));
    let sent = &writes[0].1;
    assert_eq!((&sent["transactionId"], &sent["subject"], &sent["isReminderOn"]), (&json!(format!("trinday-{NAME}")), &json!("Neu"), &json!(false)));
    assert_eq!(sent["start"], json!({ "dateTime": "2027-01-11T10:00:00", "timeZone": "W. Europe Standard Time" }));
    assert_eq!(microsoft.put(&place(), &path(NAME), raw, None).await, Err(Fault::Changed), "a second attempt");
    // Another start of the server finds it by its name.
    let fresh = fake.start().await;
    fake.data().tokens = 0;
    let listed = fresh.list(&place(), CALENDAR, None).await.unwrap();
    assert_eq!(listed.items[0].0, path(NAME));
    let fresh = fake.start().await;
    fake.data().tokens = 0;
    assert!(fetched(&fresh, NAME).await.0.contains("SUMMARY:Neu"));
}

#[tokio::test]
async fn sends_only_what_changed_and_only_to_what_it_knows() {
    let fake = Fake::default();
    fake.add(event("e"));
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "e").await;
    microsoft.put(&place(), &path("e"), &raw, Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), []);
    let new = raw.replace("SUMMARY:Plan\\; B", "SUMMARY:Plan C");
    assert_eq!(microsoft.put(&place(), &path("e"), &new, Some("older")).await, Err(Fault::Changed));
    microsoft.put(&place(), &path("e"), &new, Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("PATCH events/e".to_owned(), json!({ "subject": "Plan C" }))]);
}

#[tokio::test]
async fn changes_and_cancels_single_dates() {
    let fake = Fake::default();
    fake.add(series("s"));
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "s").await;
    let off = raw.replace("RRULE:", "EXDATE;TZID=Europe/Berlin:20270118T100000\r\nRRULE:");
    microsoft.put(&place(), &path("s"), &off, Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("DELETE events/s-hit".to_owned(), Value::Null)]);
    let own = "BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Berlin:20270118T100000\r\nDTSTART;TZID=Europe/Berlin:20270118T100000\r\nDTEND;TZID=Europe/Berlin:20270118T110000\r\nSUMMARY:Anders\r\nTRANSP:OPAQUE\r\nEND:VEVENT\r\nEND:VCALENDAR";
    microsoft.put(&place(), &path("s"), &raw.replace("END:VCALENDAR", own), Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("PATCH events/s-hit".to_owned(), json!({ "subject": "Anders" }))]);
}

#[tokio::test]
async fn answers_invitations_and_declines_before_deleting() {
    let fake = Fake::default();
    let mut invited = event("i");
    invited["isOrganizer"] = json!(false);
    invited["organizer"]["emailAddress"] = json!({ "name": "Lee", "address": "lee@example.com" });
    invited["responseStatus"]["response"] = json!("notResponded");
    invited["end"] = time("2099-01-11T10:00:00");
    fake.add(invited);
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "i").await;
    assert!(raw.contains("PARTSTAT=NEEDS-ACTION:mailto:kim@example.com"), "{raw}");
    microsoft.put(&place(), &path("i"), &raw.replace("PARTSTAT=NEEDS-ACTION:mailto:kim", "PARTSTAT=ACCEPTED:mailto:kim"), Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("POST events/i/accept".to_owned(), json!({ "sendResponse": true }))]);
    microsoft.delete(&place(), &path("i"), None).await.unwrap();
    let writes: Vec<_> = fake.writes().into_iter().map(|(what, _)| what).collect();
    assert_eq!(writes, ["POST events/i/decline", "DELETE events/i"]);
}

#[tokio::test]
async fn asks_for_another_time() {
    let fake = Fake::default();
    for (mut event, own) in [(event("i"), false), (series("s"), false), (event("mine"), true)] {
        event["isOrganizer"] = json!(own);
        fake.add(event);
    }
    let microsoft = fake.start().await;
    let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
    let mut proposal = Proposal { original: None, start: at("2027-01-20T13:30:00Z"), end: at("2027-01-20T14:00:00Z") };
    let body = json!({ "sendResponse": true, "proposedNewTime": { "start": { "dateTime": "2027-01-20T13:30:00", "timeZone": "UTC" }, "end": { "dateTime": "2027-01-20T14:00:00", "timeZone": "UTC" } } });
    microsoft.propose(&place(), &path("i"), &proposal).await.unwrap();
    assert_eq!(fake.writes(), [("POST events/i/tentativelyAccept".to_owned(), body.clone())]);
    assert_eq!(microsoft.propose(&place(), &path("mine"), &proposal).await, Err(Fault::Refused));
    proposal.original = Some(at("2027-01-18T09:00:00Z"));
    microsoft.propose(&place(), &path("s"), &proposal).await.unwrap();
    assert_eq!(fake.writes(), [("POST events/s-hit/tentativelyAccept".to_owned(), body)]);
    proposal.original = Some(at("2027-01-19T09:00:00Z"));
    assert_eq!(microsoft.propose(&place(), &path("s"), &proposal).await, Err(Fault::Missing));
    assert_eq!(fake.writes(), []);
}

#[tokio::test]
async fn an_answer_to_a_series_is_told_once() {
    let fake = Fake::default();
    let invited = |mut event: Value| {
        event["isOrganizer"] = json!(false);
        event["organizer"]["emailAddress"] = json!({ "name": "Lee", "address": "lee@example.com" });
        event["responseStatus"]["response"] = json!("notResponded");
        event
    };
    let mut all = invited(series("s"));
    let mut own = invited(event("s-own"));
    own["originalStart"] = json!("2027-01-18T09:00:00Z");
    own["start"] = time("2027-01-18T12:00:00");
    own["end"] = time("2027-01-18T13:00:00");
    all["exceptionOccurrences"] = json!([own]);
    fake.add(all);
    // The address changed since the account was connected.
    let place = Place { credential: Credential { account: "old@example.com".into(), ..credential() }, home: "microsoft:kim@example.com".into() };
    let microsoft = fake.start().await;
    let Some(Look::Is(one)) = microsoft.fetch(&place, CALENDAR, &[path("s")]).await.unwrap().pop() else { panic!() };
    let raw = one.raw.expose().replace("PARTSTAT=NEEDS-ACTION:mailto:kim", "PARTSTAT=DECLINED:mailto:kim");
    microsoft.put(&place, &path("s"), &raw, Some(&one.etag)).await.unwrap();
    assert_eq!(fake.writes(), [("POST events/s/decline".to_owned(), json!({ "sendResponse": true })), ("POST events/s-own/decline".to_owned(), json!({ "sendResponse": false }))]);
}

#[tokio::test]
async fn nobody_hears_that_an_old_series_was_cleared_away() {
    let fake = Fake::default();
    for range in [json!({ "type": "endDate", "startDate": "2020-01-06", "endDate": "2020-03-02" }), json!({ "type": "numbered", "startDate": "2020-01-06", "numberOfOccurrences": 5 })] {
        let mut old = series("s");
        old["recurrence"]["range"] = range;
        old["isOrganizer"] = json!(false);
        old["responseStatus"]["response"] = json!("accepted");
        fake.add(old);
        fake.start().await.delete(&place(), &path("s"), None).await.unwrap();
        let writes: Vec<_> = fake.writes().into_iter().map(|(what, _)| what).collect();
        assert_eq!(writes, ["DELETE events/s"]);
        fake.data().tokens = 0;
    }
}

#[tokio::test]
async fn a_date_that_cannot_be_moved_holds_up_no_other() {
    let fake = Fake::default();
    fake.add(series("s"));
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "s").await;
    let own = |day: &str| format!("BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Berlin:202701{day}T100000\r\nDTSTART;TZID=Europe/Berlin:202701{day}T100000\r\nDTEND;TZID=Europe/Berlin:202701{day}T110000\r\nSUMMARY:Anders\r\nEND:VEVENT\r\n");
    // The first is not among the dates at Microsoft.
    let new = raw.replace("END:VCALENDAR", &format!("{}{}END:VCALENDAR", own("25"), own("18")));
    assert_eq!(microsoft.put(&place(), &path("s"), &new, Some(&etag)).await, Err(Fault::Refused));
    assert_eq!(fake.writes().len(), 1);
}

#[tokio::test]
async fn a_copy_does_not_take_the_name_of_its_original() {
    let fake = Fake::default();
    for id in ["first", "copy"] {
        let mut one = event(id);
        one["transactionId"] = json!(format!("trinday-{NAME}"));
        fake.add(one);
    }
    let listed = fake.start().await.list(&place(), CALENDAR, None).await.unwrap();
    let paths: Vec<_> = listed.items.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(paths, [path(NAME), path("copy")]);
}

#[tokio::test]
async fn an_online_meeting_keeps_its_way_in() {
    let fake = Fake::default();
    let mut online = event("o");
    online["isOnlineMeeting"] = json!(true);
    online["onlineMeeting"] = json!({ "joinUrl": "https://teams.microsoft.com/l/x" });
    online["body"]["content"] = json!("Join here");
    fake.add(online);
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "o").await;
    assert!(raw.contains("LOCATION:https://teams.microsoft.com/l/x"));
    assert_eq!(microsoft.put(&place(), &path("o"), &raw.replace("Join here", "Gone"), Some(&etag)).await, Err(Fault::Refused));
    assert_eq!(fake.writes(), []);
}

#[tokio::test]
async fn the_name_microsoft_gives_a_meeting_is_no_place() {
    let link = "https://teams.microsoft.com/l/x";
    let fake = Fake::default();
    for (id, name, link) in [("made", "Réunion Microsoft Teams", link), ("waits", "Microsoft Teams Meeting", ""), ("room", "Microsoft Teams Meeting; Raum Elbe", link)] {
        let mut online = event(id);
        online["isOnlineMeeting"] = json!(true);
        online["onlineMeetingProvider"] = json!("teamsForBusiness");
        online["location"] = json!({ "displayName": name });
        online["onlineMeeting"] = json!({ "joinUrl": link });
        fake.add(online);
    }
    let mut plain = event("plain");
    plain["location"] = json!({ "displayName": "Microsoft Teams Meeting" });
    fake.add(plain);
    let microsoft = fake.start().await;
    let (made, etag) = fetched(&microsoft, "made").await;
    assert!(made.contains(&format!("LOCATION:{link}")) && !made.contains("X-JK-CALL"));
    let (waits, _) = fetched(&microsoft, "waits").await;
    assert!(waits.contains("X-JK-CALL:teams") && !waits.contains("LOCATION"));
    assert!(fetched(&microsoft, "room").await.0.contains("Raum Elbe"));
    assert!(fetched(&microsoft, "plain").await.0.contains("LOCATION:Microsoft Teams Meeting"));
    // Events read by an older version still have the name.
    let old = made.replace(link, "Réunion Microsoft Teams").replace("Plan", "Neu");
    microsoft.put(&place(), &path("made"), &old, Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("PATCH events/made".to_owned(), json!({ "subject": "Neu; B" }))]);
}

#[tokio::test]
async fn a_call_is_made_with_the_event_or_later() {
    let fake = Fake::default();
    fake.add(event("e"));
    let microsoft = fake.start().await;
    let (raw, etag) = fetched(&microsoft, "e").await;
    let asks = raw.replace("SUMMARY:", "X-JK-CALL:teams\r\nSUMMARY:");
    microsoft.put(&place(), &path("e"), &asks, Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("PATCH events/e".to_owned(), json!({ "isOnlineMeeting": true, "onlineMeetingProvider": "teamsForBusiness" }))]);
    // Microsoft has not made it yet, and nobody asks twice.
    let (waits, etag) = fetched(&microsoft, "e").await;
    assert!(waits.contains("X-JK-CALL:teams"));
    microsoft.put(&place(), &path("e"), &waits.replace("Plan", "Neu"), Some(&etag)).await.unwrap();
    assert_eq!(fake.writes(), [("PATCH events/e".to_owned(), json!({ "subject": "Neu; B" }))]);

    microsoft.put(&place(), &path(NAME), &asks, None).await.unwrap();
    let (made, _) = fetched(&microsoft, NAME).await;
    assert!(made.contains("LOCATION:https://teams.microsoft.com/l/meetup-join/x") && !made.contains("X-JK-CALL"));

    // Where calls are not allowed the event still arrives.
    let other = NAME.replace("7f1c", "8f1c");
    fake.data().no_calls = true;
    microsoft.put(&place(), &path(&other), &asks, None).await.unwrap();
    let (made, _) = fetched(&microsoft, &other).await;
    assert!(made.contains("SUMMARY:Plan") && !made.contains("LOCATION") && !made.contains("X-JK-CALL"));
}

#[tokio::test]
async fn tells_troubles_apart() {
    let fake = Fake::default();
    fake.add(event("e"));
    let microsoft = fake.start().await;
    for (status, fault) in [(StatusCode::FORBIDDEN, Fault::Refused), (StatusCode::TOO_MANY_REQUESTS, Fault::Later(None)), (StatusCode::BAD_GATEWAY, Fault::Later(None))] {
        fake.data().trouble = Some(status);
        assert_eq!(microsoft.list(&place(), CALENDAR, None).await.err(), Some(fault));
    }
    assert!(matches!(microsoft.fetch(&place(), CALENDAR, &[path("none")]).await.unwrap()[..], [Look::Gone]));
}
