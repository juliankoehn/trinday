//! Mail about bookings, from the page of the visitor to the answer of their calendar.
mod common;

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex as Shared};

use app::Service;
use app::post::{Incoming, Letter, Post, PostStore, Unsent};
use axum::Router;
use caldav::CalDav;
use common::crew::Crew;
use common::host::{Host, text, wednesday};
use common::{Lane, database, master, nowhere};
use mail::Inbox;
use serde_json::{Value, json};
use server::post::collect;
use server::{DevIdentity, router};
use store_pg::PgStore;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

const GUEST: &str = "gast@example.com";
const US: &str = "termine@trinday.test";

#[derive(Default)]
struct Outbox {
    letters: Shared<Vec<Letter>>,
    /// 1 for later, 2 for refused.
    fault: AtomicU8,
}
impl Post for Outbox {
    fn address(&self) -> &str {
        US
    }
    async fn send(&self, letter: Letter) -> Result<(), Unsent> {
        match self.fault.load(Ordering::Relaxed) {
            1 => return Err(Unsent::Later),
            2 => return Err(Unsent::Refused),
            _ => {}
        }
        self.letters.lock().unwrap().push(letter);
        Ok(())
    }
}

struct World {
    service: Arc<Service<DevIdentity, PgStore, CalDav>>,
    store: PgStore,
    api: Router,
    token: String,
    host: String,
    out: Outbox,
    _lane: Lane,
}
impl World {
    async fn new() -> Self {
        Self::with(&[]).await
    }
    /// Others can sign in too.
    async fn with(others: &[String]) -> Self {
        let lane = Lane::take().await;
        let store = PgStore::connect(&database(), master()).await.unwrap();
        sqlx::query("delete from booking_job").execute(store.pool()).await.unwrap();
        sqlx::query("delete from invitation_job").execute(store.pool()).await.unwrap();
        let token = Uuid::new_v4().to_string();
        let service = Arc::new(Service::new(DevIdentity::new([&token].into_iter().chain(others).map(|token| (token.clone(), token.clone()))), PgStore::connect(&database(), master()).await.unwrap(), nowhere()).with_mail().with_teams());
        Self { api: router(service.clone()), service, store, host: format!("{token}@example.org"), token, out: Outbox::default(), _lane: lane }
    }
    async fn open(&self) -> Host<'_> {
        let host = Host::open(&self.api, &self.token).await;
        sqlx::query("update app_user set email = $1 where subject = $2").bind(&self.host).bind(&self.token).execute(self.store.pool()).await.unwrap();
        self.page(&host, true, "de").await;
        host
    }
    async fn page(&self, host: &Host<'_>, notify: bool, lang: &str) {
        host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada", "ignored": [], "notify": notify, "lang": lang }, "tz": "Europe/Berlin", "hours": "x" })).await;
    }
    /// What went out since the last time: to the guest, and to the host.
    async fn sent(&self) -> (Vec<Letter>, Vec<Letter>) {
        self.service.post_due(&self.out, "https://app.test").await.unwrap();
        std::mem::take(&mut *self.out.letters.lock().unwrap()).into_iter().partition(|letter| letter.to != self.host)
    }
    async fn hurry(&self) {
        sqlx::query("update booking_job set due_at = now()").execute(self.store.pool()).await.unwrap();
    }
    async fn waiting(&self) -> i64 {
        sqlx::query_scalar("select count(*) from booking_job").fetch_one(self.store.pool()).await.unwrap()
    }
    async fn receive(&self, mail: Incoming) -> bool {
        self.service.receive(mail).await.unwrap()
    }
}
fn subjects(letters: &[Letter]) -> Vec<&str> {
    letters.iter().map(|letter| letter.subject.as_str()).collect()
}
fn ics(letter: &Letter) -> (&'static str, String) {
    let (method, text) = letter.invite.as_ref().expect("an invitation");
    (method, text.replace("\r\n ", ""))
}
fn id(booking: &Value) -> Uuid {
    booking["id"].as_str().unwrap().parse().unwrap()
}
fn reply(booking: Uuid, answer: &str, from: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:{booking}@trinday\r\nSEQUENCE:1\r\nATTENDEE;PARTSTAT={answer}:mailto:{from}\r\nCOMMENT:Leider krank\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
}
fn answer(booking: Uuid) -> Incoming {
    Incoming { id: None, from: GUEST.into(), about: vec![booking], companion: None, automatic: false, bounce: false, calendar: None, text: String::new() }
}

#[tokio::test]
async fn everyone_hears_about_every_change() {
    let world = World::new().await;
    let host = world.open().await;
    let (_, booked) = host.book("10:00").await;
    assert_eq!(booked["ticket"]["mail"], true);
    let (guest, own) = world.sent().await;
    assert_eq!((guest.len(), own.len()), (1, 1));
    assert_eq!((guest[0].to.as_str(), guest[0].reply_to.as_deref()), (GUEST, Some(US)));
    let key = booked["key"].as_str().unwrap();
    assert!(guest[0].text.contains(&format!("https://app.test/b#{key}")), "{}", guest[0].text);
    // Without a language of theirs we have, it is English.
    assert_eq!((subjects(&guest), subjects(&own)), (vec!["Confirmed: Gespräch"], vec!["Neue Buchung: Gespräch · Gast"]));
    assert!(!guest[0].text.contains("Gast") && !guest[0].text.contains("Hallo"), "nothing they typed");
    assert!(guest[0].text.contains("Asia/Tokyo") && own[0].text.contains("Hallo"));
    assert_eq!(own[0].reply_to.as_deref(), Some(GUEST));
    let (method, first) = ics(&guest[0]);
    assert_eq!(method, "REQUEST");
    assert!(first.contains("SEQUENCE:1\r\n") && first.contains(&format!("ORGANIZER;CN=\"Ada\":mailto:{US}")), "{first}");
    assert_eq!(world.sent().await.0.len() + world.waiting().await as usize, 0, "only once");

    host.wish(&booked["key"], json!({ "action": "move", "start": text(wednesday("14:00")) })).await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), subjects(&own)), (vec!["Moved: Gespräch"], vec!["Verschoben: Gespräch · Gast"]));
    let (method, second) = ics(&guest[0]);
    let uid = |text: &str| text.lines().find(|line| line.starts_with("UID")).unwrap().to_owned();
    assert_eq!((method, uid(&second)), ("REQUEST", uid(&first)));
    assert!(second.contains("SEQUENCE:2\r\n") && second.contains("T140000Z"));

    host.wish(&booked["key"], json!({ "action": "cancel", "reason": "Krank" })).await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), subjects(&own)), (vec!["Cancelled: Gespräch"], vec!["Abgesagt: Gespräch · Gast"]));
    assert_eq!(ics(&guest[0]).0, "CANCEL");
    assert!(own[0].text.contains("Krank") && !guest[0].text.contains("Krank"));
}

#[tokio::test]
async fn both_hosts_hear_when_a_booking_of_a_team_changes_hands() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    for token in &tokens {
        sqlx::query("update app_user set email = $1 where subject = $2").bind(format!("{token}@example.org")).bind(token).execute(world.store.pool()).await.unwrap();
    }
    world.sent().await;
    let ben = format!("{other}@example.org");
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    let (rest, own) = world.sent().await;
    let [guest] = &rest[..] else { panic!("{:?}", subjects(&rest)) };
    assert_eq!((guest.to.as_str(), subjects(&own)), (GUEST, vec!["Neue Buchung: Beratung · Gast"]));
    let (_, first) = ics(guest);
    assert!(guest.text.contains("Studio Nord") && guest.text.contains("Ada") && first.contains("CN=\"Studio Nord\""), "{}", guest.text);
    assert!(own[0].text.contains("Studio Nord"));

    crew.save(json!({}), json!({ "moving": "anew" })).await;
    crew.people[0].busy("14:00", "15:00").await;
    assert_eq!(crew.to(&booked["key"], "14:00").await.1["with"], "Ben");
    let (rest, own) = world.sent().await;
    let (guest, new): (Vec<_>, Vec<_>) = rest.into_iter().partition(|letter| letter.to != ben);
    // To the guest it is the same appointment at another time.
    let (method, second) = ics(&guest[0]);
    let line = |text: &str, name: &str| text.lines().find(|line| line.starts_with(name)).unwrap().to_owned();
    assert_eq!((guest.len(), method, line(&second, "UID")), (1, "REQUEST", line(&first, "UID")));
    assert!(second.contains("SEQUENCE:2\r\n") && second.contains("T140000Z") && guest[0].text.contains("Ben") && !guest[0].text.contains("Ada"), "{}", guest[0].text);
    assert_eq!(subjects(&new), ["Neue Buchung: Beratung · Gast"]);
    assert_eq!(own.len(), 1);
    assert!(own[0].text.contains("Ben") && own[0].text.contains("Gast") && !own[0].text.contains('{'), "{}", own[0].text);
    assert_eq!(world.waiting().await, 0);

    // Their answer reaches whoever has it now.
    let id = id(&booked["ticket"]);
    let declined = reply(id, "DECLINED", GUEST).replace("SEQUENCE:1", "SEQUENCE:2");
    assert!(world.receive(Incoming { calendar: Some(declined), ..answer(id) }).await);
    assert_eq!(crew.setup(0).await["bookings"][0]["status"], "cancelled");
    assert!(crew.people[1].titles().await.is_empty());
}

#[tokio::test]
async fn everyone_hears_when_the_team_hands_a_booking_over() {
    let (other, third) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    let world = World::with(&[other.clone(), third.clone()]).await;
    let tokens = [world.token.clone(), other.clone(), third.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    for token in &tokens {
        sqlx::query("update app_user set email = $1 where subject = $2").bind(format!("{token}@example.org")).bind(token).execute(world.store.pool()).await.unwrap();
    }
    let (ben, cleo) = (format!("{other}@example.org"), format!("{third}@example.org"));
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    let id = id(&booked["ticket"]);
    let first = world.sent().await;
    let all = async || {
        let (rest, own) = world.sent().await;
        rest.into_iter().chain(own).collect::<Vec<_>>()
    };
    let invited = first.0.iter().chain(&first.1).find(|letter| letter.to == GUEST).unwrap();
    let line = |text: &str, name: &str| text.lines().find(|line| line.starts_with(name)).unwrap().to_owned();

    // As an older version left it.
    crew.people[1].force("update booking set told = told - 'host'").await;
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": id, "to": crew.ids[2] })).await.0, 200);
    let mails = all().await;
    let to = |address: &str| mails.iter().filter(|letter| letter.to == address).collect::<Vec<_>>();
    let ([guest], [old], [new]) = (&to(GUEST)[..], &to(&ben)[..], &to(&cleo)[..]) else { panic!("{:?}", subjects(&mails)) };
    assert_eq!(mails.len(), 3, "whoever did it knows");
    assert!(guest.subject.starts_with("Changed") && guest.text.contains("Someone else") && guest.text.contains("Cleo") && !guest.text.contains("Ben"), "{}", guest.text);
    let ((_, before), (method, after)) = (ics(invited), ics(guest));
    assert_eq!((method, line(&after, "UID"), line(&after, "DTSTART")), ("REQUEST", line(&before, "UID"), line(&before, "DTSTART")));
    assert!(after.contains("SEQUENCE:2\r\n"));
    assert!(old.subject.starts_with("Abgegeben") && old.text.contains("an Cleo übergeben") && !old.text.contains('{'), "{}", old.text);
    assert!(new.subject.starts_with("Für dich eingetragen") && new.text.contains("Gast"), "{}", new.text);

    // Another name for the same person is no news.
    assert_eq!(crew.people[2].at("POST", &format!("teams/{}", crew.team), Some(json!({ "action": "callMe", "name": "Cleopatra" }))).await.0, 200);
    crew.people[2].force(&format!("insert into booking_job (workspace_id, booking_id, user_id) select workspace_id, id, user_id from booking where id = '{id}' on conflict do nothing")).await;
    assert!(all().await.is_empty());

    // The answer in the mail program and the link lead to the new one.
    let declined = reply(id, "DECLINED", GUEST).replace("SEQUENCE:1", "SEQUENCE:2");
    assert!(world.receive(Incoming { calendar: Some(declined), ..answer(id) }).await);
    assert!(crew.people[2].titles().await.is_empty());
}

#[tokio::test]
async fn the_team_calls_off_what_someone_leaves_behind() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    let remove = json!({ "action": "remove", "id": crew.ids[1], "open": [{ "action": "cancel", "id": booked["ticket"]["id"] }] });
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(remove)).await.0, 200);
    let (rest, own) = world.sent().await;
    let guest = rest.iter().chain(&own).find(|letter| letter.to == GUEST).unwrap();
    assert!(guest.from.starts_with("Studio Nord") && !guest.text.contains("Ben"), "{} {}", guest.from, guest.text);
}

#[tokio::test]
async fn a_request_handed_over_stays_undelivered() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    crew.save(json!({ "confirm": true }), json!({ "everyone": false, "hosts": [{ "id": crew.ids[0] }] })).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    crew.people[0].force("update booking set undelivered = true").await;
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": booked["ticket"]["id"], "to": crew.ids[1] })).await.0, 200);
    let (rest, own) = world.sent().await;
    assert!(!rest.iter().chain(&own).any(|letter| letter.to == GUEST));
    let setup = crew.setup(0).await;
    assert_eq!((&setup["bookings"][0]["host"], &setup["bookings"][0]["undelivered"]), (&json!("Ben"), &json!(true)));
}

#[tokio::test]
async fn guests_hear_of_it_when_an_account_goes() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    // Nobody else takes part, so it is called off. The mail must not go with the account.
    assert_eq!(crew.people[1].at("DELETE", "account", None).await.0, 200);
    let (rest, own) = world.sent().await;
    let mails: Vec<_> = rest.into_iter().chain(own).collect();
    let [guest] = &mails[..] else { panic!("{:?}", subjects(&mails)) };
    assert!(guest.to == GUEST && guest.subject.starts_with("Cancelled") && !guest.text.contains("Ada"), "{}", guest.text);
    assert_eq!(ics(guest).0, "CANCEL");
}

#[tokio::test]
async fn everyone_who_is_there_hears_what_concerns_them() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    for token in &tokens {
        sqlx::query("update app_user set email = $1 where subject = $2").bind(format!("{token}@example.org")).bind(token).execute(world.store.pool()).await.unwrap();
    }
    let ben = format!("{other}@example.org");
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[0], "always": true }, { "id": crew.ids[1], "always": true }] })).await;
    world.sent().await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    // To the guest, to Ada who leads, and to Ben.
    let all = async || {
        world.hurry().await;
        let (rest, ada) = world.sent().await;
        let (guest, ben): (Vec<_>, Vec<_>) = rest.into_iter().partition(|letter| letter.to != ben);
        [guest, ada, ben]
    };
    let [guest, ada, own] = all().await;
    assert_eq!((guest.len(), subjects(&ada), subjects(&own)), (1, vec!["Neue Buchung: Beratung · Gast"], vec!["Neue Buchung: Beratung · Gast"]));
    assert!(guest[0].text.contains("Ada, Ben"), "{}", guest[0].text);
    assert!(ada[0].text.contains("Auch dabei: Ben") && own[0].text.contains("Auch dabei: Ada"), "{} {}", ada[0].text, own[0].text);

    // Ada drags the event, and Ben gets it at the new time.
    let snapshot = crew.people[0].snapshot().await;
    let mut event = snapshot["events"][0].clone();
    let local = |time: &str| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("11:00"), "end": local("12:00"), "tz": "UTC" });
    assert_eq!(crew.people[0].change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let [guest, ada, own] = all().await;
    assert_eq!((guest.len(), ada.len(), subjects(&own)), (1, 0, vec!["Verschoben: Beratung · Gast"]));
    assert!(own[0].text.contains("11:00") && !own[0].text.contains('{'), "{}", own[0].text);
    let held = crew.people[1].snapshot().await["events"][0].clone();
    assert_eq!(held["when"]["start"].as_str().unwrap()[..16], local("11:00"));

    // Ben cannot move it for the others.
    let mut event = held.clone();
    event["when"] = json!({ "kind": "timed", "start": local("14:00"), "end": local("15:00"), "tz": "UTC" });
    assert_eq!(crew.people[1].change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    assert_eq!(all().await.map(|letters| letters.len()), [0, 0, 0]);
    let held = crew.people[1].snapshot().await["events"][0].clone();
    assert_eq!(held["when"]["start"].as_str().unwrap()[..16], local("11:00"));

    // But Ben can stay away. Ada hears of it, and the guest only sees it.
    let gone = json!({ "events": { "delete": [{ "id": held["id"], "version": held["version"] }] } });
    assert_eq!(crew.people[1].change(gone).await.0, 200);
    let [guest, ada, own] = all().await;
    assert_eq!((guest.len(), subjects(&ada), own.len()), (0, vec!["Geändert: Beratung · Gast"], 0));
    assert!(ada[0].text.contains("ist Ben nicht mehr dabei"), "{}", ada[0].text);
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "show" })).await.1["with"], "Ada");
    assert_eq!(all().await.map(|letters| letters.len()), [0, 0, 0]);
}

#[tokio::test]
async fn whoever_leads_deletes_the_event_for_all() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[0], "always": true }, { "id": crew.ids[1], "always": true }] })).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    let held = crew.people[0].snapshot().await["events"][0].clone();
    let gone = json!({ "events": { "delete": [{ "id": held["id"], "version": held["version"] }] } });
    assert_eq!(crew.people[0].change(gone).await.0, 200);
    world.hurry().await;
    let (rest, _) = world.sent().await;
    assert!(rest.iter().any(|letter| letter.to == GUEST && letter.subject.starts_with("Cancelled")), "{:?}", subjects(&rest));
    assert!(crew.people[1].titles().await.is_empty());
    assert_eq!(world.waiting().await, 0);
}

/// A team whose people are all there every time. Ada founded it and leads.
async fn all_there<'a>(world: &'a World, tokens: &'a [String], offer: Value) -> Crew<'a> {
    let mut crew = Crew::open(&world.api, tokens).await;
    for token in tokens {
        sqlx::query("update app_user set email = $1 where subject = $2").bind(format!("{token}@example.org")).bind(token).execute(world.store.pool()).await.unwrap();
    }
    let hosts: Vec<Value> = crew.ids[..2].iter().map(|id| json!({ "id": id, "always": true })).collect();
    crew.save(offer, json!({ "everyone": false, "hosts": hosts })).await;
    world.sent().await;
    crew
}
fn moved(event: &Value, start: &str, end: &str) -> Value {
    let mut event = event.clone();
    event["when"] = json!({ "kind": "timed", "start": start, "end": end, "tz": "UTC" });
    json!({ "events": { "upsert": [event] } })
}

#[tokio::test]
async fn the_others_follow_without_a_mailbox() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let crew = all_there(&world, &tokens, json!({})).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.service.align_due().await.unwrap();
    let held = crew.people[0].snapshot().await["events"][0].clone();
    let local = |time: &str| text(wednesday(time))[..16].to_owned();
    assert_eq!(crew.people[0].change(moved(&held, &local("11:00"), &local("12:00"))).await.0, 200);
    world.hurry().await;
    world.service.align_due().await.unwrap();
    assert_eq!(crew.people[1].snapshot().await["events"][0]["when"]["start"].as_str().unwrap()[..16], local("11:00"));
    // The mail still waits for a mailbox.
    assert!(world.waiting().await > 0);
    let held = crew.people[0].snapshot().await["events"][0].clone();
    assert_eq!(crew.people[0].change(json!({ "events": { "delete": [{ "id": held["id"], "version": held["version"] }] } })).await.0, 200);
    world.hurry().await;
    world.service.align_due().await.unwrap();
    assert!(crew.people[1].titles().await.is_empty());
}

#[tokio::test]
async fn the_others_follow_to_a_time_that_is_over() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let crew = all_there(&world, &tokens, json!({})).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    let held = crew.people[0].snapshot().await["events"][0].clone();
    let day = text(chrono::Utc::now() - chrono::TimeDelta::days(2))[..10].to_owned();
    let (start, end) = (format!("{day}T09:00"), format!("{day}T10:00"));
    assert_eq!(crew.people[0].change(moved(&held, &start, &end)).await.0, 200);
    world.hurry().await;
    world.sent().await;
    assert_eq!(crew.people[1].snapshot().await["events"][0]["when"]["start"].as_str().unwrap()[..16], start);
    // Nothing keeps Ben in the team.
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(json!({ "action": "remove", "id": crew.ids[1] }))).await.0, 200);
}

#[tokio::test]
async fn nobody_keeps_what_a_deleted_account_led() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let crew = all_there(&world, &tokens, json!({})).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    let held = crew.people[0].snapshot().await["events"][0].clone();
    assert_eq!(crew.people[0].change(json!({ "events": { "delete": [{ "id": held["id"], "version": held["version"] }] } })).await.0, 200);
    // Before anyone was told.
    assert_eq!(crew.people[0].at("DELETE", "account", None).await.0, 200);
    assert!(crew.people[1].titles().await.is_empty());
    assert_eq!(crew.people[1].at("GET", "booking", None).await.1["bookings"][0]["status"], "cancelled");
}

#[tokio::test]
async fn whoever_leads_hears_nothing_about_what_they_did() {
    let others = [Uuid::new_v4().to_string(), Uuid::new_v4().to_string()];
    let world = World::with(&others).await;
    let tokens = [world.token.clone(), others[0].clone(), others[1].clone()];
    let crew = all_there(&world, &tokens, json!({})).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    let list = crew.setup(0).await["bookings"].clone();
    let beside = list[0]["mates"][0]["id"].clone();
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": beside, "to": crew.ids[2] })).await.0, 200);
    world.hurry().await;
    assert_eq!(subjects(&world.sent().await.1), Vec::<&str>::new());
    world.hurry().await;
    assert_eq!(subjects(&world.sent().await.1), Vec::<&str>::new());
    let beside = crew.setup(0).await["bookings"][0]["mates"][0]["id"].clone();
    let remove = json!({ "action": "remove", "id": crew.ids[2], "open": [{ "action": "goOn", "id": beside }] });
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(remove)).await.0, 200);
    for _ in 0..2 {
        world.hurry().await;
        assert_eq!(subjects(&world.sent().await.1), Vec::<&str>::new());
    }
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "show" })).await.1["with"], "Ada");
}

#[tokio::test]
async fn a_team_that_is_gone_says_nothing_wrong() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let crew = all_there(&world, &tokens, json!({})).await;
    crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(json!({ "action": "delete" }))).await.0, 200);
    let mut held = crew.people[0].snapshot().await["events"][0].clone();
    held["reminders"] = json!([5]);
    assert_eq!(crew.people[0].change(json!({ "events": { "upsert": [held] } })).await.0, 200);
    world.hurry().await;
    assert_eq!(subjects(&world.sent().await.1), Vec::<&str>::new());
    assert_eq!(crew.people[1].titles().await.len(), 1);
}

#[tokio::test]
async fn the_mail_says_when_the_calendar_could_not_be_changed() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let crew = all_there(&world, &tokens, json!({ "confirm": true })).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    crew.people[1].force("update calendar set read_only = true").await;
    assert_eq!(crew.command(0, json!({ "action": "accept", "id": booked["ticket"]["id"] })).await.0, 200);
    let (rest, _) = world.sent().await;
    let ben = rest.iter().find(|letter| letter.to == format!("{other}@example.org")).expect("Ben hears of it");
    assert!(ben.text.contains("Deinen Kalender konnten wir nicht ändern") && !ben.text.contains("steht so in deinem Kalender"), "{}", ben.text);
}

#[tokio::test]
async fn a_host_hears_what_the_team_decided_for_them() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other.clone()];
    let mut crew = Crew::open(&world.api, &tokens).await;
    let ben = format!("{other}@example.org");
    sqlx::query("update app_user set email = $1 where subject = $2").bind(&ben).bind(&other).execute(world.store.pool()).await.unwrap();
    crew.save(json!({ "confirm": true }), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    world.sent().await;
    let to_ben = async || {
        let (rest, own) = world.sent().await;
        rest.into_iter().chain(own).filter(|letter| letter.to == ben).collect::<Vec<_>>()
    };
    let first = crew.book("09:00").await.1["ticket"]["id"].clone();
    let second = crew.book("10:00").await.1["ticket"]["id"].clone();
    assert_eq!(to_ben().await.len(), 2);
    for (action, id, subject) in [("accept", &first, "Für dich zugesagt"), ("cancel", &first, "Für dich abgesagt"), ("decline", &second, "Für dich abgelehnt")] {
        let mut command = json!({ "action": action, "id": id });
        if action != "accept" {
            command["reason"] = json!("Krank");
        }
        assert_eq!(crew.command(0, command).await.0, 200);
        let mails = to_ben().await;
        assert_eq!(mails.len(), 1, "{action}");
        assert!(mails[0].subject.starts_with(subject) && mails[0].text.contains("Gast") && !mails[0].text.contains('{'), "{}", mails[0].text);
        assert_eq!(mails[0].text.contains("Krank"), action != "accept");
    }
    // They know what they did themselves.
    let third = crew.book("11:00").await.1["ticket"]["id"].clone();
    to_ben().await;
    assert_eq!(crew.command(1, json!({ "action": "accept", "id": third })).await.0, 200);
    assert!(to_ben().await.is_empty());
}

#[tokio::test]
async fn pressing_no_in_the_mail_program_cancels() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    let booking = id(&host.bookings().await[0]);
    world.sent().await;
    assert_eq!(host.events().await.len(), 1);

    let mail = format!(
        "From: Gast <Gast@Example.com>\r\nTo: {US}\r\nSubject: Abgelehnt\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nLeider krank\r\n--b\r\nContent-Type: text/calendar; method=REPLY\r\n\r\n{}--b--\r\n",
        reply(booking, "DECLINED", "GAST@example.com")
    );
    let (port, said) = mailbox(vec![mail, "From: spam@example.com\r\nSubject: Hi\r\n\r\nKauf das\r\n".into()]).await;
    collect(&world.service, &Inbox::local(port, "termine".into(), "geheim \"x\"".into())).await.unwrap();
    let said = said.await.unwrap();
    assert!(said.contains("UID STORE 1 +FLAGS.SILENT (\\Seen \\Deleted)") && said.contains("UID STORE 2 +FLAGS.SILENT (\\Seen)") && said.contains("EXPUNGE"), "{said}");

    assert!(host.events().await.is_empty(), "the time is free again");
    assert!(host.free().await.contains(&"10:00".into()));
    let seen = &host.bookings().await[0];
    assert_eq!((&seen["status"], &seen["reason"]), (&json!("cancelled"), &json!("Leider krank")));
    let (guest, own) = world.sent().await;
    assert_eq!((ics(&guest[0]).0, subjects(&own)), ("CANCEL", vec!["Abgesagt: Gespräch · Gast"]));
    assert!(own[0].text.contains("Leider krank"));
    // The same answer again changes nothing.
    assert!(world.receive(Incoming { calendar: Some(reply(booking, "DECLINED", GUEST)), ..answer(booking) }).await);
    assert_eq!(world.sent().await.1.len(), 0);
}

/// A mailbox with these new mails, for one visit.
async fn mailbox(mails: Vec<String>) -> (u16, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let said = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let (mut lines, mut said) = (BufReader::new(read).lines(), String::new());
        write.write_all(b"* OK ready\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            let (tag, command) = line.split_once(' ').unwrap();
            said.push_str(command);
            said.push('\n');
            let data = if command.starts_with("SELECT") {
                format!("* {} EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n", mails.len())
            } else if command.starts_with("UID SEARCH") {
                format!("* SEARCH {}\r\n", (1..=mails.len()).map(|n| n.to_string()).collect::<Vec<_>>().join(" "))
            } else if let Some(rest) = command.strip_prefix("UID FETCH ") {
                let n: usize = rest.split(' ').next().unwrap().parse().unwrap();
                format!("* {n} FETCH (UID {n} BODY[]<0> {{{}}}\r\n{})\r\n", mails[n - 1].len(), mails[n - 1])
            } else {
                String::new()
            };
            write.write_all(format!("{data}{tag} OK done\r\n").as_bytes()).await.unwrap();
            if command == "LOGOUT" {
                break;
            }
        }
        let _ = write.shutdown().await;
        let _ = lines.into_inner().read_to_end(&mut vec![]).await;
        said
    });
    (port, said)
}

#[tokio::test]
async fn words_reach_the_host() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    let booking = id(&host.bookings().await[0]);
    world.sent().await;
    assert!(world.receive(Incoming { text: "Darf mein Kollege mit?\n\nOn Wed Ada wrote:\n> Hello".into(), ..answer(booking) }).await);
    let (_, own) = world.sent().await;
    assert_eq!(subjects(&own), ["Nachricht: Gespräch · Gast"]);
    assert!(own[0].text.contains("Darf mein Kollege mit?") && !own[0].text.contains("> Hello"));
    assert_eq!(host.bookings().await[0]["said"], "Darf mein Kollege mit?");
    assert!(world.receive(Incoming { calendar: Some(reply(booking, "ACCEPTED", GUEST)), ..answer(booking) }).await);
    assert_eq!(host.bookings().await[0]["answer"], "accepted");
    // Notes of absence bother nobody, and a mail that did not arrive is shown.
    assert!(world.receive(Incoming { automatic: true, text: "Urlaub".into(), ..answer(booking) }).await);
    assert_eq!(world.sent().await.1.len(), 0);
    assert_eq!(host.bookings().await[0]["undelivered"], false);
    assert!(world.receive(Incoming { from: "mailer-daemon@example.com".into(), automatic: true, bounce: true, ..answer(booking) }).await);
    assert_eq!(host.bookings().await[0]["undelivered"], true);
}

#[tokio::test]
async fn an_event_only_the_host_can_remove_stays() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    let booking = id(&host.bookings().await[0]);
    world.sent().await;
    let mut event = host.events().await.remove(0);
    event["rule"] = json!("FREQ=WEEKLY");
    host.user.change(json!({ "events": { "upsert": [event] } })).await;
    assert!(world.receive(Incoming { calendar: Some(reply(booking, "DECLINED", GUEST)), ..answer(booking) }).await);
    let (_, own) = world.sent().await;
    assert_eq!(own.len(), 1);
    assert!(own[0].text.contains("Bitte lösch ihn selbst") && own[0].text.contains("Leider krank"));
    assert_eq!(host.events().await.len(), 1);
}

#[tokio::test]
async fn changes_in_the_calendar_reach_the_guest() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    world.sent().await;
    let mut event = host.events().await.remove(0);
    let local = |time| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("15:00"), "end": local("16:00"), "tz": "UTC" });
    let (_, saved) = host.user.change(json!({ "events": { "upsert": [event] } })).await;
    assert_eq!(world.sent().await.0.len(), 0, "they may still be dragging it");
    world.hurry().await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), own.len()), (vec!["Moved: Gespräch"], 0));
    let mut event = saved["events"][0].clone();
    event["location"] = json!("Büro 7");
    let (_, saved) = host.user.change(json!({ "events": { "upsert": [event] } })).await;
    world.hurry().await;
    let (guest, _) = world.sent().await;
    assert_eq!(subjects(&guest), ["Changed: Gespräch"]);
    assert!(ics(&guest[0]).1.contains("LOCATION:Büro 7"));
    let event = &saved["events"][0];
    host.user.change(json!({ "events": { "delete": [{ "id": event["id"], "version": event["version"] }] } })).await;
    world.hurry().await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), ics(&guest[0]).0, own.len()), (vec!["Cancelled: Gespräch"], "CANCEL", 0));
}

#[tokio::test]
async fn a_request_becomes_an_invitation_with_the_yes() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.save(json!({ "confirm": true })).await;
    world.page(&host, true, "en").await;
    host.book("10:00").await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), subjects(&own)), (vec!["Requested: Gespräch"], vec!["New request: Gespräch · Gast"]));
    assert!(guest[0].invite.is_none());
    host.ask(json!({ "action": "accept", "id": host.bookings().await[0]["id"] })).await;
    let (guest, own) = world.sent().await;
    assert_eq!((subjects(&guest), ics(&guest[0]).0, own.len()), (vec!["Confirmed: Gespräch"], "REQUEST", 0));
    host.book("12:00").await;
    world.sent().await;
    let second = host.bookings().await.into_iter().find(|booking| booking["status"] == "pending").unwrap();
    host.ask(json!({ "action": "decline", "id": second["id"], "reason": "Urlaub" })).await;
    let (guest, _) = world.sent().await;
    assert_eq!(subjects(&guest), ["Declined: Gespräch"]);
    assert!(guest[0].text.contains("Urlaub") && guest[0].invite.is_none());
}

/// Says that the calendar of the host is one of this provider.
async fn belongs_to(world: &World, host: &Host<'_>, provider: &str, calls: bool) {
    let mut tx = world.store.pool().begin().await.unwrap();
    let workspace: Uuid = host.user.workspace.parse().unwrap();
    let user: Uuid = sqlx::query_scalar("select id from app_user where subject = $1").bind(&world.token).fetch_one(&mut *tx).await.unwrap();
    sqlx::query("select set_config('app.user_id', $1, true), set_config('app.workspace_id', $2, true)").bind(user.to_string()).bind(workspace.to_string()).execute(&mut *tx).await.unwrap();
    let connection = Uuid::new_v4();
    let connect = "insert into connection (workspace_id, id, user_id, provider, account, tz) values ($1, $2, $3, $4, 'ada@example.org', 'UTC') on conflict do nothing";
    sqlx::query(connect).bind(workspace).bind(connection).bind(user).bind(provider).execute(&mut *tx).await.unwrap();
    let calendar: Uuid = host.user.calendar.parse().unwrap();
    let joined = sqlx::query("update calendar set connection_id = (select id from connection where workspace_id = $1 and provider = $3), path = 'main', calls = $4 where workspace_id = $1 and id = $2").bind(workspace).bind(calendar).bind(provider).bind(calls).execute(&mut *tx).await.unwrap();
    assert_eq!(joined.rows_affected(), 1);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn the_mail_waits_for_the_link_of_the_call() {
    let world = World::new().await;
    let mut host = world.open().await;
    let meet = json!([{ "id": Uuid::new_v4(), "kind": "meet" }]);
    let mut offer = host.offer.clone();
    offer["places"] = meet.clone();
    assert_eq!(host.try_ask(json!({ "action": "saveOffer", "offer": offer })).await.0, 422, "nobody makes calls for this calendar");
    belongs_to(&world, &host, "googleCalendar", false).await;
    assert_eq!(host.try_ask(json!({ "action": "saveOffer", "offer": offer })).await.0, 422, "not every calendar there makes them");
    belongs_to(&world, &host, "googleCalendar", true).await;
    host.save(json!({ "places": meet })).await;

    let (status, booked) = host.book("10:00").await;
    assert_eq!((status.as_u16(), &booked["ticket"]["call"], &booked["ticket"]["location"]), (200, &json!("meet"), &json!("")));
    let mut event = host.events().await.remove(0);
    assert_eq!(event["call"], "meet");
    assert_eq!(world.sent().await.0.len(), 0, "the link is not there yet");
    // As when the provider answers.
    event["call"] = Value::Null;
    event["location"] = json!("https://meet.google.com/abc-defg-hij");
    assert_eq!(host.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let (guest, own) = world.sent().await;
    assert_eq!((guest.len(), own.len()), (1, 1));
    assert!(ics(&guest[0]).1.contains("https://meet.google.com/abc-defg-hij"));
    let shown = host.wish(&booked["key"], json!({ "action": "show" })).await.1;
    assert_eq!((&shown["call"], &shown["location"]), (&Value::Null, &json!("https://meet.google.com/abc-defg-hij")));

    // A link that never comes keeps nobody waiting for long.
    host.book("12:00").await;
    world.hurry().await;
    assert_eq!(world.sent().await.0.len(), 1);

    // Asked first, the call comes with the yes.
    host.save(json!({ "confirm": true })).await;
    let (_, asked) = host.book("14:00").await;
    assert_eq!((&asked["ticket"]["status"], &asked["ticket"]["call"]), (&json!("pending"), &json!("meet")));
    let pending = host.bookings().await.into_iter().find(|booking| booking["status"] == "pending").unwrap();
    host.ask(json!({ "action": "accept", "id": pending["id"] })).await;
    let calls = host.events().await.iter().filter(|event| event["call"] == "meet").count();
    assert_eq!(calls, 2);

    // Nobody books a call that will never come.
    belongs_to(&world, &host, "googleCalendar", false).await;
    let events = host.events().await.len();
    assert_ne!(host.book("16:00").await.0, 200);
    assert_eq!(host.events().await.len(), events);
}

async fn planned(world: &World) -> Vec<Option<chrono::DateTime<chrono::Utc>>> {
    sqlx::query_scalar("select remind_at from booking_job where due_at = remind_at order by 1").fetch_all(world.store.pool()).await.unwrap()
}
async fn due(world: &World) -> Vec<Letter> {
    sqlx::query("update booking_job set due_at = now(), remind_at = now() - interval '1 second'").execute(world.store.pool()).await.unwrap();
    world.sent().await.0
}

#[tokio::test]
async fn a_changed_offer_plans_its_reminders_anew() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.book("10:00").await;
    world.sent().await;
    assert_eq!(world.waiting().await, 0);
    // Those who booked before are reminded too, and hear nothing right now.
    host.save(json!({ "reminders": [1440, 120], "reminderText": "Bis bald" })).await;
    assert!(world.sent().await.0.is_empty());
    let start = wednesday("10:00");
    assert_eq!(planned(&world).await, [Some(start - chrono::Duration::days(1))]);
    host.save(json!({ "reminders": [120] })).await;
    assert!(world.sent().await.0.is_empty());
    assert_eq!(planned(&world).await, [Some(start - chrono::Duration::hours(2))]);
    // What is planned stays when the offer goes.
    host.ask(json!({ "action": "deleteOffer", "id": host.offer["id"] })).await;
    assert_eq!(subjects(&due(&world).await), ["Reminder: Gespräch"]);
    assert_eq!(world.waiting().await, 0);
}

#[tokio::test]
async fn a_reminder_planned_while_mail_goes_out_is_not_lost() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.book("10:00").await;
    world.sent().await;
    let take = async || {
        world.hurry().await;
        world.store.letters_due(std::time::Duration::from_secs(300), 1).await.unwrap().remove(0)
    };
    host.save(json!({ "reminders": [120] })).await;
    let job = take().await;
    host.save(json!({ "reminders": [1440] })).await;
    world.store.letter_done(&job).await.unwrap();
    assert!(planned(&world).await.is_empty(), "it is looked at again");
    world.hurry().await;
    world.sent().await;
    assert_eq!(planned(&world).await, [Some(wednesday("10:00") - chrono::Duration::days(1))]);

    // Its time came before the job was done.
    let job = take().await;
    world.store.remind_guest_at(&job, Some(chrono::Utc::now())).await.unwrap();
    world.store.letter_done(&job).await.unwrap();
    assert_eq!(world.waiting().await, 1);
    // But one that was looked at is over.
    world.sent().await;
    assert!(planned(&world).await.iter().flatten().all(|at| *at > chrono::Utc::now()));
}

#[tokio::test]
async fn a_team_reminds_too_whoever_has_the_booking() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let mut crew = Crew::open(&world.api, &tokens).await;
    let (_, booked) = crew.book_as("09:00", &common::host::key(), GUEST).await;
    world.sent().await;
    crew.save(json!({ "reminders": [120], "reminderText": "Bis bald" }), json!({ "moving": "anew" })).await;
    assert!(world.sent().await.0.is_empty());
    assert_eq!(planned(&world).await, [Some(wednesday("07:00"))]);
    // Whoever takes over gets what was planned, before anything is worked out anew.
    let (status, said) = crew.command(0, json!({ "action": "handOver", "id": id(&booked["ticket"]), "to": crew.ids[1] })).await;
    assert_eq!(status, 200, "{said}");
    let kept: Vec<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar("select remind_at from booking_job where remind_at is not null").fetch_all(world.store.pool()).await.unwrap();
    assert_eq!(kept, [wednesday("07:00")]);
    world.sent().await;
    crew.people[0].busy("14:00", "15:00").await;
    assert_eq!(crew.to(&booked["key"], "14:00").await.1["with"], "Ben");
    world.sent().await;
    assert_eq!(planned(&world).await, [Some(wednesday("12:00"))]);
    // As if it were two hours ahead by now.
    let now = chrono::DateTime::from_timestamp(chrono::Utc::now().timestamp(), 0).unwrap();
    let at = |hours| text(now + chrono::Duration::hours(hours));
    crew.people[1].force(&format!("update booking set starts_at = '{0}', ends_at = '{1}', told = told || '{{\"start\":\"{0}\",\"end\":\"{1}\"}}', host_told = host_told || '{{\"start\":\"{0}\"}}' where status = 'accepted'", at(2), at(3))).await;
    sqlx::query("update booking_job set due_at = $1, remind_at = $1").bind(now).execute(world.store.pool()).await.unwrap();
    let mails = world.sent().await.0;
    assert_eq!(subjects(&mails), ["Reminder: Beratung"]);
    assert!(mails[0].text.contains("Studio Nord") && mails[0].text.contains("Ben") && mails[0].text.contains("Bis bald"), "{}", mails[0].text);
}

#[tokio::test]
async fn nobody_is_reminded_for_an_offer_without_reminders() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.save(json!({ "reminders": [120] })).await;
    host.book("10:00").await;
    world.sent().await;
    assert_eq!(planned(&world).await.len(), 1);
    host.save(json!({ "reminders": [] })).await;
    world.sent().await;
    assert_eq!(world.waiting().await, 0);
    for wrong in [json!([5]), json!([120, 120]), json!([60 * 24 * 31]), json!([15, 30, 45, 60, 75, 90])] {
        let mut offer = host.offer.clone();
        offer["reminders"] = wrong;
        assert_eq!(host.try_ask(json!({ "action": "saveOffer", "offer": offer })).await.0, 422);
    }
}

#[tokio::test]
async fn trouble_with_the_mail_service_loses_nothing() {
    let world = World::new().await;
    let host = world.open().await;
    world.page(&host, false, "de").await;
    host.book("10:00").await;
    world.out.fault.store(1, Ordering::Relaxed);
    assert_eq!(world.sent().await.0.len(), 0);
    assert_eq!(world.waiting().await, 1);
    world.out.fault.store(0, Ordering::Relaxed);
    world.hurry().await;
    let (guest, own) = world.sent().await;
    assert_eq!((guest.len(), own.len()), (1, 0), "the host wants no mail");
    assert_eq!(world.waiting().await, 0);
    world.out.fault.store(2, Ordering::Relaxed);
    let (_, booked) = host.book("12:00").await;
    world.sent().await;
    assert_eq!(world.waiting().await, 0);
    assert_eq!(host.wish(&booked["key"], json!({ "action": "show" })).await.1["mail"], false);
}

#[tokio::test]
async fn a_reminder_does_not_wait_for_the_trouble_with_another_mail() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    world.out.fault.store(1, Ordering::Relaxed);
    sqlx::query("update booking_job set due_at = now(), failures = 8, remind_at = now() + interval '5 minutes'").execute(world.store.pool()).await.unwrap();
    world.sent().await;
    let (tried, in_time): (i32, bool) = sqlx::query_as("select failures, due_at = remind_at from booking_job").fetch_one(world.store.pool()).await.unwrap();
    assert_eq!((tried, in_time), (9, true));
}

#[tokio::test]
async fn words_wait_for_the_mail_service_and_come_once() {
    let world = World::new().await;
    let host = world.open().await;
    host.book("10:00").await;
    let booking = id(&host.bookings().await[0]);
    world.sent().await;
    let mail = |id: &str, text: &str| Incoming { id: Some(id.into()), text: text.into(), ..answer(booking) };
    world.out.fault.store(1, Ordering::Relaxed);
    assert!(world.receive(mail("a@x", "Erstens")).await);
    assert_eq!((world.sent().await.1.len(), world.waiting().await), (0, 1));
    // The mailbox shows the same mail again when its mark got lost.
    assert!(world.receive(mail("a@x", "Erstens")).await);
    assert!(world.receive(mail("b@x", "Zweitens")).await);
    world.out.fault.store(0, Ordering::Relaxed);
    world.hurry().await;
    let (guest, own) = world.sent().await;
    assert_eq!((guest.len(), own.len()), (0, 1));
    assert!(own[0].text.contains("Erstens\n\nZweitens") && own[0].text.matches("Erstens").count() == 1, "{}", own[0].text);
    assert!(world.receive(mail("b@x", "Zweitens")).await);
    assert_eq!(world.sent().await.1.len(), 0);
}

#[tokio::test]
async fn others_the_guest_brings_are_kept_with_the_booking() {
    let world = World::new().await;
    let mut host = world.open().await;
    let kim = json!({ "name": "Kim", "email": "Kim@Example.com" });
    assert_eq!(host.choose("10:00", json!({ "companions": [kim] })).await.0, 422, "nobody offered that");
    host.save(json!({ "companions": 2, "confirm": true })).await;
    assert_eq!(host.choose("10:00", json!({ "companions": [{ "name": "Ich", "email": GUEST }] })).await.0, 422, "the guest is there anyway");
    let (status, booked) = host.choose("10:00", json!({ "companions": [kim, { "name": "Bo", "email": "bo@example.com" }] })).await;
    assert_eq!((status.as_u16(), &booked["ticket"]["visitor"]["companions"][0]["email"]), (200, &json!("kim@example.com")));
    let (guest, own) = world.sent().await;
    assert_eq!(guest.len(), 1);
    assert!(own[0].text.contains("Weitere Teilnehmer: Kim (kim@example.com)"), "{}", own[0].text);
    host.ask(json!({ "action": "accept", "id": booked["ticket"]["id"] })).await;
    assert_eq!(world.sent().await.0.len(), 3);
    assert!(host.events().await[0]["notes"].as_str().unwrap().contains("Kim, kim@example.com"));
    let booking = id(&booked["ticket"]);
    assert!(world.receive(Incoming { calendar: Some(reply(booking, "DECLINED", "kim@example.com")), from: "kim@example.com".into(), ..answer(booking) }).await);
    let kept = host.bookings().await.remove(0);
    assert_eq!((&kept["status"], &kept["companions"][0]), (&json!("accepted"), &json!({ "email": "kim@example.com", "undelivered": false, "answer": "declined" })));
}

#[tokio::test]
async fn the_guest_changes_whom_they_bring() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.save(json!({ "companions": 1 })).await;
    let person = |name: &str| json!({ "name": name, "email": format!("{name}@example.com") });
    let (_, booked) = host.choose("10:00", json!({ "companions": [person("kim")] })).await;
    let bring = async |host: &Host, all: Value| host.wish(&booked["key"], json!({ "action": "bring", "companions": all })).await;
    world.sent().await;
    assert_eq!(bring(&host, json!([person("kim"), person("bo")])).await.0, 422, "one is the limit");
    assert_eq!(bring(&host, json!([{ "name": "Ich", "email": GUEST }])).await.0, 422);
    let (status, ticket) = bring(&host, json!([person("bo")])).await;
    assert_eq!((status.as_u16(), &ticket["visitor"]["companions"], &ticket["companions"]), (200, &json!([person("bo")]), &json!(1)));
    let notes = host.events().await[0]["notes"].as_str().unwrap().to_owned();
    assert!(notes.contains("bo, bo@example.com") && !notes.contains("kim"), "{notes}");
    let mut to: Vec<_> = world.sent().await.0.into_iter().map(|letter| letter.to).collect();
    to.sort();
    assert_eq!(to, ["bo@example.com", "kim@example.com"], "the guest knows");
    let kept = host.bookings().await.remove(0);
    assert_eq!((kept["companions"].as_array().unwrap().len(), &kept["companions"][0]["email"], &kept["start"]), (1, &json!("bo@example.com"), &booked["ticket"]["start"]));
    // Also when nobody may come along any more, someone can stay at home.
    host.save(json!({ "companions": 0 })).await;
    assert_eq!(bring(&host, json!([person("kim")])).await.0, 422);
    assert_eq!(bring(&host, json!([])).await.0, 200);
}

#[tokio::test]
async fn whom_the_guest_brings_does_not_hide_who_changed_the_booking() {
    let world = World::new().await;
    let mut host = world.open().await;
    host.save(json!({ "companions": 1, "confirm": true })).await;
    let (_, booked) = host.choose("10:00", json!({})).await;
    world.sent().await;
    let bring = json!({ "action": "bring", "companions": [{ "name": "Kim", "email": "kim@example.com" }] });
    // Before any mail about the yes went out.
    host.ask(json!({ "action": "accept", "id": booked["ticket"]["id"] })).await;
    assert_eq!(host.wish(&booked["key"], bring).await.0, 200);
    world.hurry().await;
    let (guests, own) = world.sent().await;
    let mut to: Vec<_> = guests.iter().map(|letter| letter.to.as_str()).collect();
    to.sort();
    assert_eq!(to, [GUEST, "kim@example.com"]);
    let subjects: Vec<_> = own.iter().map(|letter| letter.subject.split(':').next().unwrap()).collect();
    assert_eq!(subjects, ["Teilnehmer geändert"], "the user said yes themself");
}

#[tokio::test]
async fn others_the_guest_brings_stay_when_someone_else_takes_over() {
    let other = Uuid::new_v4().to_string();
    let world = World::with(std::slice::from_ref(&other)).await;
    let tokens = [world.token.clone(), other];
    let mut crew = Crew::open(&world.api, &tokens).await;
    crew.save(json!({ "companions": 1 }), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    let visitor = json!({ "name": "Gast", "email": GUEST, "notes": "", "tz": "UTC" });
    let body = json!({ "key": common::host::key(), "start": text(wednesday("09:00")), "visitor": visitor, "choices": { "companions": [{ "name": "Kim", "email": "kim@example.com" }] } });
    let (status, booked) = common::send(crew.api, None, "POST", &format!("/api/pages/{}/talk", crew.handle), Some(body)).await;
    assert_eq!(status, 200, "{booked}");
    let kims = async || {
        let (rest, own) = world.sent().await;
        rest.into_iter().chain(own).filter(|letter| letter.to == "kim@example.com").collect::<Vec<_>>()
    };
    assert_eq!(kims().await.len(), 1);
    crew.save(json!({}), json!({ "hosts": [{ "id": crew.ids[0] }, { "id": crew.ids[1] }] })).await;
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": booked["ticket"]["id"], "to": crew.ids[0] })).await.0, 200);
    let mails = kims().await;
    let [mail] = &mails[..] else { panic!("{:?}", subjects(&mails)) };
    let (method, invite) = ics(mail);
    assert!(method == "REQUEST" && invite.contains("SEQUENCE:2\r\n") && mail.text.contains("Ada"), "{}", mail.text);
}

#[tokio::test]
async fn mail_never_holds_what_a_stranger_wrote() {
    let world = World::new().await;
    let mut host = world.open().await;
    let question = Uuid::new_v4();
    host.save(json!({ "places": [{ "id": Uuid::new_v4(), "kind": "guest" }], "questions": [{ "id": question, "label": "Beschwerden", "kind": "short", "required": true }] })).await;
    let (status, _) = host.choose("10:00", json!({ "detail": "Werbeplatz 1", "answers": { question.to_string(): ["Rücken"] } })).await;
    assert_eq!(status, 200);
    let (guest, own) = world.sent().await;
    let all = format!("{}{}{}{}{}", guest[0].text, guest[0].html, ics(&guest[0]).1, own[0].text, own[0].html);
    assert!(!all.contains("Werbeplatz") && !all.contains("Rücken"), "{all}");
    let mut event = host.events().await.remove(0);
    assert_eq!(event["location"], "Werbeplatz 1");
    event["location"] = json!("Büro 7");
    host.user.change(json!({ "events": { "upsert": [event] } })).await;
    world.hurry().await;
    assert!(world.sent().await.0[0].text.contains("Büro 7"));
}

#[tokio::test]
async fn invites_by_mail() {
    let world = World::new().await;
    let user = common::User::open(&world.api, &world.token).await;
    let teams = format!("/api/workspaces/{}/teams", user.workspace);
    let team = common::send(&world.api, Some(&world.token), "POST", &teams, Some(json!({ "name": "Praxis <Nord>", "own": "Ada" }))).await.1["id"].as_str().unwrap().to_owned();
    let path = format!("{teams}/{team}");
    let invite = async |email: &str| common::send(&world.api, Some(&world.token), "POST", &path, Some(json!({ "action": "invite", "email": email, "role": "member", "lang": "de" }))).await.1["key"].as_str().unwrap().to_owned();
    let sent = async || {
        world.service.invite_due(&world.out, "https://app.test").await.unwrap();
        std::mem::take(&mut *world.out.letters.lock().unwrap())
    };
    let secrets = async || -> (i64, bool) {
        let mut tx = world.store.pool().begin().await.unwrap();
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&team).execute(&mut *tx).await.unwrap();
        sqlx::query_as("select count(secret), coalesce(bool_or(undelivered), false) from invitation").fetch_one(&mut *tx).await.unwrap()
    };

    let key = invite(GUEST).await;
    world.out.fault.store(1, Ordering::Relaxed);
    assert!(sent().await.is_empty());
    assert_eq!(secrets().await, (1, false), "it still has to go out");
    world.out.fault.store(0, Ordering::Relaxed);
    sqlx::query("update invitation_job set due_at = now()").execute(world.store.pool()).await.unwrap();
    let [letter] = &sent().await[..] else { panic!("one mail") };
    assert_eq!((letter.to.as_str(), letter.from.as_str(), letter.subject.as_str()), (GUEST, "Trinday", "Einladung ins Team Praxis <Nord>"));
    assert!(letter.text.contains(&format!("https://app.test/join#{key}")) && letter.html.contains(&format!("https://app.test/join#{key}")));
    assert!(letter.html.contains("Praxis &lt;Nord&gt;") && !letter.html.contains("<Nord>"));
    assert_eq!(secrets().await, (0, false));
    assert!(sent().await.is_empty());

    // When it comes back, whoever invited them sees that.
    let id: Uuid = letter.id[..36].parse().unwrap();
    let back = |about: Uuid| Incoming { id: None, from: "mailer-daemon@example.com".into(), about: vec![about], companion: None, automatic: true, bounce: true, calendar: None, text: String::new() };
    assert_eq!(world.service.receive(back(Uuid::new_v4())).await, Ok(false));
    assert_eq!(world.service.receive(back(id)).await, Ok(true));
    assert_eq!(secrets().await, (0, true));

    // One that was replaced or withdrawn is not sent, and a refused one is marked.
    invite("b@example.com").await;
    let newer = invite("b@example.com").await;
    let letters = sent().await;
    assert!(letters.len() == 1 && letters[0].text.contains(&newer));
    world.out.fault.store(2, Ordering::Relaxed);
    invite("c@example.com").await;
    assert!(sent().await.is_empty());
    assert_eq!(secrets().await, (0, true));

    // One address does not get any number of them.
    for _ in 0..4 {
        invite("c@example.com").await;
    }
    let (status, _) = common::send(&world.api, Some(&world.token), "POST", &path, Some(json!({ "action": "invite", "email": "c@example.com", "role": "member", "lang": "de" }))).await;
    assert_eq!(status, 429);
}
