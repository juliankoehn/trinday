#![allow(dead_code)]
pub mod crew;
pub mod fake;
pub mod host;
pub mod provider;

use std::sync::Arc;

use app::Service;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use caldav::{CalDav, Site};
use server::{DevIdentity, router};
use store_pg::{MasterKey, PgStore};
use tower::ServiceExt;
use uuid::Uuid;

pub fn database() -> String {
    let url = std::env::var("TEST_DATABASE_URL").expect("run through scripts/test-server");
    // Nobody misses this data after a power cut, so no test waits for the disk.
    format!("{url}{}options=-c%20synchronous_commit%3Doff", if url.contains('?') { '&' } else { '?' })
}

pub fn master() -> MasterKey {
    MasterKey::from_hex(&"5a".repeat(32)).unwrap()
}
/// Reaches nothing.
pub fn nowhere() -> CalDav {
    CalDav::new(Site::icloud().moved_to("http://127.0.0.1:9/").unwrap()).unwrap()
}

pub struct User<'a> {
    pub api: &'a Router,
    pub token: &'a str,
    pub workspace: String,
    pub calendar: String,
}

/// Fresh users for every test, so tests share one database.
pub async fn api() -> (Router, String, String) {
    let (a, b) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new([(a.clone(), a.clone()), (b.clone(), b.clone())]);
    (router(Arc::new(Service::new(identity, store, nowhere()).with_teams())), a, b)
}

/// More people than the usual two.
pub async fn api_for(people: usize) -> (Router, Vec<String>) {
    let tokens: Vec<_> = (0..people).map(|_| Uuid::new_v4().to_string()).collect();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new(tokens.iter().map(|token| (token.clone(), token.clone())));
    (router(Arc::new(Service::new(identity, store, nowhere()).with_teams())), tokens)
}

/// As on our own service, where people pay.
pub async fn api_with_plans() -> (Router, String) {
    let a = Uuid::new_v4().to_string();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new([(a.clone(), a.clone())]);
    (router(Arc::new(Service::new(identity, store, nowhere()).with_plans())), a)
}

pub async fn send(api: &Router, token: Option<&str>, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(path).header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let body = body.map_or(Body::empty(), |body| Body::from(body.to_string()));
    let response = api.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

impl<'a> User<'a> {
    pub async fn open(api: &'a Router, token: &'a str) -> Self {
        let (status, session) = send(api, Some(token), "GET", "/api/session", None).await;
        assert_eq!(status, 200);
        let mut user = Self { api, token, workspace: session["workspaceId"].as_str().unwrap().into(), calendar: String::new() };
        user.calendar = user.snapshot().await["calendars"][0]["id"].as_str().unwrap().into();
        user
    }
    pub async fn snapshot(&self) -> Value {
        let (status, body) = send(self.api, Some(self.token), "GET", &format!("/api/workspaces/{}/snapshot", self.workspace), None).await;
        assert_eq!(status, 200);
        body
    }
    pub async fn change(&self, mut body: Value) -> (StatusCode, Value) {
        if body["id"].is_null() {
            body["id"] = json!(Uuid::new_v4());
        }
        send(self.api, Some(self.token), "POST", &format!("/api/workspaces/{}/changes", self.workspace), Some(body)).await
    }
    pub fn event(&self, title: &str) -> Value {
        json!({
            "id": Uuid::new_v4(), "calendarId": self.calendar, "title": title, "location": "", "notes": "", "reminders": [10],
            "when": { "kind": "timed", "start": "2026-12-23T09:00", "end": "2026-12-23T10:00", "tz": "Europe/Berlin" },
            "rule": null, "exceptions": [], "version": 0
        })
    }
}
