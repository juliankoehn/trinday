//! What goes on and what pauses when a plan ends, and who hears of it.
mod common;

use std::sync::{Arc, Mutex as Shared};

use app::post::{Letter, Post, Unsent};
use app::Service;
use app::ending::EndingStore;
use axum::Router;
use common::crew::{Crew, times};
use common::host::{Host, key};
use common::{User, database, master, nowhere};
use serde_json::{Value, json};
use server::{DevIdentity, router};
use sqlx::Row;
use store_pg::PgStore;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

#[derive(Default)]
struct Outbox(Shared<Vec<Letter>>);
impl Post for Outbox {
    fn address(&self) -> &str {
        "termine@trinday.test"
    }
    async fn send(&self, letter: Letter) -> Result<(), Unsent> {
        self.0.lock().unwrap().push(letter);
        Ok(())
    }
}
impl Outbox {
    /// Those to this address since the last time.
    fn take(&self, to: &str) -> Vec<Letter> {
        let mut all = self.0.lock().unwrap();
        let (mine, others) = std::mem::take(&mut *all).into_iter().partition(|letter| letter.to == to);
        *all = others;
        mine
    }
}

type App = Arc<Service<DevIdentity, PgStore, caldav::CalDav>>;

/// The server looks at everyone's plans, and all tests share one database. So one after the other.
static TURN: Mutex<()> = Mutex::const_new(());

async fn open(people: usize) -> (MutexGuard<'static, ()>, Router, App, Vec<String>) {
    let turn = TURN.lock().await;
    let tokens: Vec<_> = (0..people).map(|_| Uuid::new_v4().to_string()).collect();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new(tokens.iter().map(|token| (token.clone(), token.clone())));
    let service = Arc::new(Service::new(identity, store, nowhere()).with_teams().with_plans());
    (turn, router(service.clone()), service, tokens)
}

impl User<'_> {
    async fn trial(&self, until: &str) {
        self.force(&format!("insert into billing (workspace_id, trial_until) values (app_workspace(), {until}) on conflict (workspace_id) do update set trial_until = excluded.trial_until")).await;
    }
    async fn plan(&self) -> Value {
        self.at("GET", "plan", None).await.1
    }
    async fn address(&self) -> String {
        let address = format!("{}@example.com", Uuid::new_v4());
        let store = PgStore::connect(&database(), master()).await.unwrap();
        let mut tx = store.pool().begin().await.unwrap();
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&self.workspace).execute(&mut *tx).await.unwrap();
        let done = sqlx::query("update app_user set email = $1, lang = 'de' where id = (select user_id from membership where workspace_id = app_workspace())").bind(&address).execute(&mut *tx).await.unwrap();
        assert_eq!(done.rows_affected(), 1);
        tx.commit().await.unwrap();
        address
    }
}
const LATER: &str = "now() + interval '10 days'";
const OVER: &str = "now() - interval '1 minute'";

/// Another offer of the same host, with this name in the address.
fn another(host: &Host<'_>, slug: &str, change: Value) -> Value {
    let mut offer = host.offer.clone();
    offer.as_object_mut().unwrap().extend(json!({ "id": Uuid::new_v4(), "slug": slug }).as_object().unwrap().clone());
    offer.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    offer
}
fn save(offer: &Value) -> Value {
    json!({ "action": "saveOffer", "offer": offer })
}
async fn page(api: &Router, handle: &str) -> Vec<String> {
    let (status, body) = common::send(api, None, "GET", &format!("/api/pages/{handle}"), None).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.to_string().contains("plan"), "guests learn nothing about plans");
    body["offers"].as_array().unwrap().iter().map(|offer| offer["slug"].as_str().unwrap().into()).collect()
}
async fn looks(host: &Host<'_>, slug: &str) -> (Value, usize) {
    let range = format!("from={}&to={}", common::host::text(common::host::wednesday("00:00")), common::host::text(common::host::wednesday("23:00")));
    let (status, body) = common::send(host.user.api, None, "GET", &format!("/api/pages/{}/{slug}?{range}", host.handle), None).await;
    assert_eq!(status, 200, "{body}");
    (body["nobody"].clone(), times(&body).len())
}

#[tokio::test]
async fn one_offer_stays_and_the_others_come_back() {
    let (_turn, api, _, tokens) = open(1).await;
    let mut host = Host::open(&api, &tokens[0]).await;
    host.user.trial(LATER).await;
    host.save(json!({ "after": 10 })).await;
    let (short, long) = (another(&host, "short", json!({ "after": 0 })), another(&host, "long", json!({ "after": 0 })));
    host.ask(save(&short)).await;
    host.ask(save(&long)).await;
    assert_eq!(page(&api, &host.handle).await.len(), 3);
    let before = host.user.plan().await;
    assert_eq!((&before["paused"]["offers"], &before["pausing"]["offers"], &before["fits"]), (&json!([]), &json!([host.offer["id"], long["id"]]), &json!([short["id"], long["id"]])));

    host.user.trial(OVER).await;
    assert_eq!(page(&api, &host.handle).await, ["short"], "the oldest that needs no plan");
    assert_eq!(looks(&host, "talk").await, (json!(true), 0), "the link only says that there is nothing");
    assert_eq!(host.book("10:00").await.0, 409, "nor by asking directly");
    assert!(looks(&host, "short").await.1 > 0);

    let keep = |id: &Value| host.user.at("POST", "plan", Some(json!({ "action": "keepOffer", "id": id })));
    let (status, after) = keep(&long["id"]).await;
    assert_eq!((status, &after["paused"]["offers"]), (200, &json!([host.offer["id"], short["id"]])));
    assert_eq!(page(&api, &host.handle).await, ["long"]);
    assert_eq!(keep(&host.offer["id"]).await.0, 422, "it needs a plan");
    assert_eq!(keep(&json!(Uuid::new_v4())).await.0, 422);

    // Paused ones do not count when something is saved.
    host.ask(save(&long)).await;
    host.ask(save(&short)).await;
    assert_eq!(host.try_ask(save(&another(&host, "new", json!({ "after": 0 })))).await.0, 402);
    assert_eq!(host.try_ask(save(&host.offer)).await.0, 402);

    host.user.trial(LATER).await;
    assert_eq!(page(&api, &host.handle).await.len(), 3, "all are back, with nothing to set up");
    assert_eq!(host.user.plan().await["paused"], json!({ "offers": [], "copies": [] }));
}

#[tokio::test]
async fn what_is_booked_goes_on() {
    let (_turn, api, _, tokens) = open(1).await;
    let mut host = Host::open(&api, &tokens[0]).await;
    host.user.trial(LATER).await;
    host.save(json!({ "after": 10 })).await;
    let keys = [key(), key(), key()];
    assert_eq!(host.book_with(&keys[0], "09:00").await.0, 200);
    assert_eq!(host.book_with(&keys[1], "11:00").await.0, 200);
    host.save(json!({ "confirm": true })).await;
    assert_eq!(host.book_with(&keys[2], "14:00").await.0, 200);
    host.save(json!({ "confirm": false })).await;
    host.user.trial(OVER).await;

    let [first, second, third] = keys.map(|key| json!(key));
    let (_, shown) = host.wish(&first, json!({ "action": "show" })).await;
    assert_eq!(shown["status"], "accepted", "{shown}");
    assert_eq!(shown["slug"], Value::Null, "it leads to no page without times");
    let move_to = json!({ "action": "move", "start": common::host::text(common::host::wednesday("16:00")) });
    let (status, moved) = host.wish(&first, move_to).await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!(host.wish(&second, json!({ "action": "cancel", "reason": "" })).await.0, 200);
    let waiting = host.bookings().await.into_iter().find(|one| one["status"] == "pending").unwrap();
    host.ask(json!({ "action": "accept", "id": waiting["id"] })).await;
    assert_eq!(host.wish(&third, json!({ "action": "show" })).await.1["status"], "accepted");

    // What the user switched off stays as it was: nobody moves anything there.
    host.save(json!({ "active": false })).await;
    let again = json!({ "action": "move", "start": common::host::text(common::host::wednesday("10:00")) });
    assert_eq!(host.wish(&first, again).await.0, 404);
}
/// How many copies there are in each of the calendars.
async fn copies(user: &User<'_>, calendars: &[&str]) -> Vec<i64> {
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&user.workspace).execute(&mut *tx).await.unwrap();
    let mut all = vec![];
    for calendar in calendars {
        let count = sqlx::query("select count(*) from event where calendar_id = $1 and locked = 'copy'").bind(Uuid::parse_str(calendar).unwrap());
        all.push(count.fetch_one(&mut *tx).await.unwrap().get(0));
    }
    all
}

#[tokio::test]
async fn only_copies_between_two_calendars_stay() {
    let (_turn, api, service, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    user.trial(LATER).await;
    let ids: Vec<_> = (0..2).map(|_| Uuid::new_v4().to_string()).collect();
    for id in &ids {
        let one = json!({ "id": id, "name": "K", "color": "blue", "visible": true, "version": 0 });
        assert_eq!(user.change(json!({ "calendars": { "upsert": [one] } })).await.0, 200);
    }
    let (home, first, second) = (user.calendar.as_str(), ids[0].as_str(), ids[1].as_str());
    // Only what is still to come is copied.
    let event = |title| {
        let mut event = user.event(title);
        let day = common::host::wednesday("09:00").format("%Y-%m-%d");
        event["when"] = json!({ "kind": "timed", "start": format!("{day}T09:00"), "end": format!("{day}T10:00"), "tz": "UTC" });
        event
    };
    assert_eq!(user.change(json!({ "events": { "upsert": [event("Arzt")] } })).await.0, 200);
    for target in [first, second] {
        assert_eq!(user.at("POST", &format!("mirrors/{target}"), Some(json!({ "sources": [home] }))).await.0, 200);
    }
    let all = [home, first, second];
    assert_eq!(copies(&user, &all).await, [0, 1, 1]);
    service.end_due().await.unwrap();

    user.trial(OVER).await;
    service.end_due().await.unwrap();
    assert_eq!(copies(&user, &all).await, [0, 1, 0]);
    let snapshot = user.snapshot().await;
    assert_eq!((snapshot["events"].as_array().unwrap().len(), snapshot["mirrors"].as_array().unwrap().len()), (1, 2), "the event and the settings stay");
    let (status, plan) = user.at("POST", "plan", Some(json!({ "action": "keepCopy", "source": home, "target": second }))).await;
    assert_eq!((status, &plan["paused"]["copies"]), (200, &json!([{ "source": home, "target": first }])));
    assert_eq!(copies(&user, &all).await, [0, 0, 1], "at once");
    assert_eq!(user.at("POST", "plan", Some(json!({ "action": "keepCopy", "source": first, "target": second }))).await.0, 422);
    // A new event only goes where copies go on.
    assert_eq!(user.change(json!({ "events": { "upsert": [event("Noch einer")] } })).await.0, 200);
    assert_eq!(copies(&user, &all).await[1], 0);

    user.trial(LATER).await;
    service.end_due().await.unwrap();
    let back = copies(&user, &all).await;
    assert!(back[1] > 0 && back[1] == back[2], "{back:?}");
}

#[tokio::test]
async fn a_team_without_a_plan_keeps_what_is_agreed() {
    let (_turn, api, _, tokens) = open(2).await;
    let ada = User::open(&api, &tokens[0]).await;
    let (_, team) = ada.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let team = team["id"].as_str().unwrap().to_owned();
    let trial = |until: &str| format!("insert into billing (workspace_id, trial_until) values (app_workspace(), {until}) on conflict (workspace_id) do update set trial_until = excluded.trial_until");
    ada.force_in(&team, &trial(LATER)).await;
    let crew = Crew::join(&api, &tokens, team.clone()).await;
    let secret = key();
    assert_eq!(crew.book_as("10:00", &secret, "gast@example.com").await.0, 200);
    assert_eq!(crew.setup(0).await["paused"], false);

    ada.force_in(&team, &trial(OVER)).await;
    assert!(page(&api, &crew.handle).await.is_empty());
    let now = crew.page().await;
    assert_eq!((&now["nobody"], times(&now).len()), (&json!(true), 0));
    assert_eq!(crew.book("12:00").await.0, 409);
    assert_eq!(crew.setup(0).await["paused"], true);
    let secret = json!(secret);
    assert_eq!(crew.wish(&secret, json!({ "action": "show" })).await.1["slug"], Value::Null);
    assert_eq!(crew.to(&secret, "14:00").await.0, 200, "guests can still move it");
    assert_eq!(crew.wish(&secret, json!({ "action": "cancel", "reason": "" })).await.0, 200);

    ada.force_in(&team, &trial(LATER)).await;
    assert_eq!(crew.book("12:00").await.0, 200);
}

#[tokio::test]
async fn each_mail_comes_once_and_only_when_it_is_true() {
    let (_turn, api, service, tokens) = open(1).await;
    let mut host = Host::open(&api, &tokens[0]).await;
    let address = host.user.address().await;
    let outbox = Outbox::default();
    let mails = async || {
        for _ in 0..2 {
            service.end_due().await.unwrap();
            service.note_due(&outbox, "https://app.example.com").await.unwrap();
        }
        outbox.take(&address)
    };
    host.user.trial("now() + interval '2 days'").await;
    assert!(mails().await.is_empty(), "nothing would pause");
    host.user.trial(LATER).await;
    host.save(json!({ "title": "Geheimes Gespräch", "after": 10 })).await;
    assert!(mails().await.is_empty(), "too early");

    host.user.trial("now() + interval '2 days 1 hour'").await;
    let told = mails().await;
    assert_eq!(told.len(), 1);
    assert!(told[0].subject.starts_with("Dein Tarif endet am ") && told[0].text.contains("Pausierte Buchungsarten: 1") && told[0].text.contains("https://app.example.com/settings/plan"), "{}", told[0].text);
    assert!(!told[0].text.contains("Geheim") && !told[0].html.contains("Geheim"));

    // Announced, but paid before it goes out.
    host.user.trial("now() + interval '1 day'").await;
    service.end_due().await.unwrap();
    host.user.force("update billing set paid_until = now() + interval '30 days', subscription = 's' where workspace_id = app_workspace()").await;
    assert!(mails().await.is_empty());
    host.user.force("update billing set paid_until = null, subscription = null, trial_until = now() - interval '1 minute' where workspace_id = app_workspace()").await;
    let over = mails().await;
    assert_eq!(over.iter().map(|letter| letter.subject.as_str()).collect::<Vec<_>>(), ["Dein Tarif ist zu Ende"]);
    assert!(mails().await.is_empty());
}

#[tokio::test]
async fn whoever_was_there_before_the_plans_can_try_them() {
    let (_turn, api, service, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let row = sqlx::query("select id from app_user where subject = $1").bind(&tokens[0]).fetch_one(store.pool()).await.unwrap();
    for _ in 0..2 {
        store.give_trial(row.get(0), 14).await.unwrap();
    }
    let plan = user.plan().await;
    assert_eq!(plan["plan"], "pro");
    assert!(plan["until"].is_string());
    let (status, _) = user.at("POST", "billing", Some(json!({ "action": "try" }))).await;
    assert_eq!(status, 409, "once");
    user.trial(OVER).await;
    store.give_trial(row.get(0), 14).await.unwrap();
    assert_eq!(user.plan().await["plan"], "personal", "a second start changes nothing");
    service.end_due().await.unwrap();
}

#[tokio::test]
async fn one_without_a_calendar_takes_no_room() {
    let (_turn, api, _, tokens) = open(1).await;
    let mut host = Host::open(&api, &tokens[0]).await;
    host.user.trial(LATER).await;
    let id = Uuid::new_v4().to_string();
    let one = json!({ "id": id, "name": "K", "color": "blue", "visible": true, "version": 0 });
    assert_eq!(host.user.change(json!({ "calendars": { "upsert": [one] } })).await.0, 200);
    let short = another(&host, "short", json!({}));
    host.ask(save(&short)).await;
    host.save(json!({ "calendarId": id })).await;
    host.user.force(&format!("update calendar set read_only = true where id = '{id}'")).await;
    host.user.trial(OVER).await;
    assert_eq!(page(&api, &host.handle).await, ["short"]);
    let plan = host.user.plan().await;
    assert_eq!((&plan["fits"], &plan["paused"]["offers"]), (&json!([short["id"]]), &json!([])));
}

#[tokio::test]
async fn nothing_is_left_of_whoever_is_gone() {
    let (_turn, api, service, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    user.trial(OVER).await;
    service.end_due().await.unwrap();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let id: Uuid = sqlx::query("select id from app_user where subject = $1").bind(&tokens[0]).fetch_one(store.pool()).await.unwrap().get(0);
    let seen = async || sqlx::query("select 1 from plan_seen where owner_id = $1 union all select 1 from plan_look where owner_id = $1").bind(id).fetch_all(store.pool()).await.unwrap().len();
    assert_eq!(seen().await, 1);
    let (status, body) = user.at("DELETE", "account", None).await;
    assert_eq!(status, 200, "{body}");
    service.end_due().await.unwrap();
    assert_eq!(seen().await, 0);
}

#[tokio::test]
async fn nobody_chooses_for_someone_else() {
    let (_turn, api, _, tokens) = open(2).await;
    let host = Host::open(&api, &tokens[0]).await;
    let other = User::open(&api, &tokens[1]).await;
    let keep = json!({ "action": "keepOffer", "id": host.offer["id"] });
    assert_eq!(other.at("POST", "plan", Some(keep.clone())).await.0, 422);
    let (status, _) = common::send(&api, Some(&tokens[1]), "POST", &format!("/api/workspaces/{}/plan", host.user.workspace), Some(keep)).await;
    assert!(status == 403 || status == 404, "{status}");
}
