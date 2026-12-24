//! Connected calendar accounts, against a small CalDAV server.
mod common;
use std::sync::Arc;
use std::time::Duration;

use app::Service;
use axum::Router;
use caldav::{CalDav, Site};
use common::fake::{Fail, Fake, event};
use common::*;
use serde_json::{Value, json};
use server::{DevIdentity, router};
use store_pg::PgStore;
use tokio::sync::{Mutex, MutexGuard, Notify};
use uuid::Uuid;

/// A server works off what is due for all users, so these tests take turns.
static TURN: Mutex<()> = Mutex::const_new(());

struct World {
    fake: Fake,
    service: Arc<Service<DevIdentity, PgStore, CalDav>>,
    api: Router,
    token: String,
    workspace: String,
    connection: String,
    store: PgStore,
    _turn: MutexGuard<'static, ()>,
}

const HOME: &str = "/1/calendars/home/";

impl World {
    async fn new() -> Self {
        let turn = TURN.lock().await;
        let store = PgStore::connect(&database(), master()).await.unwrap();
        sqlx::query("delete from sync_job").execute(store.pool()).await.unwrap();
        let fake = Fake::start(0).await;
        let token = Uuid::new_v4().to_string();
        let identity = DevIdentity::new([(token.clone(), token.clone())]);
        let site = Site::icloud().moved_to(&fake.url).unwrap();
        let service = Arc::new(Service::new(identity, PgStore::connect(&database(), master()).await.unwrap(), CalDav::new(site).unwrap()));
        let api = router(service.clone());
        let (_, session) = send(&api, Some(&token), "GET", "/api/session", None).await;
        let workspace = session["workspaceId"].as_str().unwrap().to_owned();
        Self { fake, service, api, token, workspace, connection: String::new(), store, _turn: turn }
    }
    async fn connected() -> Self {
        let mut world = Self::new().await;
        world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", "LOCATION:Mitte\n"));
        world.connect("abcd-efgh").await;
        world.service.sync_due().await.unwrap();
        world
    }
    async fn connect(&mut self, password: &str) -> u16 {
        self.connect_to(json!({ "provider": "icloud", "account": " ich@example.com ", "password": password, "tz": "Europe/Berlin" })).await
    }
    async fn connect_to(&mut self, body: Value) -> u16 {
        let (status, body) = send(&self.api, Some(&self.token), "POST", &format!("/api/workspaces/{}/connections", self.workspace), Some(body)).await;
        if status == 200 {
            self.connection = body["id"].as_str().unwrap().into();
        }
        status.as_u16()
    }
    async fn command(&self, body: Value) -> u16 {
        send(&self.api, Some(&self.token), "POST", &format!("/api/workspaces/{}/connections/{}", self.workspace, self.connection), Some(body)).await.0.as_u16()
    }
    /// As if the next time had come.
    async fn sync(&self) {
        sqlx::query("update sync_job set due_at = now() where due_at <> 'infinity'").execute(self.store.pool()).await.unwrap();
        self.service.sync_due().await.unwrap();
    }
    async fn snapshot(&self) -> Value {
        send(&self.api, Some(&self.token), "GET", &format!("/api/workspaces/{}/snapshot", self.workspace), None).await.1
    }
    async fn calendar(&self, name: &str) -> Value {
        self.snapshot().await["calendars"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no calendar {name}")).clone()
    }
    async fn titles(&self) -> Vec<String> {
        let mut titles: Vec<_> = self.snapshot().await["events"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap().to_owned()).collect();
        titles.sort();
        titles
    }
    async fn event(&self, title: &str) -> Value {
        let snapshot = self.snapshot().await;
        snapshot["events"].as_array().unwrap().iter().find(|e| e["title"] == title).unwrap_or_else(|| panic!("no event {title}")).clone()
    }
    async fn change(&self, mut body: Value) -> u16 {
        body["id"] = json!(Uuid::new_v4());
        send(&self.api, Some(&self.token), "POST", &format!("/api/workspaces/{}/changes", self.workspace), Some(body)).await.0.as_u16()
    }
    async fn save(&self, event: &Value) -> u16 {
        self.change(json!({ "events": { "upsert": [event] } })).await
    }
    async fn delete(&self, event: &Value) -> u16 {
        self.change(json!({ "events": { "delete": [{ "id": event["id"], "version": event["version"] }] } })).await
    }
    /// Changes one field and saves it.
    async fn edit(&self, title: &str, field: &str, value: &str) -> u16 {
        let mut event = self.event(title).await;
        event[field] = json!(value);
        self.save(&event).await
    }
    async fn move_to(&self, title: &str, calendar: &str) {
        let mut event = self.event(title).await;
        event["calendarId"] = self.calendar(calendar).await["id"].clone();
        assert_eq!(self.save(&event).await, 200);
    }
    /// Synchronises, and lets the user do something after the provider took a change and before the answer is here.
    async fn sync_while(&self, act: impl Future<Output = ()>) {
        let (reached, go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        self.fake.data().hold = Some((reached.clone(), go.clone()));
        let user = async {
            reached.notified().await;
            act.await;
            go.notify_one();
        };
        let (done, ()) = tokio::join!(self.service.sync_due(), user);
        done.unwrap();
    }
    async fn refused(&self) -> usize {
        self.snapshot().await["connections"][0]["refused"].as_array().unwrap().len()
    }
    async fn new_event(&self, title: &str, calendar: &str) -> Value {
        json!({
            "id": Uuid::new_v4(), "calendarId": self.calendar(calendar).await["id"], "title": title, "location": "", "notes": "", "reminders": [10, 5],
            "when": { "kind": "timed", "start": "2026-12-24T09:00", "end": "2026-12-24T10:00", "tz": "Europe/Berlin" },
            "rule": null, "exceptions": [], "version": 0
        })
    }
}

#[tokio::test]
async fn an_account_brings_its_calendars_and_events() {
    let mut world = World::new().await;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", ""));
    world.fake.data().put(&format!("{HOME}b.ics"), &event("B", "Essen", "ATTENDEE:mailto:b@example.com\n"));
    world.fake.data().put(&format!("{HOME}c.ics"), "BEGIN:VCALENDAR\nkaputt");
    assert_eq!(world.connect("falsch").await, 403);
    assert_eq!(world.connect("").await, 422);
    assert_eq!(world.snapshot().await["connections"], json!([]));

    assert_eq!(world.connect("abcd-efgh").await, 200);
    let snapshot = world.snapshot().await;
    assert_eq!(snapshot["connections"][0]["state"], "new");
    world.service.sync_due().await.unwrap();
    let snapshot = world.snapshot().await;
    let seen: Vec<_> = snapshot["calendars"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap(), c["color"].as_str().unwrap(), c["readOnly"] == true, c["shared"] == true, c["connection"].is_string())).collect();
    assert!(seen.contains(&("Privat", "blue", false, false, true)) && seen.contains(&("Familie", "purple", false, true, true)) && seen.contains(&("Schule", "green", true, true, true)), "{seen:?}");
    assert_eq!(seen.len(), 4, "the list of reminders is none, and the own calendar stays");
    assert_eq!(world.titles().await, ["Arzt", "Essen"]);
    assert_eq!(world.event("Essen").await["locked"], "guests");
    let connection = &snapshot["connections"][0];
    assert_eq!((&connection["state"], &connection["account"], &connection["unreadable"]), (&json!("ready"), &json!("ich@example.com"), &json!(1)));

    // Nothing new: one look at the list is enough.
    world.fake.data().requests.clear();
    world.sync().await;
    assert_eq!(world.fake.data().requests, ["PROPFIND /1/calendars/"]);
}

#[tokio::test]
async fn changes_here_arrive_there() {
    let world = World::connected().await;
    let new = world.new_event("Kino", "Privat").await;
    assert_eq!(world.save(&new).await, 200);
    assert_eq!(world.edit("Arzt", "title", "Zahnarzt").await, 200);
    // Made due by the changes themselves.
    world.service.sync_due().await.unwrap();
    {
        let data = world.fake.data();
        assert!(data.with("SUMMARY:Kino").1.contains("TRIGGER:-PT10M"));
        let (path, raw) = data.with("SUMMARY:Zahnarzt");
        assert_eq!(path, format!("{HOME}a.ics"));
        assert!(raw.contains("UID:A\r\n") && raw.contains("X-KEEP:ja") && raw.contains("LOCATION:Mitte"));
    }
    world.fake.data().requests.clear();
    world.sync().await;
    assert!(!world.fake.data().requests.iter().any(|r| r.starts_with("PUT")), "sent only once");

    assert_eq!(world.delete(&world.event("Kino").await).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.fake.data().items.len(), 1);
    assert_eq!(world.titles().await, ["Zahnarzt"]);
}

#[tokio::test]
async fn changes_there_arrive_here() {
    let world = World::connected().await;
    let before = world.event("Arzt").await;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Zahnarzt", ""));
    world.fake.data().put("/1/calendars/family/z.ics", &event("Z", "Zoo", ""));
    world.sync().await;
    assert_eq!(world.titles().await, ["Zahnarzt", "Zoo"]);
    assert_eq!(world.event("Zahnarzt").await["id"], before["id"]);
    world.fake.data().remove(&format!("{HOME}a.ics"));
    world.sync().await;
    assert_eq!(world.titles().await, ["Zoo"]);
}

#[tokio::test]
async fn changes_on_both_sides_come_together() {
    let world = World::connected().await;
    let path = format!("{HOME}a.ics");
    // Different fields: both count.
    world.edit("Arzt", "notes", "nüchtern").await;
    world.fake.data().put(&path, &event("A", "Zahnarzt", "LOCATION:Mitte\n"));
    world.sync().await;
    assert_eq!(world.event("Zahnarzt").await["notes"], "nüchtern");
    assert!(world.fake.data().with("SUMMARY:Zahnarzt").1.contains("DESCRIPTION:nüchtern"));
    // The same field: the one from here.
    world.edit("Zahnarzt", "title", "Von hier").await;
    world.fake.data().put(&path, &event("A", "Von dort", ""));
    world.sync().await;
    assert_eq!(world.titles().await, ["Von hier"]);
    world.fake.data().with("SUMMARY:Von hier");
    // Deleted there, changed here: it stays.
    world.edit("Von hier", "title", "Bleibt").await;
    world.fake.data().remove(&path);
    world.sync().await;
    assert_eq!(world.titles().await, ["Bleibt"]);
    let (path, _) = world.fake.data().with("SUMMARY:Bleibt");
    // Deleted here, changed there: it comes back.
    world.delete(&world.event("Bleibt").await).await;
    world.fake.data().put(&path, &event("A", "Wieder da", ""));
    world.sync().await;
    assert_eq!(world.titles().await, ["Wieder da"]);
    assert_eq!(world.fake.data().items.len(), 1);
}

#[tokio::test]
async fn a_change_right_after_the_last_look_is_not_overwritten() {
    let world = World::connected().await;
    world.edit("Arzt", "notes", "x").await;
    world.fake.data().fail = Some(("PUT", Fail::With(412)));
    world.service.sync_due().await.unwrap();
    assert!(world.fake.data().with("SUMMARY:Arzt").1.contains("DESCRIPTION:x"), "tried again with the new version");
}

#[tokio::test]
async fn what_may_not_change_does_not() {
    let world = World::new().await;
    world.fake.data().put("/1/calendars/school/s.ics", &event("S", "Elternabend", ""));
    world.fake.data().put(&format!("{HOME}g.ics"), &event("G", "Runde", "ATTENDEE:mailto:b@example.com\n"));
    let mut world = world;
    world.connect("abcd-efgh").await;
    world.service.sync_due().await.unwrap();
    for title in ["Elternabend", "Runde"] {
        assert_eq!(world.edit(title, "title", "x").await, 422, "{title}");
        assert_eq!(world.delete(&world.event(title).await).await, 422, "{title}");
        assert_eq!(world.edit(title, "color", "red").await, 200, "the colour is only here");
    }
    world.service.sync_due().await.unwrap();
    assert_eq!(world.refused().await, 0);
    assert_eq!(world.save(&world.new_event("x", "Schule").await).await, 422);
    let mut task = world.new_event("x", "Privat").await;
    task["task"] = json!({ "done": false, "planned": true, "due": null, "minutes": 30 });
    assert_eq!(world.save(&task).await, 422);
    let mut lying = world.event("Runde").await;
    lying["locked"] = Value::Null;
    lying["title"] = json!("x");
    assert_eq!(world.save(&lying).await, 422);
    let home = world.calendar("Privat").await;
    assert_eq!(world.change(json!({ "calendars": { "delete": [{ "id": home["id"], "version": home["version"] }] } })).await, 422);
    world.sync().await;
    assert!(!world.fake.data().requests.iter().any(|r| r.starts_with("PUT") || r.starts_with("DELETE")));
}

#[tokio::test]
async fn a_refused_change_waits_for_the_user() {
    let world = World::connected().await;
    let id = world.event("Arzt").await["id"].clone();
    world.edit("Arzt", "title", "Nein").await;
    world.fake.data().fail = Some(("PUT", Fail::With(403)));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.snapshot().await["connections"][0]["refused"], json!([id]));
    world.fake.data().requests.clear();
    world.sync().await;
    assert!(!world.fake.data().requests.iter().any(|r| r.starts_with("PUT")), "not again by itself");
    assert_eq!(world.command(json!({ "action": "discard", "event": id })).await, 200);
    assert_eq!((world.titles().await, &world.snapshot().await["connections"][0]["refused"]), (vec!["Arzt".to_owned()], &json!([])));

    world.edit("Arzt", "title", "Doch").await;
    world.fake.data().fail = Some(("PUT", Fail::With(403)));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.command(json!({ "action": "sync" })).await, 200);
    world.service.sync_due().await.unwrap();
    world.fake.data().with("SUMMARY:Doch");
    assert_eq!(world.snapshot().await["connections"][0]["refused"], json!([]));

    // One that never got there disappears.
    let new = world.new_event("Neu", "Privat").await;
    world.save(&new).await;
    world.fake.data().fail = Some(("PUT", Fail::With(400)));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.command(json!({ "action": "discard", "event": new["id"] })).await, 200);
    assert_eq!(world.titles().await, ["Doch"]);

    // A refused deletion brings it back.
    world.delete(&world.event("Doch").await).await;
    world.fake.data().fail = Some(("DELETE", Fail::With(403)));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.titles().await, ["Doch"]);
}

#[tokio::test]
async fn an_interruption_neither_loses_nor_doubles_anything() {
    let world = World::connected().await;
    world.save(&world.new_event("Neu", "Privat").await).await;
    world.fake.data().fail = Some(("PUT", Fail::After));
    world.service.sync_due().await.unwrap();
    world.edit("Neu", "location", "Hier").await;
    world.sync().await;
    assert!(world.fake.data().with("SUMMARY:Neu").1.contains("LOCATION:Hier"));
    world.edit("Neu", "location", "Dort").await;
    world.fake.data().fail = Some(("PUT", Fail::After));
    world.service.sync_due().await.unwrap();
    world.sync().await;
    assert!(world.fake.data().with("SUMMARY:Neu").1.contains("LOCATION:Dort"));
    world.delete(&world.event("Neu").await).await;
    world.fake.data().fail = Some(("DELETE", Fail::After));
    world.service.sync_due().await.unwrap();
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

#[tokio::test]
async fn a_forgotten_marker_and_long_lists_lose_nothing() {
    let world = World::connected().await;
    for n in 0..7 {
        world.fake.data().put(&format!("{HOME}n{n}.ics"), &event(&format!("N{n}"), &format!("N{n}"), ""));
    }
    world.fake.data().page = 2;
    world.sync().await;
    assert_eq!(world.titles().await.len(), 8);
    world.edit("Arzt", "title", "Wartet").await;
    {
        let mut data = world.fake.data();
        data.remove(&format!("{HOME}n0.ics"));
        data.forgotten = 1000;
        data.page = usize::MAX;
    }
    world.sync().await;
    assert_eq!(world.titles().await, ["N1", "N2", "N3", "N4", "N5", "N6", "Wartet"]);
    world.fake.data().with("SUMMARY:Wartet");
}

#[tokio::test]
async fn moving_creates_first_and_then_deletes() {
    let world = World::connected().await;
    let mut moved = world.event("Arzt").await;
    moved["calendarId"] = world.calendar("Familie").await["id"].clone();
    world.save(&moved).await;
    world.fake.data().fail = Some(("PUT", Fail::With(503)));
    world.service.sync_due().await.unwrap();
    assert!(world.fake.data().with("SUMMARY:Arzt").0.starts_with(HOME), "stays until it has arrived");
    world.sync().await;
    let (path, raw) = world.fake.data().with("SUMMARY:Arzt");
    assert!(path.starts_with("/1/calendars/family/") && raw.contains("X-KEEP:ja") && !raw.contains("UID:A\r\n"));

    let mut own = world.event("Arzt").await;
    own["calendarId"] = world.calendar("Persönlich").await["id"].clone();
    world.save(&own).await;
    world.service.sync_due().await.unwrap();
    assert_eq!((world.fake.data().items.len(), world.titles().await), (0, vec!["Arzt".to_owned()]));
}

#[tokio::test]
async fn what_was_undone_before_the_sync_changes_nothing() {
    let world = World::connected().await;
    let mut arzt = world.event("Arzt").await;
    world.delete(&arzt).await;
    arzt["version"] = json!(0);
    arzt["notes"] = json!("neu");
    world.save(&arzt).await;
    world.service.sync_due().await.unwrap();
    assert!(world.fake.data().with("SUMMARY:Arzt").1.contains("DESCRIPTION:neu"));
    assert_eq!(world.fake.data().items.len(), 1);
}

#[tokio::test]
async fn a_password_that_stops_working_is_asked_for_again() {
    let mut world = World::connected().await;
    world.fake.data().password = "neu".into();
    world.edit("Arzt", "title", "Wartet").await;
    world.service.sync_due().await.unwrap();
    assert_eq!(world.snapshot().await["connections"][0]["state"], "signIn");
    world.fake.data().requests.clear();
    world.sync().await;
    assert!(world.fake.data().requests.is_empty(), "no more attempts, or the account gets blocked");

    let before = world.connection.clone();
    assert_eq!(world.connect("neu").await, 200);
    assert_eq!(world.connection, before);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.snapshot().await["connections"][0]["state"], "ready");
    world.fake.data().with("SUMMARY:Wartet");
}

#[tokio::test]
async fn an_outage_shows_only_when_it_lasts() {
    let world = World::connected().await;
    for expected in ["ready", "ready", "unavailable"] {
        world.fake.data().fail = Some(("PROPFIND", Fail::With(503)));
        world.sync().await;
        assert_eq!(world.snapshot().await["connections"][0]["state"], expected);
    }
    assert_eq!(world.titles().await, ["Arzt"]);
    world.sync().await;
    assert_eq!(world.snapshot().await["connections"][0]["state"], "ready");
}

#[tokio::test]
async fn a_calendar_no_longer_shared_disappears() {
    let world = World::connected().await;
    world.fake.data().put("/1/calendars/family/z.ics", &event("Z", "Zoo", ""));
    world.sync().await;
    world.fake.data().calendars.retain(|c| c.name != "Familie");
    world.sync().await;
    assert_eq!(world.titles().await, ["Arzt", "Zoo"], "one list without it can be a mistake");
    world.sync().await;
    world.sync().await;
    assert_eq!(world.titles().await, ["Arzt"]);
    assert_eq!(world.snapshot().await["calendars"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn disconnecting_removes_everything_here_and_nothing_there() {
    let world = World::connected().await;
    let ws = Uuid::parse_str(&world.workspace).unwrap();
    let count = async |table: &'static str| -> i64 {
        let mut tx = world.store.pool().begin().await.unwrap();
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(ws.to_string()).execute(&mut *tx).await.unwrap();
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("select count(*) from {table} where workspace_id = $1"))).bind(ws).fetch_one(&mut *tx).await.unwrap()
    };
    let mut tx = world.store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(ws.to_string()).execute(&mut *tx).await.unwrap();
    let sealed: Vec<u8> = sqlx::query_scalar("select sealed from credential where workspace_id = $1").bind(ws).fetch_one(&mut *tx).await.unwrap();
    drop(tx);
    assert!(!sealed.windows(4).any(|part| part == b"abcd"));
    assert_eq!(count("credential_access").await, 1);

    let path = format!("/api/workspaces/{}/connections/{}", world.workspace, world.connection);
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &path, None).await.0, 200);
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &path, None).await.0, 404);
    for table in ["connection", "credential", "remote", "sync_job"] {
        assert_eq!(count(table).await, 0, "{table}");
    }
    assert_eq!((world.titles().await.len(), world.snapshot().await["calendars"].as_array().unwrap().len()), (0, 1));
    assert_eq!(world.fake.data().items.len(), 1);
}

#[tokio::test]
async fn a_refused_move_that_is_taken_back_keeps_the_event() {
    let world = World::connected().await;
    world.move_to("Arzt", "Familie").await;
    world.fake.data().fail = Some(("PUT", Fail::With(403)));
    world.service.sync_due().await.unwrap();
    let id = world.event("Arzt").await["id"].clone();
    assert_eq!(world.command(json!({ "action": "discard", "event": id })).await, 200);
    assert_eq!(world.event("Arzt").await["calendarId"], world.calendar("Privat").await["id"]);
    world.sync().await;
    assert_eq!((world.titles().await, world.refused().await), (vec!["Arzt".to_owned()], 0));
    assert!(world.fake.data().with("SUMMARY:Arzt").0.starts_with(HOME));
}

#[tokio::test]
async fn a_calendar_that_goes_gives_back_what_did_not_arrive() {
    let world = World::connected().await;
    world.move_to("Arzt", "Familie").await;
    world.fake.data().calendars.retain(|c| c.name != "Familie");
    for _ in 0..4 {
        world.sync().await;
    }
    assert_eq!(world.event("Arzt").await["calendarId"], world.calendar("Privat").await["id"]);
    assert!(world.fake.data().with("SUMMARY:Arzt").0.starts_with(HOME));
}

#[tokio::test]
async fn what_the_user_does_while_a_change_is_sent_counts() {
    let world = World::connected().await;
    // Created and at once deleted.
    world.save(&world.new_event("Neu", "Privat").await).await;
    world.sync_while(async { assert_eq!(world.delete(&world.event("Neu").await).await, 200) }).await;
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
    // Created and at once moved.
    world.save(&world.new_event("Neu", "Privat").await).await;
    world.sync_while(world.move_to("Neu", "Familie")).await;
    world.sync().await;
    assert_eq!(world.titles().await, ["Arzt", "Neu"]);
    assert!(world.fake.data().with("SUMMARY:Neu").0.starts_with("/1/calendars/family/"));
    // Changed and at once deleted.
    world.edit("Arzt", "title", "Zahnarzt").await;
    world.sync_while(async { assert_eq!(world.delete(&world.event("Zahnarzt").await).await, 200) }).await;
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Neu".to_owned()], 1));
}

#[tokio::test]
async fn a_new_event_whose_answer_got_lost_can_be_deleted() {
    let world = World::connected().await;
    world.save(&world.new_event("Neu", "Privat").await).await;
    world.fake.data().fail = Some(("PUT", Fail::After));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.delete(&world.event("Neu").await).await, 200);
    world.sync().await;
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

#[tokio::test]
async fn an_answer_that_leaves_something_open_deletes_nothing() {
    let world = World::connected().await;
    let path = format!("{HOME}b.ics");
    world.fake.data().put(&path, &event("B", "Bad", ""));
    world.sync().await;
    world.fake.data().unclear = Some(HOME.into());
    for _ in 0..4 {
        world.sync().await;
    }
    assert_eq!(world.titles().await, ["Arzt", "Bad"]);
    {
        let mut data = world.fake.data();
        data.unclear = None;
        data.broken = vec![path.clone()];
        data.forgotten = 1000;
        data.put("/1/calendars/family/z.ics", &event("Z", "Zoo", ""));
    }
    world.edit("Arzt", "title", "Zahnarzt").await;
    world.sync().await;
    assert_eq!(world.titles().await, ["Bad", "Zahnarzt", "Zoo"], "one that cannot be read stops nothing else");
    world.fake.data().with("SUMMARY:Zahnarzt");
    {
        let mut data = world.fake.data();
        data.forgotten = 0;
        data.put(&path, &event("B", "Schwimmbad", ""));
    }
    world.sync().await;
    world.fake.data().broken.clear();
    world.sync().await;
    assert_eq!(world.titles().await, ["Schwimmbad", "Zahnarzt", "Zoo"], "looked at again until it can be read");
}

#[tokio::test]
async fn a_short_failure_is_no_refusal() {
    let world = World::connected().await;
    world.edit("Arzt", "title", "Zahnarzt").await;
    world.fake.data().fail = Some(("PUT", Fail::With(500)));
    world.service.sync_due().await.unwrap();
    assert_eq!(world.refused().await, 0);
    world.sync().await;
    world.fake.data().with("SUMMARY:Zahnarzt");
    world.delete(&world.event("Zahnarzt").await).await;
    world.fake.data().fail = Some(("DELETE", Fail::With(500)));
    world.service.sync_due().await.unwrap();
    assert!(world.titles().await.is_empty());
    world.sync().await;
    assert!(world.titles().await.is_empty() && world.fake.data().items.is_empty());
}

#[tokio::test]
async fn unsent_changes_in_a_calendar_that_became_read_only_are_reported() {
    let world = World::connected().await;
    for name in ["Eins", "Zwei"] {
        world.fake.data().put(&format!("/1/calendars/family/{name}.ics"), &event(name, name, ""));
    }
    world.sync().await;
    world.edit("Eins", "title", "Anders").await;
    world.delete(&world.event("Zwei").await).await;
    world.fake.data().calendars[1].writable = false;
    world.sync().await;
    assert_eq!((world.titles().await, world.refused().await), (vec!["Anders".to_owned(), "Arzt".into(), "Zwei".into()], 2));
    let id = world.event("Anders").await["id"].clone();
    assert_eq!(world.command(json!({ "action": "discard", "event": id })).await, 200);
    assert_eq!((world.titles().await, world.refused().await), (vec!["Arzt".to_owned(), "Eins".into(), "Zwei".into()], 1));
}

#[tokio::test]
async fn an_unsent_change_survives_what_the_app_cannot_read() {
    let world = World::connected().await;
    world.edit("Arzt", "notes", "wichtig").await;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", "STATUS:CANCELLED\n"));
    world.sync().await;
    assert_eq!((world.event("Arzt").await["notes"].clone(), world.refused().await), (json!("wichtig"), 1));
}

#[tokio::test]
async fn an_event_that_got_guests_meanwhile_is_not_deleted() {
    let world = World::connected().await;
    world.delete(&world.event("Arzt").await).await;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", "LOCATION:Mitte\nATTENDEE:mailto:b@example.com\n"));
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

#[tokio::test]
async fn an_account_is_synchronised_by_one_server_at_a_time() {
    let world = World::connected().await;
    world.fake.data().requests.clear();
    sqlx::query("update sync_job set busy_until = now() + interval '1 minute'").execute(world.store.pool()).await.unwrap();
    world.sync().await;
    assert!(world.fake.data().requests.is_empty());
    sqlx::query("update sync_job set busy_until = now()").execute(world.store.pool()).await.unwrap();
    world.sync().await;
    assert!(!world.fake.data().requests.is_empty());
}

#[tokio::test]
async fn the_same_account_is_connected_once() {
    let world = World::connected().await;
    let body = json!({ "provider": "icloud", "account": "ICH@Example.com", "password": "abcd-efgh", "tz": "Europe/Berlin" });
    let (_, body) = send(&world.api, Some(&world.token), "POST", &format!("/api/workspaces/{}/connections", world.workspace), Some(body)).await;
    assert_eq!(body["id"].as_str(), Some(world.connection.as_str()));
}

const INVITED: &str = "ORGANIZER;CN=Kim:mailto:kim@example.com\nATTENDEE:mailto:kim@example.com\nATTENDEE;RSVP=TRUE;PARTSTAT=NEEDS-ACTION:mailto:alias@example.com\nATTENDEE;PARTSTAT=ACCEPTED:mailto:lou@example.com\n";

async fn invited() -> World {
    let world = World::connected().await;
    world.fake.data().put(&format!("{HOME}i.ics"), &event("I", "Einladung", INVITED));
    world.sync().await;
    world
}

#[tokio::test]
async fn asking_for_another_time_needs_a_provider_that_can() {
    let world = invited().await;
    let id = world.event("Einladung").await["id"].clone();
    let ask = |event: &Value, start: &str, end: &str| json!({ "action": "propose", "event": event, "original": null, "start": start, "end": end });
    let (start, end) = ("2099-01-20T13:30:00Z", "2099-01-20T14:00:00Z");
    assert_eq!(world.command(ask(&id, start, end)).await, 403);
    assert_eq!(world.command(ask(&id, end, start)).await, 422);
    assert_eq!(world.command(ask(&id, "2020-01-20T13:30:00Z", "2020-01-20T14:00:00Z")).await, 422);
    assert_eq!(world.command(ask(&json!(uuid::Uuid::new_v4()), start, end)).await, 404);
    let mut date = ask(&id, start, end);
    date["original"] = json!("2027-01-18T10:00");
    assert_eq!(world.command(date).await, 422, "no series");
}

#[tokio::test]
async fn an_invitation_is_answered() {
    let world = invited().await;
    let mut event = world.event("Einladung").await;
    assert_eq!((&event["locked"], &event["answer"], &event["organizer"]["name"]), (&json!("invitation"), &json!("open"), &json!("Kim")));
    assert_eq!(event["guests"], json!([{ "email": "lou@example.com", "name": "", "optional": false, "answer": "accepted" }]));
    assert_eq!(world.edit("Einladung", "title", "x").await, 422);

    event["answer"] = json!("declined");
    assert_eq!(world.save(&event).await, 200);
    world.service.sync_due().await.unwrap();
    let (_, raw) = world.fake.data().with("Einladung");
    assert!(raw.contains("ATTENDEE;PARTSTAT=DECLINED:mailto:alias@example.com") && raw.contains("PARTSTAT=ACCEPTED:mailto:lou@example.com"), "{raw}");
    assert_eq!((world.event("Einladung").await["answer"].clone(), world.refused().await), (json!("declined"), 0));
}

#[tokio::test]
async fn an_answer_does_not_count_for_a_new_time() {
    let world = invited().await;
    assert_eq!(world.edit("Einladung", "answer", "accepted").await, 200);
    world.fake.data().put(&format!("{HOME}i.ics"), &event("I", "Einladung", INVITED).replace("T090000", "T080000"));
    world.sync().await;
    let event = world.event("Einladung").await;
    assert_eq!((&event["when"]["start"], &event["answer"]), (&json!("2026-12-23T08:00"), &json!("open")));
}

#[tokio::test]
async fn an_invitation_that_was_called_off_goes_even_with_an_unsent_answer() {
    let world = invited().await;
    world.edit("Einladung", "answer", "accepted").await;
    world.fake.data().remove(&format!("{HOME}i.ics"));
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

#[tokio::test]
async fn an_invitation_can_be_deleted() {
    let world = invited().await;
    assert_eq!(world.delete(&world.event("Einladung").await).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

#[tokio::test]
async fn guests_are_invited_and_their_answers_arrive() {
    let world = World::connected().await;
    let mut event = world.new_event("Runde", "Privat").await;
    event["guests"] = json!([{ "email": "lou@example.com", "name": "Lou", "optional": true, "answer": "accepted" }]);
    assert_eq!(world.save(&event).await, 200);
    assert_eq!(world.event("Runde").await["guests"][0]["answer"], "open", "nobody answers for others");
    world.service.sync_due().await.unwrap();
    let (path, raw) = world.fake.data().with("Runde");
    let raw = raw.replace("\r\n ", "");
    assert!(raw.contains("ORGANIZER:mailto:alias@example.com") && raw.contains("ROLE=OPT-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:lou@example.com"), "{raw}");

    world.fake.data().put(&path, &raw.replace("PARTSTAT=NEEDS-ACTION;RSVP=TRUE", "PARTSTAT=TENTATIVE"));
    // The user changes something else before the answer is here.
    world.edit("Runde", "location", "Büro").await;
    world.sync().await;
    let event = world.event("Runde").await;
    assert_eq!((&event["guests"][0]["answer"], &event["location"], &event["locked"]), (&json!("tentative"), &json!("Büro"), &Value::Null));
    assert!(world.fake.data().with("Runde").1.contains("PARTSTAT=TENTATIVE"));
}

#[tokio::test]
async fn guests_stay_with_their_calendar() {
    let world = World::connected().await;
    let mut event = world.new_event("Runde", "Privat").await;
    event["guests"] = json!([{ "email": "lou@example.com" }]);
    assert_eq!(world.save(&event).await, 200);
    let mut moved = world.event("Runde").await;
    moved["calendarId"] = world.calendar("Familie").await["id"].clone();
    assert_eq!(world.save(&moved).await, 422);
    let mut own = event.clone();
    own["id"] = json!(Uuid::new_v4());
    let calendars = world.snapshot().await["calendars"].clone();
    own["calendarId"] = calendars.as_array().unwrap().iter().find(|c| c["connection"].is_null()).unwrap()["id"].clone();
    assert_eq!(world.save(&own).await, 422, "nobody would write to them");
}

#[tokio::test]
async fn an_answer_of_a_guest_does_not_bring_back_what_was_deleted() {
    let world = World::connected().await;
    let mut event = world.new_event("Runde", "Privat").await;
    event["guests"] = json!([{ "email": "lou@example.com" }]);
    world.save(&event).await;
    world.service.sync_due().await.unwrap();
    let (path, raw) = world.fake.data().with("Runde");
    world.delete(&world.event("Runde").await).await;
    world.fake.data().put(&path, &raw.replace("NEEDS-ACTION", "ACCEPTED"));
    world.sync().await;
    assert_eq!((world.titles().await, world.fake.data().items.len()), (vec!["Arzt".to_owned()], 1));
}

const HOSTED: &str = "ORGANIZER:mailto:ich@example.com\nATTENDEE;PARTSTAT=ACCEPTED:mailto:ich@example.com\nATTENDEE;PARTSTAT=ACCEPTED:mailto:lou@example.com\n";

/// Runs it where the rows of the user are visible, and makes sure that it found some.
async fn as_user(world: &World, query: &'static str) {
    let mut tx = world.store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&world.workspace).execute(&mut *tx).await.unwrap();
    assert!(sqlx::query(query).execute(&mut *tx).await.unwrap().rows_affected() > 0, "{query}");
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn events_from_before_the_guests_are_read_again() {
    let world = invited().await;
    world.edit("Einladung", "color", "red").await;
    world.service.sync_due().await.unwrap();
    // As the last version left it.
    as_user(&world, "update event set locked = 'guests', guests = '[]', answer = null, organizer = null where title = 'Einladung'").await;
    as_user(&world, "update connection set home = null, addresses = '{}'").await;
    let before = world.fake.data().with("Einladung");
    world.sync().await;
    let event = world.event("Einladung").await;
    assert_eq!((&event["locked"], &event["guests"][0]["email"], &event["color"]), (&json!("invitation"), &json!("lou@example.com"), &json!("red")));
    assert_eq!(world.fake.data().with("Einladung"), before, "nothing was sent");
}

#[tokio::test]
async fn an_event_read_by_an_older_version_keeps_its_guests() {
    let world = World::connected().await;
    world.fake.data().put(&format!("{HOME}h.ics"), &event("H", "Runde", HOSTED));
    world.sync().await;
    as_user(&world, "update event set locked = 'guests', guests = '[]' where title = 'Runde'").await;
    let before = world.fake.data().with("Runde");
    assert_eq!(world.edit("Runde", "color", "red").await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.fake.data().with("Runde"), before);
}

#[tokio::test]
async fn a_new_address_shows_what_it_is_invited_to() {
    let world = invited().await;
    as_user(&world, "update connection set addresses = '{}'").await;
    world.fake.data().put(&format!("{HOME}i.ics"), &event("I", "Einladung", &format!("{INVITED}X-NEW:1\n")));
    world.sync().await;
    assert_eq!(world.event("Einladung").await["locked"], "guests");
    // A day later the account is looked at again.
    as_user(&world, "update connection set found_at = now() - interval '2 days'").await;
    world.sync().await;
    assert_eq!(world.event("Einladung").await["locked"], "invitation");
}

#[tokio::test]
async fn guests_are_not_invited_again_to_what_was_called_off() {
    let world = World::connected().await;
    let path = format!("{HOME}h.ics");
    world.fake.data().put(&path, &event("H", "Runde", HOSTED));
    world.sync().await;
    let mut round = world.event("Runde").await;
    round["reminders"] = json!([10]);
    assert_eq!(world.save(&round).await, 200);
    world.fake.data().remove(&path);
    world.sync().await;
    assert!(!world.titles().await.contains(&"Runde".to_owned()));
    assert!(!world.fake.data().with("").1.contains("SUMMARY:Runde"));
}

#[tokio::test]
async fn a_deleted_series_stays_deleted_when_a_guest_answers_one_date() {
    let world = World::connected().await;
    let path = format!("{HOME}h.ics");
    let series = event("H", "Runde", &format!("{HOSTED}RRULE:FREQ=WEEKLY\n"));
    world.fake.data().put(&path, &series);
    world.sync().await;
    assert_eq!(world.delete(&world.event("Runde").await).await, 200);
    let start = series.lines().find(|line| line.starts_with("DTSTART")).unwrap();
    let no = event("H", "Runde", &HOSTED.replace("ACCEPTED:mailto:lou", "DECLINED:mailto:lou")).replace("END:VEVENT", &format!("{}\nEND:VEVENT", start.replace("DTSTART", "RECURRENCE-ID")));
    let date = &no[no.find("BEGIN:VEVENT").unwrap()..no.find("END:VCALENDAR").unwrap()];
    world.fake.data().put(&path, &series.replace("END:VCALENDAR", &format!("{date}END:VCALENDAR")));
    world.sync().await;
    assert!(!world.titles().await.contains(&"Runde".to_owned()));
}

/// A day that is still ahead, whenever the tests run.
fn ahead(days: i64) -> String {
    (chrono::Utc::now() + chrono::TimeDelta::days(days)).format("%Y-%m-%d").to_string()
}

impl World {
    /// An own calendar next to the connected ones, with one event in three days.
    async fn with_private_event(&self) -> Value {
        let mut event = self.new_event("Therapie", "Persönlich").await;
        event["location"] = json!("Geheimweg 1");
        event["when"] = json!({ "kind": "timed", "start": format!("{}T09:00", ahead(3)), "end": format!("{}T10:00", ahead(3)), "tz": "Europe/Berlin" });
        assert_eq!(self.save(&event).await, 200);
        self.event("Therapie").await
    }
    async fn mirror(&self, target: &str, sources: &[&str]) -> u16 {
        self.mirror_titled(target, sources, &[]).await
    }
    async fn mirror_titled(&self, target: &str, sources: &[&str], titled: &[&str]) -> u16 {
        let mut ids = vec![];
        for source in sources {
            ids.push(self.calendar(source).await["id"].clone());
        }
        let mut shown = vec![];
        for source in titled {
            shown.push(self.calendar(source).await["id"].clone());
        }
        let path = format!("/api/workspaces/{}/mirrors/{}", self.workspace, self.calendar(target).await["id"].as_str().unwrap());
        send(&self.api, Some(&self.token), "POST", &path, Some(json!({ "sources": ids, "titled": shown }))).await.0.as_u16()
    }
    /// The copies at the provider.
    fn copies(&self) -> Vec<(String, String)> {
        let data = self.fake.data();
        let mut found: Vec<_> = data.items.iter().filter(|(_, (_, raw))| raw.contains("X-JK-COPY")).map(|(path, (_, raw))| (path.clone(), raw.clone())).collect();
        found.sort();
        found
    }
    async fn leave(&self, query: &str) -> u16 {
        send(&self.api, Some(&self.token), "DELETE", &format!("/api/workspaces/{}/connections/{}{query}", self.workspace, self.connection), None).await.0.as_u16()
    }
    fn puts(&self) -> usize {
        self.fake.data().requests.iter().filter(|request| request.starts_with("PUT")).count()
    }
}

#[tokio::test]
async fn others_see_only_that_the_time_is_taken() {
    let world = World::connected().await;
    let mut event = world.with_private_event().await;
    let titles = world.titles().await;
    assert_eq!(world.mirror("Privat", &["Persönlich"]).await, 200);
    world.service.sync_due().await.unwrap();
    let copies = world.copies();
    assert_eq!(copies.len(), 1);
    let (path, raw) = &copies[0];
    assert!(raw.contains("SUMMARY:Belegt") && raw.contains("CLASS:PRIVATE") && raw.contains(&format!("{}T090000", ahead(3).replace('-', ""))), "{raw}");
    assert!(!raw.contains("Therapie") && !raw.contains("Geheim") && !raw.contains("VALARM"));
    assert_eq!(world.titles().await, titles, "clients do not see copies");
    assert_eq!(world.snapshot().await["mirrors"][0]["sources"], json!([world.calendar("Persönlich").await["id"]]));

    // What nobody sees is not sent.
    let before = world.puts();
    event["title"] = json!("Zahnarzt");
    assert_eq!(world.save(&event).await, 200);
    world.sync().await;
    assert_eq!(world.puts(), before);

    // A new time moves the copy.
    let mut event = world.event("Zahnarzt").await;
    event["when"]["start"] = json!(format!("{}T08:00", ahead(4)));
    event["when"]["end"] = json!(format!("{}T09:00", ahead(4)));
    assert_eq!(world.save(&event).await, 200);
    world.service.sync_due().await.unwrap();
    let moved = world.copies();
    assert_eq!((moved.len(), &moved[0].0), (1, path));
    assert!(moved[0].1.contains(&format!("{}T080000", ahead(4).replace('-', ""))));

    assert_eq!(world.delete(&world.event("Zahnarzt").await).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn titles_come_along_where_the_user_wants_it() {
    let world = World::connected().await;
    let mut event = world.with_private_event().await;
    assert_eq!(world.mirror_titled("Privat", &["Persönlich"], &["Familie"]).await, 422);
    assert_eq!(world.mirror("Privat", &["Persönlich"]).await, 200);
    world.service.sync_due().await.unwrap();
    let path = world.copies().remove(0).0;

    assert_eq!(world.mirror_titled("Privat", &["Persönlich"], &["Persönlich"]).await, 200);
    world.service.sync_due().await.unwrap();
    let copies = world.copies();
    assert_eq!((copies.len(), &copies[0].0), (1, &path));
    let raw = &copies[0].1;
    assert!(raw.contains("SUMMARY:[Persönlich] Therapie") && raw.contains("CLASS:PRIVATE") && !raw.contains("Geheim"), "{raw}");
    assert_eq!(world.snapshot().await["mirrors"][0]["titled"], json!([world.calendar("Persönlich").await["id"]]));

    event["title"] = json!("Zahnarzt");
    assert_eq!(world.save(&event).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies()[0].1.contains("SUMMARY:[Persönlich] Zahnarzt"));
    let before = world.puts();
    world.sync().await;
    assert_eq!(world.puts(), before, "once is enough");

    // Taken back, nothing of it stays.
    assert_eq!(world.mirror("Privat", &["Persönlich"]).await, 200);
    world.service.sync_due().await.unwrap();
    let copies = world.copies();
    assert!(copies.len() == 1 && copies[0].1.contains("SUMMARY:Belegt") && !copies[0].1.contains("Zahnarzt"));
}

#[tokio::test]
async fn copies_get_the_color_the_user_wants() {
    let world = World::connected().await;
    world.with_private_event().await;
    let (target, source) = (world.calendar("Privat").await["id"].clone(), world.calendar("Persönlich").await["id"].clone());
    let path = format!("/api/workspaces/{}/mirrors/{}", world.workspace, target.as_str().unwrap());
    let paint = async |colors: Value| send(&world.api, Some(&world.token), "POST", &path, Some(json!({ "sources": [source], "colors": colors }))).await.0.as_u16();
    let of = |color: &str| json!({ source.as_str().unwrap(): color });
    assert_eq!(paint(of("#ff0000")).await, 422);
    assert_eq!(paint(json!({ target.as_str().unwrap(): "gray" })).await, 422);

    assert_eq!(paint(of("gray")).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.snapshot().await["mirrors"][0]["colors"], of("gray"));
    assert!(world.copies()[0].1.contains("COLOR:gray"));
    let before = world.puts();
    world.sync().await;
    assert_eq!(world.puts(), before, "once is enough");

    assert_eq!(paint(json!({})).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies().len() == 1 && !world.copies()[0].1.contains("COLOR"));
}

#[tokio::test]
async fn copies_come_back_as_they_were() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    let (path, raw) = world.copies().remove(0);
    world.fake.data().put(&path, &raw.replace("Belegt", "Kaffee"));
    world.sync().await;
    assert!(world.copies()[0].1.contains("SUMMARY:Belegt"));
    let before = world.puts();
    world.sync().await;
    assert_eq!(world.puts(), before, "once is enough");

    world.fake.data().remove(&path);
    world.sync().await;
    world.service.sync_due().await.unwrap();
    assert_eq!(world.copies().len(), 1);
}

#[tokio::test]
async fn copies_speak_the_language_of_the_user() {
    let world = World::connected().await;
    world.with_private_event().await;
    let titles = world.titles().await;
    let speak = async |query: &str| {
        assert_eq!(send(&world.api, Some(&world.token), "GET", &format!("/api/session?{query}"), None).await.0, 200);
        world.service.sync_due().await.unwrap();
        world.sync().await;
        let copies = world.copies();
        assert_eq!(copies.len(), 1);
        assert_eq!(world.titles().await, titles, "a copy is one whatever it is called");
        let summary = copies[0].1.lines().find_map(|line| line.trim_end().strip_prefix("SUMMARY:")).unwrap().to_owned();
        (copies[0].0.clone(), summary)
    };
    assert_eq!(world.mirror("Privat", &["Persönlich"]).await, 200);
    // Nobody said a language yet.
    let (path, title) = speak("").await;
    assert_eq!(title, "Belegt");
    assert_eq!(speak("lang=en-GB").await, (path.clone(), "Busy".into()));

    // Another device in another language does not rename everything, only a choice does.
    let before = world.puts();
    assert_eq!(speak("lang=de").await, (path.clone(), "Busy".into()));
    assert_eq!(world.puts(), before);
    assert_eq!(speak("lang=de&chosen=true").await, (path.clone(), "Belegt".into()));
    // Without texts for it, it is English like everything else the server writes.
    assert_eq!(speak("lang=xx&chosen=true").await, (path, "Busy".into()));
}

#[tokio::test]
async fn a_german_user_gets_german_copies() {
    let world = World::connected().await;
    world.with_private_event().await;
    let (status, _) = send(&world.api, Some(&world.token), "GET", "/api/session?lang=de-AT", None).await;
    assert_eq!(status, 200);
    assert_eq!(world.mirror("Privat", &["Persönlich"]).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies()[0].1.contains("SUMMARY:Belegt"));
}

#[tokio::test]
async fn copies_in_both_directions_do_not_multiply() {
    let world = World::connected().await;
    world.with_private_event().await;
    assert_eq!(world.mirror("Privat", &["Persönlich", "Familie"]).await, 200);
    assert_eq!(world.mirror("Familie", &["Privat"]).await, 200);
    assert_eq!(world.mirror("Persönlich", &["Privat", "Familie"]).await, 200);
    for _ in 0..3 {
        world.sync().await;
    }
    assert_eq!(world.copies().len(), 1);
    // An installation elsewhere made this one.
    let foreign = event("F", "Belegt", "X-JK-COPY:x/00000000-0000-4000-8000-000000000001/F\n").replace("20261223", &ahead(5).replace('-', ""));
    world.fake.data().put("/1/calendars/family/f.ics", &foreign);
    world.sync().await;
    world.sync().await;
    assert_eq!(world.copies().len(), 2);
    // The user sees when others are busy, but not the own copies.
    assert_eq!(world.titles().await.iter().filter(|title| *title == "Belegt").count(), 1);
}

#[tokio::test]
async fn a_series_is_copied_date_by_date() {
    let world = World::connected().await;
    let mut event = world.with_private_event().await;
    event["rule"] = json!("FREQ=WEEKLY;COUNT=5");
    assert_eq!(world.save(&event).await, 200);
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    let copies = world.copies();
    assert!(copies.len() == 5 && copies.iter().all(|(_, raw)| !raw.contains("RRULE")));
}

#[tokio::test]
async fn nothing_stays_behind_when_copying_ends() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    assert_eq!(world.mirror("Privat", &[]).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies().is_empty());
    assert_eq!(world.snapshot().await["mirrors"], json!([]));

    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    // The provider does not answer, so the user decides.
    world.fake.data().fail = Some(("DELETE", Fail::With(503)));
    assert_eq!(world.leave("").await, 423);
    assert_eq!(world.copies().len(), 1);
    world.fake.data().fail = None;
    assert_eq!(world.leave("").await, 200);
    assert!(world.copies().is_empty());
    assert_eq!(world.titles().await, ["Therapie"]);
}

#[tokio::test]
async fn an_account_can_go_although_copies_stay() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    world.fake.data().fail = Some(("DELETE", Fail::With(503)));
    assert_eq!(world.leave("?anyway=true").await, 200);
    assert_eq!(world.snapshot().await["connections"], json!([]));
}

#[tokio::test]
async fn deleting_the_app_account_takes_the_copies_along() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &format!("/api/workspaces/{}/account", world.workspace), None).await.0, 200);
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn not_every_calendar_can_be_copied_to() {
    let world = World::connected().await;
    assert_eq!(world.mirror("Schule", &["Persönlich"]).await, 422);
    assert_eq!(world.mirror("Privat", &["Privat"]).await, 422);
    // One that became read only can lose sources but not gain any.
    assert_eq!(world.mirror("Familie", &["Persönlich", "Privat"]).await, 200);
    world.fake.data().calendars.iter_mut().find(|one| one.name == "Familie").unwrap().writable = false;
    world.sync().await;
    assert_eq!(world.mirror("Familie", &["Persönlich", "Schule"]).await, 422);
    assert_eq!(world.mirror("Familie", &["Persönlich"]).await, 200);
    assert_eq!(world.mirror("Familie", &[]).await, 200);
    // An own calendar with copies in it can be deleted like any other.
    let id = Uuid::new_v4();
    world.change(json!({ "calendars": { "upsert": [{ "id": id, "name": "Arbeit", "color": "red", "visible": true }] } })).await;
    world.with_private_event().await;
    assert_eq!(world.mirror("Arbeit", &["Persönlich"]).await, 200);
    let work = world.calendar("Arbeit").await;
    assert_eq!(world.change(json!({ "calendars": { "delete": [{ "id": id, "version": work["version"] }] } })).await, 200);
    assert_eq!(world.snapshot().await["mirrors"], json!([]));
}

#[tokio::test]
async fn a_copy_the_provider_keeps_is_not_forgotten() {
    let world = World::connected().await;
    let event = world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    world.fake.data().fail = Some(("DELETE", Fail::With(403)));
    assert_eq!(world.delete(&event).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.copies().len(), 1);
    assert_eq!(world.snapshot().await["mirrors"][0]["refused"], 1);
    assert_eq!(world.command(json!({ "action": "sync" })).await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn leaving_asks_whenever_a_copy_stays() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    world.fake.data().fail = Some(("DELETE", Fail::With(403)));
    assert_eq!(world.leave("").await, 423);
}

#[tokio::test]
async fn leaving_asks_when_the_calendar_can_only_be_read() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    world.fake.data().calendars.iter_mut().find(|calendar| calendar.name == "Privat").unwrap().writable = false;
    world.sync().await;
    assert_eq!(world.leave("").await, 423);
    let account = format!("/api/workspaces/{}/account", world.workspace);
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &account, None).await.0, 423);
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &format!("{account}?anyway=true"), None).await.0, 200);
}

#[tokio::test]
async fn copies_that_stayed_are_found_again() {
    let mut world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    let old = world.copies();
    assert_eq!(world.leave("?anyway=true").await, 200);
    world.connect("abcd-efgh").await;
    world.service.sync_due().await.unwrap();
    // Nobody asked for them any more.
    world.service.sync_due().await.unwrap();
    assert!(!old.is_empty() && world.copies().is_empty());
}

#[tokio::test]
async fn a_long_series_goes_completely() {
    let world = World::connected().await;
    let mut event = world.with_private_event().await;
    event["rule"] = json!("FREQ=DAILY");
    assert_eq!(world.save(&event).await, 200);
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    assert!(world.copies().len() > 170);
    assert_eq!(world.leave("").await, 200);
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn a_copy_on_its_way_does_not_slip_through() {
    let world = Arc::new(World::connected().await);
    world.with_private_event().await;
    let (reached, go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    world.fake.data().hold = Some((reached.clone(), go.clone()));
    world.mirror("Privat", &["Persönlich"]).await;
    let service = world.service.clone();
    let sync = tokio::spawn(async move { service.sync_due().await.unwrap() });
    reached.notified().await;
    let leave = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        go.notify_one();
    };
    let (status, ()) = tokio::join!(world.leave(""), leave);
    sync.await.unwrap();
    assert_eq!((status, world.copies().len()), (200, 0));
}

#[tokio::test]
async fn servers_of_users_are_connected_by_their_address() {
    let mut world = World::new().await;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", ""));
    let login = |provider: &str, server: &str, password: &str| json!({ "provider": provider, "server": server, "account": " Kim ", "password": password, "tz": "Europe/Berlin" });
    let cloud = format!("{}cloud/index.php/apps/calendar", world.fake.url);
    assert_eq!(world.connect_to(login("nextcloud", &cloud, "falsch")).await, 403);
    for inside in ["", "http://127.0.0.1:1/", "https://127.0.0.1/", "https://10.0.0.1/"] {
        assert_eq!(world.connect_to(login("nextcloud", inside, "abcd-efgh")).await, 422, "{inside}");
    }
    assert_eq!(world.connect_to(login("nextcloud", "https://localhost/", "abcd-efgh")).await, 502);
    assert_eq!(world.connect_to(login("other", &cloud, "abcd-efgh")).await, 422);

    assert_eq!(world.connect_to(login("nextcloud", &cloud, "abcd-efgh")).await, 200);
    world.service.sync_due().await.unwrap();
    let connection = world.snapshot().await["connections"][0].clone();
    assert_eq!((&connection["provider"], &connection["account"], &connection["server"]), (&json!("nextcloud"), &json!("Kim"), &json!(format!("{}cloud/", world.fake.url))));
    assert_eq!(world.edit("Arzt", "title", "Zahnarzt").await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.fake.data().with("SUMMARY:Zahnarzt").1.contains("X-KEEP:ja"));

    // The same name on another server is another account.
    let other = login("caldav", &world.fake.url.clone(), "abcd-efgh");
    assert_eq!(world.connect_to(other).await, 200);
    assert_eq!(world.snapshot().await["connections"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_server_that_cannot_tell_what_changed_works_too() {
    let mut world = World::new().await;
    world.fake.data().simple = true;
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Arzt", ""));
    world.fake.data().put(&format!("{HOME}b.ics"), &event("B", "Essen", ""));
    let login = json!({ "provider": "caldav", "server": world.fake.url, "account": "Kim", "password": "abcd-efgh", "tz": "Europe/Berlin" });
    assert_eq!(world.connect_to(login).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.titles().await, ["Arzt", "Essen"]);
    world.fake.data().put(&format!("{HOME}a.ics"), &event("A", "Zahnarzt", ""));
    world.fake.data().remove(&format!("{HOME}b.ics"));
    world.fake.data().requests.clear();
    world.sync().await;
    assert_eq!(world.titles().await, ["Zahnarzt"]);
    assert_eq!(world.edit("Zahnarzt", "title", "Kino").await, 200);
    world.service.sync_due().await.unwrap();
    assert!(world.fake.data().with("SUMMARY:Kino").1.contains("UID:A"));
}

#[tokio::test]
async fn a_calendar_in_two_accounts_keeps_its_copies() {
    let mut world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    let copies = world.copies();
    let first = world.connection.clone();
    let url = world.fake.url.clone();
    assert_eq!(world.connect_to(json!({ "provider": "caldav", "server": url, "account": "Kim", "password": "abcd-efgh", "tz": "Europe/Berlin" })).await, 200);
    for _ in 0..3 {
        world.sync().await;
    }
    assert_eq!(world.copies(), copies);
    // Leaving with the other account takes nothing along.
    assert_eq!(world.leave("").await, 200);
    world.sync().await;
    assert_eq!(world.copies(), copies);
    world.connection = first;
    assert_eq!(world.leave("").await, 200);
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn what_someone_makes_of_a_copy_is_theirs() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    let (path, raw) = world.copies().remove(0);
    let name = path.rsplit('/').next().unwrap().trim_end_matches(".ics").to_owned();
    let own = raw.replace(&format!("UID:{name}"), "UID:neu").replace("SUMMARY:Belegt", "SUMMARY:Zahnarzt");
    world.fake.data().put(&format!("{HOME}neu.ics"), &own);
    world.sync().await;
    world.sync().await;
    assert_eq!(world.titles().await, ["Arzt", "Therapie", "Zahnarzt"]);
    assert_eq!(world.leave("").await, 200);
    assert_eq!(world.copies().len(), 1);
    assert!(world.fake.data().with("SUMMARY:Zahnarzt").1.contains("UID:neu"));
}

#[tokio::test]
async fn copies_that_stay_after_the_end_are_shown() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    world.fake.data().fail = Some(("DELETE", Fail::With(403)));
    assert_eq!(world.mirror("Privat", &[]).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!(world.snapshot().await["mirrors"], json!([{ "target": world.calendar("Privat").await["id"], "sources": [], "titled": [], "colors": {}, "refused": 1 }]));
    // The next day.
    sqlx::query("update mirror_job set done_on = current_date - 1").execute(world.store.pool()).await.unwrap();
    world.service.reflect_due().await.unwrap();
    world.sync().await;
    assert_eq!(world.snapshot().await["mirrors"], json!([]));
    assert!(world.copies().is_empty());
}

#[tokio::test]
async fn leaving_goes_on_when_the_client_hangs_up() {
    let world = World::connected().await;
    world.with_private_event().await;
    world.mirror("Privat", &["Persönlich"]).await;
    world.service.sync_due().await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(1), world.leave("")).await.is_err());
    for _ in 0..50 {
        if world.snapshot().await["connections"] == json!([]) {
            assert!(world.copies().is_empty());
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("still connected");
}

/// Books the first free time of a new page that writes into this calendar. Gives the secret and the title.
async fn booked(world: &World, calendar: &str) -> (String, String) {
    let path = format!("/api/workspaces/{}/booking", world.workspace);
    let ask = async |command: Value| {
        let (status, body) = send(&world.api, Some(&world.token), "POST", &path, Some(command)).await;
        assert_eq!(status, 200, "{body}");
        body
    };
    let handle = format!("h-{}", &Uuid::new_v4().simple().to_string()[..20]);
    let setup = ask(json!({ "action": "savePage", "page": { "handle": handle, "name": "Ada" }, "tz": "UTC", "hours": "x" })).await;
    ask(json!({ "action": "saveOffer", "offer": {
        "id": Uuid::new_v4(), "slug": "talk", "title": "Gespräch", "description": "", "minutes": 60, "step": 60, "before": 0, "after": 0,
        "notice": 0, "ahead": 60, "perDay": null, "confirm": false, "active": true, "scheduleId": setup["schedules"][0]["id"], "calendarId": world.calendar(calendar).await["id"],
    } })).await;
    let day = |days| (chrono::Utc::now() + chrono::Duration::days(days)).format("%Y-%m-%dT00:00:00Z").to_string();
    let page = format!("/api/pages/{handle}/talk");
    let (_, free) = send(&world.api, None, "GET", &format!("{page}?from={}&to={}", day(7), day(14)), None).await;
    let key = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let visitor = json!({ "name": "Gast", "email": "gast@example.com", "tz": "UTC" });
    let (status, body) = send(&world.api, None, "POST", &page, Some(json!({ "key": key, "start": free["slots"][0], "visitor": visitor }))).await;
    assert_eq!(status, 200, "{body}");
    (key, "Gespräch: Gast".into())
}
async fn booking_status(world: &World, key: &str) -> String {
    let (_, seen) = send(&world.api, None, "POST", "/api/booking", Some(json!({ "key": key, "wish": { "action": "show" } }))).await;
    seen["status"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_booking_survives_another_calendar_at_the_provider() {
    let world = World::connected().await;
    let (key, title) = booked(&world, "Privat").await;
    world.sync().await;
    let (path, raw) = world.fake.data().with(&title);
    world.fake.data().remove(&path);
    world.fake.data().put("/1/calendars/family/moved.ics", &raw);
    world.sync().await;
    assert_eq!(world.event(&title).await["calendarId"], world.calendar("Familie").await["id"]);
    assert_eq!(booking_status(&world, &key).await, "accepted");
    let cancel = json!({ "key": key, "wish": { "action": "cancel" } });
    assert_eq!(send(&world.api, None, "POST", "/api/booking", Some(cancel)).await.0, 200);
    world.sync().await;
    assert!(!world.fake.data().items.values().any(|(_, raw)| raw.contains(&title)), "the right event goes");
}

#[tokio::test]
async fn a_booking_outlives_a_disconnected_account_but_not_its_event() {
    let mut world = World::connected().await;
    let (key, title) = booked(&world, "Privat").await;
    world.sync().await;
    let path = format!("/api/workspaces/{}/connections/{}", world.workspace, world.connection);
    assert_eq!(send(&world.api, Some(&world.token), "DELETE", &path, None).await.0, 200);
    assert_eq!(booking_status(&world, &key).await, "accepted");
    assert_eq!(world.connect("abcd-efgh").await, 200);
    world.sync().await;
    let item = world.fake.data().with(&title).0;
    world.fake.data().remove(&item);
    world.sync().await;
    assert_eq!(booking_status(&world, &key).await, "cancelled");
}

impl World {
    async fn offered(&self) -> Vec<(String, bool)> {
        let snapshot = self.snapshot().await;
        let all = snapshot["connections"][0]["calendars"].as_array().unwrap();
        all.iter().map(|one| (one["name"].as_str().unwrap().to_owned(), one["chosen"] == true)).collect()
    }
    async fn choose(&self, name: &str, chosen: bool) -> u16 {
        let snapshot = self.snapshot().await;
        let all = snapshot["connections"][0]["calendars"].as_array().unwrap();
        let id = &all.iter().find(|one| one["name"] == name).unwrap()["id"];
        self.command(json!({ "action": "choose", "calendar": id, "chosen": chosen })).await
    }
    async fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.snapshot().await["calendars"].as_array().unwrap().iter().filter(|c| c["connection"].is_string()).map(|c| c["name"].as_str().unwrap().to_owned()).collect();
        names.sort();
        names
    }
}

#[tokio::test]
async fn only_chosen_calendars_come_here() {
    let world = World::connected().await;
    world.fake.data().put("/1/calendars/family/z.ics", &event("Z", "Zoo", ""));
    world.sync().await;
    let all = |family| vec![("Privat".to_owned(), true), ("Familie".to_owned(), family), ("Schule".to_owned(), true)];
    assert_eq!(world.offered().await, all(true), "own ones first");
    let there = world.fake.data().items.clone();

    assert_eq!(world.choose("Familie", false).await, 200);
    assert_eq!((world.offered().await, world.names().await, world.titles().await), (all(false), vec!["Privat".into(), "Schule".into()], vec!["Arzt".into()]));
    world.fake.data().requests.clear();
    for _ in 0..4 {
        world.sync().await;
    }
    assert_eq!((world.offered().await, world.titles().await), (all(false), vec!["Arzt".into()]), "it stays away");
    assert!(world.fake.data().items == there && !world.fake.data().requests.iter().any(|one| one.contains("family") || one.starts_with("PUT") || one.starts_with("DELETE")));

    assert_eq!(world.choose("Familie", true).await, 200);
    world.service.sync_due().await.unwrap();
    assert_eq!((world.offered().await, world.titles().await), (all(true), vec!["Arzt".into(), "Zoo".into()]));
    // Nothing of someone else, and nothing that is not there.
    assert_eq!(world.command(json!({ "action": "choose", "calendar": Uuid::new_v4(), "chosen": false })).await, 404);
}

#[tokio::test]
async fn a_choice_that_a_running_sync_missed_holds() {
    let world = World::connected().await;
    world.save(&world.new_event("Kino", "Privat").await).await;
    world.sync_while(async { assert_eq!(world.choose("Familie", false).await, 200) }).await;
    // As if that sync had brought it back.
    let mut tx = world.store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&world.workspace).execute(&mut *tx).await.unwrap();
    sqlx::query("insert into calendar (workspace_id, id, name, color, visible, connection_id, path) select workspace_id, gen_random_uuid(), name, 'blue', true, connection_id, path from calendar_choice where name = 'Familie'").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    world.sync().await;
    assert_eq!(world.names().await, ["Privat", "Schule"]);
}

#[tokio::test]
async fn a_calendar_in_use_cannot_be_left_out() {
    let world = World::connected().await;
    assert_eq!(world.edit("Arzt", "title", "Zahnarzt").await, 200);
    assert_eq!(world.choose("Privat", false).await, 409, "the change would be lost");
    world.service.sync_due().await.unwrap();
    let home = world.snapshot().await["calendars"].as_array().unwrap().iter().find(|c| c["connection"].is_null()).unwrap()["name"].as_str().unwrap().to_owned();
    assert_eq!(world.mirror("Familie", &[&home]).await, 200);
    assert_eq!(world.choose("Familie", false).await, 403, "copies would stay there");

    let (key, title) = booked(&world, "Privat").await;
    world.sync().await;
    assert_eq!(world.choose("Privat", false).await, 403, "bookings go there");
    assert_eq!(world.names().await, ["Familie", "Privat", "Schule"]);
    assert_eq!(booking_status(&world, &key).await, "accepted");

    // Without its booking type the calendar may go. The booking stays as it is, here and there.
    let path = format!("/api/workspaces/{}/booking", world.workspace);
    let setup = send(&world.api, Some(&world.token), "GET", &path, None).await.1;
    let gone = json!({ "action": "deleteOffer", "id": setup["offers"][0]["id"] });
    assert_eq!(send(&world.api, Some(&world.token), "POST", &path, Some(gone)).await.0, 200);
    assert_eq!(world.choose("Privat", false).await, 200);
    world.sync().await;
    assert_eq!(booking_status(&world, &key).await, "accepted");
    world.fake.data().with(&title);
}
