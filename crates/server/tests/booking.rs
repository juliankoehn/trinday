mod common;

use axum::Router;
use axum::http::StatusCode;
use chrono::{DateTime, Datelike, Duration, NaiveTime, Utc, Weekday};
use common::{User, api, send};
use serde_json::{Value, json};
use uuid::Uuid;

/// A Wednesday at least a week ahead, so nothing depends on the day of the test.
fn wednesday(time: &str) -> DateTime<Utc> {
    let mut day = Utc::now().date_naive() + Duration::days(8);
    while day.weekday() != Weekday::Wed {
        day += Duration::days(1);
    }
    day.and_time(NaiveTime::parse_from_str(time, "%H:%M").unwrap()).and_utc()
}
fn text(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// As the page of the visitor makes it up.
fn key() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

struct Host<'a> {
    user: User<'a>,
    handle: String,
    schedule: Value,
    offer: Value,
}

impl<'a> Host<'a> {
    async fn open(api: &'a Router, token: &'a str) -> Self {
        let user = User::open(api, token).await;
        let handle = format!("h-{}", &Uuid::new_v4().simple().to_string()[..20]);
        let mut host = Self { user, handle, schedule: Value::Null, offer: Value::Null };
        let setup = host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada" }, "tz": "UTC", "hours": "Arbeitszeit" })).await;
        host.schedule = setup["schedules"][0].clone();
        host.offer = json!({
            "id": Uuid::new_v4(), "slug": "talk", "title": "Gespräch", "description": "Kurz", "location": "https://meet.jit.si/geheim", "minutes": 60, "step": 60,
            "before": 0, "after": 0, "notice": 0, "ahead": 60, "perDay": null, "confirm": false, "active": true, "scheduleId": host.schedule["id"], "calendarId": host.user.calendar,
        });
        host.save(json!({})).await;
        host
    }
    async fn try_ask(&self, command: Value) -> (StatusCode, Value) {
        send(self.user.api, Some(self.user.token), "POST", &format!("/api/workspaces/{}/booking", self.user.workspace), Some(command)).await
    }
    async fn ask(&self, command: Value) -> Value {
        let (status, setup) = self.try_ask(command).await;
        assert_eq!(status, 200, "{setup}");
        setup
    }
    /// Changes the offer.
    async fn save(&mut self, change: Value) {
        self.offer.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        self.ask(json!({ "action": "saveOffer", "offer": self.offer })).await;
    }
    async fn bookings(&self) -> Vec<Value> {
        let (_, setup) = send(self.user.api, Some(self.user.token), "GET", &format!("/api/workspaces/{}/booking", self.user.workspace), None).await;
        setup["bookings"].as_array().unwrap().clone()
    }
    async fn free(&self) -> Vec<String> {
        let path = format!("/api/pages/{}/talk?from={}&to={}", self.handle, text(wednesday("00:00")), text(wednesday("23:00")));
        let (status, body) = send(self.user.api, None, "GET", &path, None).await;
        assert_eq!(status, 200, "{body}");
        body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..16].to_owned()).collect()
    }
    async fn book(&self, time: &str) -> (StatusCode, Value) {
        self.book_with(&key(), time).await
    }
    async fn book_with(&self, key: &str, time: &str) -> (StatusCode, Value) {
        let visitor = json!({ "name": "Gast", "email": "Gast@Example.com", "notes": "Hallo", "tz": "Asia/Tokyo" });
        send(self.user.api, None, "POST", &format!("/api/pages/{}/talk", self.handle), Some(json!({ "key": key, "start": text(wednesday(time)), "visitor": visitor }))).await
    }
    async fn wish(&self, key: &Value, wish: Value) -> (StatusCode, Value) {
        send(self.user.api, None, "POST", "/api/booking", Some(json!({ "key": key, "wish": wish }))).await
    }
    async fn events(&self) -> Vec<Value> {
        self.user.snapshot().await["events"].as_array().unwrap().clone()
    }
    /// An event of the user on the Wednesday.
    async fn busy(&self, from: &str, to: &str) -> Value {
        let mut event = self.user.event("Geheimer Arzttermin");
        let local = |time| text(wednesday(time))[..16].to_owned();
        event["when"] = json!({ "kind": "timed", "start": local(from), "end": local(to), "tz": "UTC" });
        assert_eq!(self.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
        event
    }
}

#[tokio::test]
async fn someone_books_moves_and_cancels() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    assert_eq!(host.ask(json!({ "action": "saveOffer", "offer": host.offer })).await["site"], "");
    assert_eq!(host.free().await.len(), 8);
    let (status, booked) = host.book("10:00").await;
    assert_eq!(status, 200, "{booked}");
    assert_eq!((&booked["ticket"]["status"], &booked["ticket"]["location"]), (&json!("accepted"), &json!("https://meet.jit.si/geheim")));
    let events = host.events().await;
    assert_eq!((events.len(), &events[0]["title"]), (1, &json!("Gespräch: Gast")));
    assert_eq!(events[0]["notes"], "Gast\ngast@example.com\nHallo");
    assert!(!host.free().await.contains(&"10:00".into()));
    assert_eq!(host.book("10:00").await.0, 409, "taken");
    assert_eq!(host.book("10:30").await.0, 409, "no start of a slot");

    let key = &booked["key"];
    let (_, own) = host.wish(key, json!({ "action": "slots", "from": text(wednesday("00:00")), "to": text(wednesday("23:00")) })).await;
    assert_eq!(own["slots"].as_array().unwrap().len(), 8, "its own time is free for it");
    let (status, moved) = host.wish(key, json!({ "action": "move", "start": text(wednesday("14:00")) })).await;
    assert_eq!((status, &moved["start"]), (StatusCode::OK, &json!(text(wednesday("14:00")))));
    assert_eq!(host.events().await[0]["when"]["start"], json!(&text(wednesday("14:00"))[..16]));
    assert!(host.free().await.contains(&"10:00".into()));

    let (status, gone) = host.wish(key, json!({ "action": "cancel", "reason": "Krank" })).await;
    assert_eq!((status, &gone["status"]), (StatusCode::OK, &json!("cancelled")));
    assert!(host.events().await.is_empty());
    assert_eq!(host.bookings().await[0]["reason"], "Krank");
    assert_eq!(host.wish(key, json!({ "action": "move", "start": text(wednesday("15:00")) })).await.0, 409);
    assert_eq!(host.wish(&json!("wrong"), json!({ "action": "show" })).await.0, 404);
}

#[tokio::test]
async fn two_at_once_get_one_time() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let all = futures_util::future::join_all((0..5).map(|_| host.book("10:00"))).await;
    assert_eq!(all.iter().filter(|(status, _)| *status == 200).count(), 1);
    assert_eq!(host.events().await.len(), 1);
}

#[tokio::test]
async fn visitors_learn_nothing_else() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.busy("09:30", "11:30").await;
    assert_eq!(host.free().await, ["12:00", "13:00", "14:00", "15:00", "16:00"]);
    let (_, page) = send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await;
    let (_, offer) = send(&api, None, "GET", &format!("/api/pages/{}/talk?from={}&to={}", host.handle, text(wednesday("00:00")), text(wednesday("23:00"))), None).await;
    for body in [&page, &offer] {
        let body = body.to_string();
        assert!(body.contains("Gespräch") && !body.contains("Arzt") && !body.contains("geheim") && !body.contains(&host.user.calendar) && !body.contains(&host.user.workspace), "{body}");
    }
    assert_eq!(page["offers"][0]["online"], true);
    host.save(json!({ "active": false })).await;
    let (_, page) = send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await;
    assert_eq!(page["offers"], json!([]));
    assert_eq!(host.book("12:00").await.0, 404);
    for path in ["/api/pages/nobody-here", "/api/pages/%27or", "/api/pages/a/b?from=x&to=y"] {
        assert_ne!(send(&api, None, "GET", path, None).await.0, 200);
    }
    let long = format!("/api/pages/{}/talk?from={}&to={}", host.handle, text(wednesday("00:00")), text(wednesday("00:00") + Duration::days(400)));
    assert_eq!(send(&api, None, "GET", &long, None).await.0, 422);
}

#[tokio::test]
async fn a_calendar_can_be_left_out() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    host.busy("09:00", "17:00").await;
    assert!(host.free().await.is_empty());
    host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada", "ignored": [host.user.calendar] }, "tz": "UTC", "hours": "Arbeitszeit" })).await;
    assert_eq!(host.free().await.len(), 8);
    assert_eq!(host.book("10:00").await.0, 200);
    assert_eq!(host.book("10:00").await.0, 409, "bookings always count");
}

#[tokio::test]
async fn the_user_can_have_the_last_word() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.save(json!({ "confirm": true, "after": 30 })).await;
    let (_, booked) = host.book("10:00").await;
    assert_eq!((&booked["ticket"]["status"], &booked["ticket"]["location"]), (&json!("pending"), &json!("")));
    assert!(host.events().await.is_empty());
    assert_eq!(host.user.snapshot().await["requests"], 1);
    let free = host.free().await;
    assert!(!free.contains(&"10:00".into()) && !free.contains(&"11:00".into()) && !free.contains(&"09:00".into()), "{free:?}");
    let id = host.bookings().await[0]["id"].clone();
    host.ask(json!({ "action": "accept", "id": id })).await;
    assert_eq!(host.events().await.len(), 1);
    assert_eq!(host.user.snapshot().await["requests"], 0);
    assert_eq!(host.try_ask(json!({ "action": "accept", "id": id })).await.0, 409);
    // Another time needs another yes.
    let (_, moved) = host.wish(&booked["key"], json!({ "action": "move", "start": text(wednesday("14:00")) })).await;
    assert_eq!(moved["status"], "pending");
    assert!(host.events().await.is_empty());
    host.ask(json!({ "action": "decline", "id": id, "reason": "Urlaub" })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!((&seen["status"], &seen["reason"]), (&json!("declined"), &json!("Urlaub")));
    assert!(host.free().await.contains(&"14:00".into()));
}

#[tokio::test]
async fn the_event_is_what_counts() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    let local = |time| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("15:00"), "end": local("16:00"), "tz": "UTC" });
    let (_, saved) = host.user.change(json!({ "events": { "upsert": [event] } })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!(seen["start"], json!(text(wednesday("15:00"))));
    let event = &saved["events"][0];
    host.user.change(json!({ "events": { "delete": [{ "id": event["id"], "version": event["version"] }] } })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!(seen["status"], "cancelled");
    assert_eq!(host.free().await.len(), 8);
}

#[tokio::test]
async fn the_setup_belongs_to_one_user() {
    let (api, a, b) = api().await;
    let host = Host::open(&api, &a).await;
    host.book("10:00").await;
    let other = Host::open(&api, &b).await;
    assert!(other.bookings().await.is_empty());
    let id = host.bookings().await[0]["id"].clone();
    assert_eq!(other.try_ask(json!({ "action": "cancel", "id": id })).await.0, 404);
    let page = json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Eve" }, "tz": "UTC", "hours": "x" });
    assert_eq!(other.try_ask(page).await.0, 409, "the address is taken");
    // Ids of others lead nowhere.
    let mut stolen = host.offer.clone();
    stolen["slug"] = json!("mine");
    assert_eq!(other.try_ask(json!({ "action": "saveOffer", "offer": stolen })).await.0, 404);
    other.ask(json!({ "action": "deleteOffer", "id": host.offer["id"] })).await;
    other.ask(json!({ "action": "deleteSchedule", "id": host.schedule["id"] })).await;
    assert_eq!(host.free().await.len(), 7);
    assert_eq!(host.try_ask(json!({ "action": "deleteSchedule", "id": host.schedule["id"] })).await.0, 422, "in use");
}

#[tokio::test]
async fn a_deleted_calendar_closes_the_offer() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    let extra = Uuid::new_v4();
    let calendar = json!({ "id": extra, "name": "Extra", "color": "blue", "visible": true });
    host.user.change(json!({ "calendars": { "upsert": [calendar] } })).await;
    host.save(json!({ "calendarId": extra })).await;
    let (status, _) = host.user.change(json!({ "calendars": { "delete": [{ "id": extra, "version": 1 }] } })).await;
    assert_eq!(status, 200);
    assert_eq!(host.book("10:00").await.0, 404);
}

#[tokio::test]
async fn nobody_can_flood_a_page() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let mut last = StatusCode::OK;
    for _ in 0..16 {
        last = host.book("03:00").await.0;
    }
    assert_eq!(last, 429);
}

#[tokio::test]
async fn everything_goes_with_the_account() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let (status, _) = send(&api, Some(&a), "DELETE", &format!("/api/workspaces/{}/account", host.user.workspace), None).await;
    assert_eq!(status, 200);
    assert_eq!(host.wish(&booked["key"], json!({ "action": "show" })).await.0, 404);
    assert_eq!(send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await.0, 404);
}

#[tokio::test]
async fn asking_again_gives_the_same_booking() {
    let (api, a, b) = api().await;
    let host = Host::open(&api, &a).await;
    let key = key();
    let (_, first) = host.book_with(&key, "10:00").await;
    let (status, again) = host.book_with(&key, "10:00").await;
    assert_eq!((status, &again["ticket"]["start"]), (StatusCode::OK, &first["ticket"]["start"]));
    assert_eq!(host.events().await.len(), 1);
    assert_eq!(host.book_with("short", "11:00").await.0, 422);
    let other = Host::open(&api, &b).await;
    assert_eq!(other.book_with(&key, "10:00").await.0, 409, "a key of someone else tells nothing");
}

#[tokio::test]
async fn far_away_years_cost_nothing() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let mut event = host.user.event("Täglich");
    event["when"] = json!({ "kind": "timed", "start": "2020-01-01T10:00", "end": "2020-01-01T11:00", "tz": "UTC" });
    event["rule"] = json!("FREQ=DAILY");
    assert_eq!(host.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let begin = std::time::Instant::now();
    for (from, to) in [("9999-01-01T00:00:00Z", "9999-02-01T00:00:00Z"), ("-200000-01-02T00:00:00Z", "-200000-01-03T00:00:00Z"), ("%2B262000-01-02T00:00:00Z", "%2B262000-01-03T00:00:00Z")] {
        let (status, body) = send(&api, None, "GET", &format!("/api/pages/{}/talk?from={from}&to={to}", host.handle), None).await;
        assert!(status == 422 || body["slots"] == json!([]), "{status} {body}");
    }
    assert!(begin.elapsed().as_secs() < 2, "{:?}", begin.elapsed());
}

#[tokio::test]
async fn one_address_cannot_fill_the_calendar() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.save(json!({ "minutes": 15, "step": 15 })).await;
    let mut last = StatusCode::OK;
    for n in 0..11 {
        last = host.book(&format!("{:02}:{:02}", 9 + n / 4, n % 4 * 15)).await.0;
    }
    assert_eq!((last, host.events().await.len()), (StatusCode::TOO_MANY_REQUESTS, 10));
}

#[tokio::test]
async fn a_moved_booking_still_takes_its_time() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada", "ignored": [host.user.calendar] }, "tz": "UTC", "hours": "x" })).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    let local = |time| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("15:00"), "end": local("16:00"), "tz": "UTC" });
    host.user.change(json!({ "events": { "upsert": [event] } })).await;
    let free = host.free().await;
    assert!(free.contains(&"10:00".into()) && !free.contains(&"15:00".into()), "{free:?}");
    assert_eq!(host.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 200);
    assert!(host.events().await.is_empty());
}

#[tokio::test]
async fn a_series_is_not_cancelled_by_a_guest() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    event["rule"] = json!("FREQ=WEEKLY");
    assert_eq!(host.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    assert_eq!(host.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 403);
    assert_eq!(host.events().await.len(), 1);
}
