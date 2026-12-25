//! People who can be booked together.

use axum::Router;
use serde_json::{Value, json};
use sqlx::Executor;
use store_pg::PgStore;
use uuid::Uuid;

use super::host::{key, text, wednesday};
use super::{User, database, master, send};

/// A team of all of them. The first one founded it.
pub struct Crew<'a> {
    pub api: &'a Router,
    pub team: String,
    pub handle: String,
    pub people: Vec<User<'a>>,
    pub ids: Vec<String>,
    pub shared: Value,
}
const NAMES: [&str; 4] = ["Ada", "Ben", "Cleo", "Dan"];

pub fn hours(name: &str) -> Value {
    json!({ "id": Uuid::new_v4(), "name": name, "tz": "UTC", "weekly": [[[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], [], []] })
}

impl User<'_> {
    pub async fn at(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, body) = send(self.api, Some(self.token), method, &format!("/api/workspaces/{}/{path}", self.workspace), body).await;
        (status.as_u16(), body)
    }
    pub async fn busy(&self, from: &str, to: &str) {
        let mut event = self.event("Geheimer Arzttermin");
        let local = |time| text(wednesday(time))[..16].to_owned();
        event["when"] = json!({ "kind": "timed", "start": local(from), "end": local(to), "tz": "UTC" });
        assert_eq!(self.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    }
    pub async fn titles(&self) -> Vec<String> {
        self.snapshot().await["events"].as_array().unwrap().iter().map(|event| event["title"].as_str().unwrap().into()).collect()
    }
    /// Works in the week, and lets the team use that and the first calendar.
    pub async fn sit(&self, team: &str) {
        let hours = hours("Arbeitszeit");
        assert_eq!(self.at("POST", "booking", Some(json!({ "action": "saveSchedule", "schedule": hours }))).await.0, 200);
        let (status, setup) = self.at("POST", &format!("teams/{team}/booking"), Some(json!({ "action": "sit", "scheduleId": hours["id"], "calendarId": self.calendar }))).await;
        assert_eq!(status, 200, "{setup}");
    }
    /// The change in this workspace that no route makes.
    pub async fn force(&self, change: &str) {
        self.force_in(&self.workspace, change).await;
    }
    pub async fn force_in(&self, workspace: &str, change: &str) {
        let store = PgStore::connect(&database(), master()).await.unwrap();
        let mut tx = store.pool().begin().await.unwrap();
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(workspace).execute(&mut *tx).await.unwrap();
        tx.execute(sqlx::query(sqlx::AssertSqlSafe(change.to_owned()))).await.unwrap();
        tx.commit().await.unwrap();
    }
}

impl<'a> Crew<'a> {
    pub async fn open(api: &'a Router, tokens: &'a [String]) -> Self {
        let founder = User::open(api, &tokens[0]).await;
        let (status, team) = founder.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
        assert_eq!(status, 200, "{team}");
        Self::join(api, tokens, team["id"].as_str().unwrap().to_owned()).await
    }
    /// Everyone comes into the team that the first one has founded.
    pub async fn join(api: &'a Router, tokens: &'a [String], team: String) -> Self {
        let mut people = vec![];
        for token in tokens {
            people.push(User::open(api, token).await);
        }
        for (person, name) in people.iter().zip(NAMES).skip(1) {
            let invite = json!({ "action": "invite", "email": format!("{}@example.com", Uuid::new_v4()), "role": "member", "lang": "de" });
            let (_, view) = people[0].at("POST", &format!("teams/{team}"), Some(invite)).await;
            assert_eq!(person.at("POST", "invitation", Some(json!({ "key": view["key"], "name": name }))).await.0, 200);
        }
        let handle = format!("t-{}", &Uuid::new_v4().simple().to_string()[..20]);
        let mut crew = Self { api, team, handle, people, ids: vec![], shared: Value::Null };
        crew.ask(json!({ "action": "savePage", "page": { "handle": crew.handle, "lang": "de" } })).await;
        for person in &crew.people {
            person.sit(&crew.team).await;
        }
        crew.ids = crew.setup(0).await["people"].as_array().unwrap().iter().map(|one| one["id"].as_str().unwrap().into()).collect();
        crew.shared = json!({
            "offer": {
                "id": Uuid::new_v4(), "slug": "talk", "title": "Beratung", "places": [], "minutes": 60, "step": 60, "before": 0, "after": 0, "notice": 0, "ahead": 60,
                "confirm": false, "active": true, "scheduleId": Uuid::nil(), "calendarId": null,
            },
            "who": { "everyone": true },
        });
        crew.save(json!({}), json!({})).await;
        crew
    }
    pub async fn command(&self, who: usize, command: Value) -> (u16, Value) {
        self.people[who].at("POST", &format!("teams/{}/booking", self.team), Some(command)).await
    }
    pub async fn ask(&self, command: Value) -> Value {
        let (status, setup) = self.command(0, command).await;
        assert_eq!(status, 200, "{setup}");
        setup
    }
    pub async fn setup(&self, who: usize) -> Value {
        self.people[who].at("GET", &format!("teams/{}/booking", self.team), None).await.1
    }
    pub async fn save(&mut self, offer: Value, who: Value) {
        for (name, change) in [("offer", offer), ("who", who)] {
            self.shared[name].as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        }
        self.ask(json!({ "action": "saveOffer", "shared": self.shared })).await;
    }
    pub async fn page(&self) -> Value {
        let path = format!("/api/pages/{}/talk?from={}&to={}", self.handle, text(wednesday("00:00")), text(wednesday("23:00")));
        let (status, body) = send(self.api, None, "GET", &path, None).await;
        assert_eq!(status, 200, "{body}");
        body
    }
    pub async fn free(&self) -> Vec<String> {
        times(&self.page().await)
    }
    pub async fn book(&self, time: &str) -> (u16, Value) {
        self.book_as(time, &key(), &format!("{}@example.com", Uuid::new_v4())).await
    }
    pub async fn book_as(&self, time: &str, key: &str, email: &str) -> (u16, Value) {
        let body = json!({ "key": key, "start": text(wednesday(time)), "visitor": { "name": "Gast", "email": email, "notes": "Hallo", "tz": "UTC" } });
        let (status, body) = send(self.api, None, "POST", &format!("/api/pages/{}/talk", self.handle), Some(body)).await;
        (status.as_u16(), body)
    }
    /// Who got it.
    pub async fn with(&self, time: &str) -> String {
        let (status, body) = self.book(time).await;
        assert_eq!(status, 200, "{body}");
        body["ticket"]["with"].as_str().unwrap().into()
    }
    pub async fn wish(&self, key: &Value, wish: Value) -> (u16, Value) {
        let (status, body) = send(self.api, None, "POST", "/api/booking", Some(json!({ "key": key, "wish": wish }))).await;
        (status.as_u16(), body)
    }
    pub async fn to(&self, key: &Value, time: &str) -> (u16, Value) {
        self.wish(key, json!({ "action": "move", "start": text(wednesday(time)) })).await
    }
}
pub fn times(body: &Value) -> Vec<String> {
    body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..16].to_owned()).collect()
}
