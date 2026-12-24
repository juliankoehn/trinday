//! The provider against a stand-in for Google.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use app::sync::{Credential, Fault, Look, Place, Provider};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use google::{Google, Keys};
use serde_json::{Value, json};

const ID: &str = "7f1c0f5e6f0b4a0e9a530d0c1b2a3f4e";
const PATH: &str = "kim@example.com/7f1c0f5e-6f0b-4a0e-9a53-0d0c1b2a3f4e.ics";
const CALENDAR: &str = "kim@example.com/";

#[derive(Default)]
struct Data {
    events: Vec<Value>,
    /// The token that works now, and how many were given out.
    tokens: u32,
    revoked: bool,
    /// Answers the next request about events with this.
    trouble: Option<(StatusCode, Value)>,
    no_calls: bool,
    /// Method, path and query of what changed something.
    writes: Vec<(String, HashMap<String, String>, Value)>,
    asked: Vec<String>,
    /// Left out of lists, as what did not change.
    hidden: Vec<String>,
    version: u32,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Data>>);

impl Fake {
    fn data(&self) -> MutexGuard<'_, Data> {
        self.0.lock().unwrap()
    }
    async fn start(&self) -> Google {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let keys = Keys { token_url: format!("{address}/token"), revoke_url: format!("{address}/revoke"), api: format!("{address}/v3"), ..Keys::new("id".into(), "secret".into()) };
        Google::new(keys).unwrap()
    }
    fn add(&self, event: Value) {
        let mut data = self.data();
        data.version += 1;
        let mut event = event;
        event["etag"] = json!(format!("\"{}\"", data.version));
        data.events.push(event);
    }
}

async fn answer(State(fake): State<Fake>, method: Method, uri: Uri, Query(query): Query<HashMap<String, String>>, headers: HeaderMap, body: Bytes) -> Response {
    let mut data = fake.data();
    let path = uri.path().to_owned();
    data.asked.push(format!("{method} {path}"));
    let fail = |status: StatusCode| (status, Json(json!({ "error": {} }))).into_response();
    if path == "/token" {
        assert!(String::from_utf8_lossy(&body).contains("refresh_token=lasting"));
        if data.revoked {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))).into_response();
        }
        data.tokens += 1;
        return Json(json!({ "access_token": format!("t{}", data.tokens), "expires_in": 3600 })).into_response();
    }
    if headers["authorization"] != format!("Bearer t{}", data.tokens).as_str() {
        return fail(StatusCode::UNAUTHORIZED);
    }
    if path == "/v3/users/me/calendarList" {
        return Json(json!({ "items": [
            { "id": "Kim@example.com", "summary": "Kim", "primary": true, "accessRole": "owner", "backgroundColor": "#9FE1E7", "defaultReminders": [{ "method": "popup", "minutes": 10 }] },
            { "id": "team@group.calendar.google.com", "summary": "Team", "summaryOverride": "Wir", "accessRole": "reader" },
            { "id": "colleague@example.com", "summary": "Ben", "accessRole": "owner" },
            { "id": "sport@group.calendar.google.com", "summary": "Sport", "accessRole": "owner" },
            { "id": "busy@example.com", "summary": "Nur belegt", "accessRole": "freeBusyReader" }
        ] })).into_response();
    }
    if path.starts_with("/v3/users/me/calendarList/") {
        return Json(json!({ "defaultReminders": [{ "method": "popup", "minutes": 10 }] })).into_response();
    }
    if let Some((status, body)) = data.trouble.take() {
        return (status, Json(body)).into_response();
    }
    let rest = path.strip_prefix("/v3/calendars/kim@example.com/events").or(path.strip_prefix("/v3/calendars/kim%40example.com/events")).unwrap_or_else(|| panic!("{path}")).trim_start_matches('/').to_owned();
    let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if method != Method::GET {
        data.writes.push((format!("{method} {rest}"), query.clone(), sent.clone()));
    }
    data.version += 1;
    let etag = json!(format!("\"{}\"", data.version));
    if data.no_calls && !sent["conferenceData"].is_null() {
        return fail(StatusCode::BAD_REQUEST);
    }
    if rest.is_empty() && method == Method::POST {
        if data.events.iter().any(|event| event["id"] == sent["id"]) {
            return fail(StatusCode::CONFLICT);
        }
        let mut event = sent;
        // Google adds how far the clock is from UTC.
        for name in ["start", "end"] {
            event[name]["dateTime"] = json!(format!("{}+01:00", event[name]["dateTime"].as_str().unwrap()));
        }
        if !event["conferenceData"].is_null() && query.get("conferenceDataVersion").is_some_and(|version| version == "1") {
            event["hangoutLink"] = json!("https://meet.google.com/abc-defg-hij");
        }
        event["etag"] = etag;
        event["iCalUID"] = json!(format!("{}@google.com", event["id"].as_str().unwrap()));
        data.events.push(event.clone());
        return Json(event).into_response();
    }
    if rest.is_empty() {
        if query.get("syncToken").is_some_and(|token| token == "old") {
            return fail(StatusCode::GONE);
        }
        let found: Vec<_> = data.events.iter().filter(|event| !data.hidden.iter().any(|id| event["id"] == id.as_str())).filter(|event| query.get("iCalUID").is_none_or(|uid| event["iCalUID"] == uid.as_str())).cloned().collect();
        // One on each page.
        let page: usize = query.get("pageToken").map_or(0, |page| page.parse().unwrap());
        let mut answer = json!({ "items": found.get(page).into_iter().collect::<Vec<_>>() });
        if page + 1 < found.len() { answer["nextPageToken"] = json!((page + 1).to_string()) } else { answer["nextSyncToken"] = json!("s1") }
        return Json(answer).into_response();
    }
    if let Some(id) = rest.strip_suffix("/instances") {
        let one = data.events.iter().find(|event| event["recurringEventId"] == id && event["originalStartTime"]["dateTime"] == query["originalStart"].as_str()).cloned();
        return Json(json!({ "items": [one.unwrap_or(json!({ "id": format!("{id}_x") }))] })).into_response();
    }
    let Some(event) = data.events.iter_mut().find(|event| event["id"] == rest.as_str()) else {
        return if method == Method::PATCH { Json(sent).into_response() } else { fail(StatusCode::NOT_FOUND) };
    };
    if headers.get("if-match").is_some_and(|known| event["etag"] != known.to_str().unwrap()) {
        return fail(StatusCode::PRECONDITION_FAILED);
    }
    if method == Method::PATCH {
        for (name, value) in sent.as_object().unwrap() {
            event[name] = value.clone();
        }
        event["etag"] = etag.clone();
    }
    if method == Method::DELETE {
        event["status"] = json!("cancelled");
        event["etag"] = etag;
        return StatusCode::NO_CONTENT.into_response();
    }
    Json(event.clone()).into_response()
}

fn credential() -> Credential {
    Credential { provider: "googleCalendar".into(), server: String::new(), account: "kim@example.com".into(), password: "lasting".into() }
}
fn place() -> Place {
    Place { credential: credential(), home: String::new() }
}
fn at(time: &str) -> Value {
    json!({ "dateTime": time, "timeZone": "Europe/Berlin" })
}
fn event(id: &str) -> Value {
    json!({ "id": id, "iCalUID": format!("{id}@google.com"), "status": "confirmed", "summary": "Alt", "start": at("2027-01-15T10:00:00+01:00"), "end": at("2027-01-15T11:00:00+01:00") })
}
async fn read(google: &Google, path: &str) -> app::sync::Resource {
    match google.fetch(&place(), CALENDAR, &[path.to_owned()]).await.unwrap().pop() {
        Some(Look::Is(resource)) => resource,
        _ => panic!("nothing there"),
    }
}

#[tokio::test]
async fn calendars_are_found() {
    let google = Fake::default().start().await;
    let found = google.find(&credential(), None).await.unwrap();
    assert_eq!(found.addresses.unwrap(), ["kim@example.com"]);
    assert_eq!(found.home, "google:kim@example.com");
    let calendars: Vec<_> = found.calendars.iter().map(|one| (one.path.as_str(), one.name.expose(), one.writable, one.shared, one.wanted)).collect();
    // Where only busy times are visible there is nothing to show.
    assert_eq!(calendars, [("Kim@example.com/", "Kim", true, false, true), ("team@group.calendar.google.com/", "Wir", false, true, false), ("colleague@example.com/", "Ben", true, false, false), ("sport@group.calendar.google.com/", "Sport", true, false, true)]);
    assert_eq!(found.calendars[0].color.as_deref(), Some("#9fe1e7"));
    assert!(found.complete);
}

#[tokio::test]
async fn a_list_tells_everything_at_once() {
    let fake = Fake::default();
    let google = fake.start().await;
    let mut series = event("series");
    series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    let gone = json!({ "id": "series_1", "iCalUID": "series@google.com", "recurringEventId": "series", "status": "cancelled", "originalStartTime": at("2027-01-22T10:00:00+01:00") });
    for item in [event(ID), series, gone.clone(), json!({ "id": "away", "status": "cancelled" })] {
        fake.add(item);
    }
    let listing = google.list(&place(), CALENDAR, None).await.unwrap();
    assert!(listing.complete);
    assert_eq!(listing.marker.as_deref(), Some("s1"));
    // A date that belongs to its series is none of its own.
    assert_eq!(listing.gone, ["kim@example.com/away.ics", "kim@example.com/series_1.ics"]);
    let mut paths: Vec<_> = listing.known.iter().map(|one| one.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, [PATH, "kim@example.com/series.ics"]);
    // Asked one by one they are the same.
    for known in &listing.known {
        let one = read(&google, &known.path).await;
        assert_eq!((one.etag, one.raw), (known.etag.clone(), known.raw.clone()));
    }

    // Of a series only a date may be listed, so all of it has to be read.
    fake.data().hidden = vec!["series".into(), ID.into(), "away".into()];
    let listing = google.list(&place(), CALENDAR, Some("s1")).await.unwrap();
    assert!(!listing.complete && listing.known.is_empty());
    assert_eq!(listing.items, [("kim@example.com/series.ics".to_owned(), None)]);
    assert!(matches!(google.list(&place(), CALENDAR, Some("old")).await, Err(Fault::Marker)));
}

#[tokio::test]
async fn an_event_is_made_changed_and_deleted() {
    let fake = Fake::default();
    let google = fake.start().await;
    let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART;TZID=Europe/Berlin:20270115T100000\r\nDTEND;TZID=Europe/Berlin:20270115T110000\r\nSUMMARY:Neu\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    google.put(&place(), PATH, raw, None).await.unwrap();
    assert_eq!(fake.data().writes[0].2["id"], ID);
    assert_eq!(fake.data().writes[0].1["sendUpdates"], "none");
    // A second attempt finds the first.
    assert_eq!(google.put(&place(), PATH, raw, None).await, Err(Fault::Changed));

    let there = read(&google, PATH).await;
    let new = there.raw.expose().replace("SUMMARY:Neu", "SUMMARY:Anders");
    google.put(&place(), PATH, &new, Some(&there.etag)).await.unwrap();
    assert_eq!(fake.data().writes.last().unwrap().2, json!({ "summary": "Anders" }));
    // The old version counts no more.
    assert_eq!(google.put(&place(), PATH, &new, Some(&there.etag)).await, Err(Fault::Changed));
    assert_eq!(google.delete(&place(), PATH, Some(&there.etag)).await, Err(Fault::Changed));

    let there = read(&google, PATH).await;
    google.delete(&place(), PATH, Some(&there.etag)).await.unwrap();
    assert!(matches!(google.fetch(&place(), CALENDAR, &[PATH.to_owned()]).await.unwrap()[..], [Look::Gone]));
    assert_eq!(google.delete(&place(), PATH, None).await, Err(Fault::Missing));
}

#[tokio::test]
async fn a_new_event_gets_its_call() {
    let fake = Fake::default();
    let google = fake.start().await;
    let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART;TZID=Europe/Berlin:20270115T100000\r\nDTEND;TZID=Europe/Berlin:20270115T110000\r\nX-JK-CALL:meet\r\nSUMMARY:Neu\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    google.put(&place(), PATH, raw, None).await.unwrap();
    let there = read(&google, PATH).await;
    assert!(there.raw.expose().contains("LOCATION:https://meet.google.com/abc-defg-hij") && !there.raw.expose().contains("X-JK-CALL"));
    // Other changes do not touch it.
    google.put(&place(), PATH, &there.raw.expose().replace("SUMMARY:Neu", "SUMMARY:Anders"), Some(&there.etag)).await.unwrap();
    let data = fake.data();
    let (_, query, sent) = data.writes.last().unwrap();
    assert!(!query.contains_key("conferenceDataVersion"));
    assert_eq!(*sent, json!({ "summary": "Anders" }));
    drop(data);

    // Where calls are not allowed the event still arrives.
    let other = PATH.replace("7f1c", "8f1c");
    fake.data().no_calls = true;
    google.put(&place(), &other, raw, None).await.unwrap();
    let there = read(&google, &other).await;
    assert!(there.raw.expose().contains("SUMMARY:Neu") && !there.raw.expose().contains("LOCATION") && !there.raw.expose().contains("X-JK-CALL"));
}

#[tokio::test]
async fn one_date_of_a_series_is_changed() {
    let fake = Fake::default();
    let google = fake.start().await;
    let mut series = event(ID);
    series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    fake.add(series);
    let there = read(&google, PATH).await;
    let date = "BEGIN:VEVENT\r\nUID:x\r\nRECURRENCE-ID;TZID=Europe/Berlin:20270122T100000\r\nDTSTART;TZID=Europe/Berlin:20270122T120000\r\nDTEND;TZID=Europe/Berlin:20270122T130000\r\nSUMMARY:Alt\r\nTRANSP:OPAQUE\r\nEND:VEVENT\r\nEND:VCALENDAR";
    let new = there.raw.expose().replace("END:VCALENDAR", date);
    google.put(&place(), PATH, &new, Some(&there.etag)).await.unwrap();
    let data = fake.data();
    let (what, _, body) = data.writes.last().unwrap();
    assert_eq!(data.writes.len(), 1);
    assert_eq!(*what, format!("PATCH {ID}_x"));
    assert_eq!(body["start"]["dateTime"], "2027-01-22T12:00:00");
}

#[tokio::test]
async fn single_dates_of_a_foreign_series_are_events() {
    let fake = Fake::default();
    let google = fake.start().await;
    let mut date = event("other_1");
    date["recurringEventId"] = json!("other");
    date["originalStartTime"] = at("2027-01-15T09:00:00+01:00");
    fake.add(date.clone());
    let path = "kim@example.com/other_1.ics";
    for since in [None, Some("s1")] {
        let listing = google.list(&place(), CALENDAR, since).await.unwrap();
        let there = read(&google, path).await;
        assert_eq!(listing.items, [(path.to_owned(), Some(there.etag.clone()))]);
        assert_eq!(listing.known[0].raw, there.raw);
        assert!(!there.raw.expose().contains("RECURRENCE-ID"));
    }
    // Invited to all of it, the date belongs to the series.
    let mut series = event("other");
    series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    fake.add(series);
    let listing = google.list(&place(), CALENDAR, Some("s1")).await.unwrap();
    assert_eq!((listing.gone, listing.items), (vec![path.to_owned()], vec![("kim@example.com/other.ics".to_owned(), None)]));
}

#[tokio::test]
async fn a_changed_date_goes_with_its_series() {
    let fake = Fake::default();
    let google = fake.start().await;
    let mut series = event(ID);
    series["recurrence"] = json!(["RRULE:FREQ=WEEKLY"]);
    fake.add(series);
    let mut date = event("moved");
    date["iCalUID"] = json!(format!("{ID}@google.com"));
    date["recurringEventId"] = json!(ID);
    date["originalStartTime"] = at("2027-01-22T10:00:00+01:00");
    fake.add(date);
    let there = read(&google, PATH).await;
    let raw = there.raw.expose();
    let (start, end) = (raw.rfind("BEGIN:VEVENT").unwrap(), raw.find("END:VCALENDAR").unwrap());
    let new = format!("{}{}", &raw[..start], &raw[end..]).replace("RRULE:FREQ=WEEKLY", "RRULE:FREQ=WEEKLY;UNTIL=20270120T000000Z");
    google.put(&place(), PATH, &new, Some(&there.etag)).await.unwrap();
    let writes: Vec<_> = fake.data().writes.iter().map(|(what, _, body)| (what.clone(), body.clone())).collect();
    assert_eq!(writes, [(format!("PATCH {ID}"), json!({ "recurrence": ["RRULE:FREQ=WEEKLY;UNTIL=20270120T000000Z"] })), ("PATCH moved".into(), json!({ "status": "cancelled" }))]);
}

#[tokio::test]
async fn an_event_that_is_too_large_holds_nothing_up() {
    let fake = Fake::default();
    let google = fake.start().await;
    let mut large = event("large");
    large["description"] = json!("x".repeat(2 << 20));
    fake.add(large);
    let listing = google.list(&place(), CALENDAR, None).await.unwrap();
    assert_eq!((listing.known[0].raw.expose(), listing.marker.as_deref()), ("", Some("s1")));
}

#[tokio::test]
async fn tokens_are_renewed_until_google_says_no() {
    let fake = Fake::default();
    let google = fake.start().await;
    google.find(&credential(), None).await.unwrap();
    google.find(&credential(), None).await.unwrap();
    assert_eq!(fake.data().tokens, 1);
    // Google forgot the token before its time.
    fake.data().tokens = 5;
    google.find(&credential(), None).await.unwrap();
    assert_eq!(fake.data().tokens, 6);
    let mut data = fake.data();
    (data.tokens, data.revoked) = (9, true);
    drop(data);
    assert!(matches!(google.find(&credential(), None).await, Err(Fault::SignIn)));
}

#[tokio::test]
async fn limits_mean_later_and_other_refusals_do_not() {
    let fake = Fake::default();
    let google = fake.start().await;
    let trouble = |status: u16, body: Value| fake.data().trouble = Some((StatusCode::from_u16(status).unwrap(), body));
    let reason = |reason: &str| json!({ "error": { "errors": [{ "reason": reason }] } });
    trouble(403, reason("userRateLimitExceeded"));
    assert!(matches!(google.list(&place(), CALENDAR, None).await, Err(Fault::Later(_))));
    trouble(503, Value::Null);
    assert!(matches!(google.list(&place(), CALENDAR, None).await, Err(Fault::Later(_))));
    trouble(403, reason("insufficientPermissions"));
    assert!(matches!(google.list(&place(), CALENDAR, None).await, Err(Fault::SignIn)));
    trouble(403, reason("forbiddenForNonOrganizer"));
    assert!(matches!(google.list(&place(), CALENDAR, None).await, Err(Fault::Refused)));
}

#[tokio::test]
async fn a_path_leads_to_no_other_calendar() {
    let fake = Fake::default();
    let google = fake.start().await;
    let paths = ["team@group.calendar.google.com/a.ics", "a.ics", "kim@example.com/../b/a.ics"].map(str::to_owned);
    assert!(google.fetch(&place(), CALENDAR, &paths).await.unwrap().iter().all(|look| matches!(look, Look::Gone)));
    assert!(!fake.data().asked.iter().any(|asked| asked.contains("/events")));
}
