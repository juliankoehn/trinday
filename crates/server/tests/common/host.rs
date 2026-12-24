//! Someone who can be booked.

use axum::Router;
use axum::http::StatusCode;
use chrono::{DateTime, Datelike, Duration, NaiveTime, Utc, Weekday};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{User, send};

/// A Wednesday at least a week ahead, so nothing depends on the day of the test.
pub fn wednesday(time: &str) -> DateTime<Utc> {
    let mut day = Utc::now().date_naive() + Duration::days(8);
    while day.weekday() != Weekday::Wed {
        day += Duration::days(1);
    }
    day.and_time(NaiveTime::parse_from_str(time, "%H:%M").unwrap()).and_utc()
}
pub fn text(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// As the page of the visitor makes it up.
pub fn key() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub struct Host<'a> {
    pub user: User<'a>,
    pub handle: String,
    pub schedule: Value,
    pub offer: Value,
}

impl<'a> Host<'a> {
    pub async fn open(api: &'a Router, token: &'a str) -> Self {
        let user = User::open(api, token).await;
        let handle = format!("h-{}", &Uuid::new_v4().simple().to_string()[..20]);
        let mut host = Self { user, handle, schedule: Value::Null, offer: Value::Null };
        let setup = host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada" }, "tz": "UTC", "hours": "Arbeitszeit" })).await;
        host.schedule = setup["schedules"][0].clone();
        host.offer = json!({
            "id": Uuid::new_v4(), "slug": "talk", "title": "Gespräch", "description": "Kurz", "places": [{ "id": Uuid::new_v4(), "kind": "online", "text": "https://meet.jit.si/geheim" }], "minutes": 60, "step": 60,
            "before": 0, "after": 0, "notice": 0, "ahead": 60, "perDay": null, "confirm": false, "active": true, "scheduleId": host.schedule["id"], "calendarId": host.user.calendar,
        });
        host.save(json!({})).await;
        host
    }
    pub async fn try_ask(&self, command: Value) -> (StatusCode, Value) {
        send(self.user.api, Some(self.user.token), "POST", &format!("/api/workspaces/{}/booking", self.user.workspace), Some(command)).await
    }
    pub async fn ask(&self, command: Value) -> Value {
        let (status, setup) = self.try_ask(command).await;
        assert_eq!(status, 200, "{setup}");
        setup
    }
    /// Changes the offer.
    pub async fn save(&mut self, change: Value) {
        self.offer.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        self.ask(json!({ "action": "saveOffer", "offer": self.offer })).await;
    }
    pub async fn bookings(&self) -> Vec<Value> {
        let (_, setup) = send(self.user.api, Some(self.user.token), "GET", &format!("/api/workspaces/{}/booking", self.user.workspace), None).await;
        setup["bookings"].as_array().unwrap().clone()
    }
    pub async fn free(&self) -> Vec<String> {
        let path = format!("/api/pages/{}/talk?from={}&to={}", self.handle, text(wednesday("00:00")), text(wednesday("23:00")));
        let (status, body) = send(self.user.api, None, "GET", &path, None).await;
        assert_eq!(status, 200, "{body}");
        body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..16].to_owned()).collect()
    }
    pub async fn book(&self, time: &str) -> (StatusCode, Value) {
        self.book_with(&key(), time).await
    }
    pub async fn book_with(&self, key: &str, time: &str) -> (StatusCode, Value) {
        let visitor = json!({ "name": "Gast", "email": "Gast@Example.com", "notes": "Hallo", "tz": "Asia/Tokyo" });
        send(self.user.api, None, "POST", &format!("/api/pages/{}/talk", self.handle), Some(json!({ "key": key, "start": text(wednesday(time)), "visitor": visitor }))).await
    }
    /// With what the visitor chose.
    pub async fn choose(&self, time: &str, choices: Value) -> (StatusCode, Value) {
        let visitor = json!({ "name": "Gast", "email": "gast@example.com", "notes": "", "tz": "UTC" });
        send(self.user.api, None, "POST", &format!("/api/pages/{}/talk", self.handle), Some(json!({ "key": key(), "start": text(wednesday(time)), "visitor": visitor, "choices": choices }))).await
    }
    pub async fn wish(&self, key: &Value, wish: Value) -> (StatusCode, Value) {
        send(self.user.api, None, "POST", "/api/booking", Some(json!({ "key": key, "wish": wish }))).await
    }
    pub async fn events(&self) -> Vec<Value> {
        self.user.snapshot().await["events"].as_array().unwrap().clone()
    }
    /// An event of the user on the Wednesday.
    pub async fn busy(&self, from: &str, to: &str) -> Value {
        let mut event = self.user.event("Geheimer Arzttermin");
        let local = |time| text(wednesday(time))[..16].to_owned();
        event["when"] = json!({ "kind": "timed", "start": local(from), "end": local(to), "tz": "UTC" });
        assert_eq!(self.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
        event
    }
}
