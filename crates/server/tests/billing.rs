//! Trying, buying and ending a plan, with someone else in place of the payment service.
mod common;

use std::collections::HashMap;
use std::sync::Arc;

use app::billing::{Address, Cashier, State, Subscription};
use app::{Error, Service};
use axum::Router;
use axum::body::Body;
use axum::http::Request;
use chrono::{TimeDelta, Utc};
use common::crew::Crew;
use common::{User, database, master, nowhere};
use domain::{Interval, Plan};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use server::{DevIdentity, router};
use sqlx::Row;
use store_pg::PgStore;
use tokio::sync::{Mutex, MutexGuard};
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Default)]
struct There {
    paying: HashMap<String, Subscription>,
    /// Customer, plan and seats of each page someone was sent to.
    pages: Vec<(String, Plan, Interval, i64)>,
    forgotten: Vec<String>,
    down: bool,
    /// Seats cannot be changed.
    stiff: bool,
}
#[derive(Clone, Default)]
struct Fake(Arc<std::sync::Mutex<There>>);

impl Fake {
    fn does<T: Send + 'static>(&self, work: impl FnOnce(&mut There) -> T) -> BoxFuture<'static, Result<T, Error>> {
        let mut there = self.0.lock().unwrap();
        let done = if there.down { Err(Error::Provider) } else { Ok(work(&mut there)) };
        Box::pin(async { done })
    }
    /// Someone pays on the last page.
    fn pay(&self) -> String {
        let mut there = self.0.lock().unwrap();
        let (customer, _, interval, seats) = there.pages.last().unwrap().clone();
        let start = Utc::now();
        let paid = Subscription { id: format!("sub_{customer}"), item: "si".into(), interval, seats, state: State::Paid, start, end: start + TimeDelta::days(30), ending: false };
        there.paying.insert(customer.clone(), paid);
        customer
    }
    fn change(&self, customer: &str, change: impl FnOnce(&mut Subscription)) {
        change(self.0.lock().unwrap().paying.get_mut(customer).unwrap());
    }
    fn down(&self, down: bool) {
        self.0.lock().unwrap().down = down;
    }
    fn seats(&self, customer: &str) -> i64 {
        self.0.lock().unwrap().paying[customer].seats
    }
    fn forgot(&self, customer: &str) -> bool {
        self.0.lock().unwrap().forgotten.iter().any(|one| one == customer)
    }
}

impl Cashier for Fake {
    fn customer<'a>(&'a self, known: Option<&'a str>, _: &'a Address) -> BoxFuture<'a, Result<String, Error>> {
        let id = known.map_or_else(|| format!("cus_{}", Uuid::new_v4().simple()), Into::into);
        self.does(|_| id)
    }
    fn checkout<'a>(&'a self, customer: &'a str, plan: Plan, interval: Interval, seats: i64, back: &'a str) -> BoxFuture<'a, Result<String, Error>> {
        let (customer, back) = (customer.to_owned(), back.to_owned());
        self.does(move |there| {
            there.pages.push((customer, plan, interval, seats));
            back
        })
    }
    fn portal<'a>(&'a self, _: &'a str, back: &'a str) -> BoxFuture<'a, Result<String, Error>> {
        let back = back.to_owned();
        self.does(|_| back)
    }
    fn subscription<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<Option<Subscription>, Error>> {
        let customer = customer.to_owned();
        self.does(move |there| there.paying.get(&customer).cloned())
    }
    fn set_seats<'a>(&'a self, one: &'a Subscription, seats: i64) -> BoxFuture<'a, Result<Subscription, Error>> {
        if self.0.lock().unwrap().stiff {
            return Box::pin(async { Err(Error::Provider) });
        }
        let id = one.id.clone();
        self.does(move |there| {
            let one = there.paying.values_mut().find(|one| one.id == id).unwrap();
            one.seats = seats;
            one.clone()
        })
    }
    fn set_ending<'a>(&'a self, one: &'a Subscription, ending: bool) -> BoxFuture<'a, Result<Subscription, Error>> {
        let id = one.id.clone();
        self.does(move |there| {
            let one = there.paying.values_mut().find(|one| one.id == id).unwrap();
            one.ending = ending;
            one.clone()
        })
    }
    fn forget<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<(), Error>> {
        let customer = customer.to_owned();
        // The database is shared, so others may leave some behind here too.
        self.does(move |there| {
            there.paying.remove(&customer);
            there.forgotten.push(customer);
        })
    }
    fn heard(&self, message: &[u8], signature: &str) -> Result<Option<String>, Error> {
        if signature == "right" { Ok(String::from_utf8(message.to_vec()).ok()) } else { Err(Error::Refused) }
    }
}

type Shop = Arc<Service<DevIdentity, PgStore, caldav::CalDav>>;

/// The server looks at everyone's payments, and all tests share one database. So one after the other.
static TURN: Mutex<()> = Mutex::const_new(());

async fn open(people: usize) -> (MutexGuard<'static, ()>, Router, Shop, Fake, Vec<String>) {
    let turn = TURN.lock().await;
    let tokens: Vec<_> = (0..people).map(|_| Uuid::new_v4().to_string()).collect();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new(tokens.iter().map(|token| (token.clone(), token.clone())));
    let fake = Fake::default();
    let service = Arc::new(Service::new(identity, store, nowhere()).with_teams().with_plans().with_terms([("de".to_owned(), "https://example.com/agb/".to_owned())].into()).with_cashier(Arc::new(fake.clone()), "https://app.example.com/"));
    (turn, router(service.clone()), service, fake, tokens)
}

fn buy(interval: &str) -> Value {
    let address = json!({ "company": "Studio Nord", "street": "Hafenweg 1", "postcode": "20457", "city": "Hamburg", "email": "ada@example.com" });
    json!({ "action": "buy", "interval": interval, "business": true, "address": address })
}
fn act(action: &str) -> Value {
    json!({ "action": action })
}

impl User<'_> {
    async fn bill(&self, command: Value) -> (u16, Value) {
        self.at("POST", "billing", Some(command)).await
    }
    async fn plan(&self) -> Value {
        self.at("GET", "plan", None).await.1["plan"].clone()
    }
}

/// A message comes in and what is due gets done.
async fn hear(api: &Router, service: &Shop, customer: &str) {
    let request = Request::builder().method("POST").uri("/api/stripe").header("stripe-signature", "right").body(Body::from(customer.to_owned())).unwrap();
    assert_eq!(api.clone().oneshot(request).await.unwrap().status(), 200);
    service.settle_due().await.unwrap();
}

#[tokio::test]
async fn everyone_can_try_once() {
    let (_turn, api, _, _, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    let (_, before) = user.at("GET", "billing", None).await;
    assert_eq!((&before["plan"], &before["canTry"], &before["offer"], &before["price"]["month"], &before["sells"]), (&json!("personal"), &json!(true), &json!("pro"), &json!(600), &json!(true)));
    let all = futures_util::future::join_all((0..3).map(|_| user.bill(act("try")))).await;
    assert_eq!(all.iter().filter(|(status, _)| *status == 200).count(), 1);
    assert_eq!(user.plan().await, "pro");

    user.force("update billing set trial_until = now() - interval '1 minute' where workspace_id = app_workspace()").await;
    assert_eq!(user.plan().await, "personal", "it ends by itself");
    let (_, after) = user.at("GET", "billing", None).await;
    assert_eq!((&after["canTry"], &after["trialOver"]), (&json!(false), &json!(true)));
    assert_eq!(user.bill(act("try")).await.0, 409);
    let (_, team) = user.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    assert_eq!(user.at("POST", &format!("teams/{}/billing", team["id"].as_str().unwrap()), Some(act("try"))).await.0, 409, "nor for a team");
}

#[tokio::test]
async fn buying_cancelling_and_going_on() {
    let (_turn, api, service, fake, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    assert_eq!(user.bill(act("cancel")).await.0, 409);
    assert_eq!(user.bill(act("manage")).await.0, 404);
    let (status, view) = user.bill(buy("month")).await;
    assert_eq!((status, &view["url"]), (200, &json!("https://app.example.com/settings/plan?paid")));
    assert_eq!(user.plan().await, "personal", "a page is not a payment");
    assert_eq!(view["invoices"], true);

    let customer = fake.pay();
    assert_eq!(fake.0.lock().unwrap().pages[0], (customer.clone(), Plan::Pro, Interval::Month, 1));
    let (_, view) = user.bill(act("refresh")).await;
    assert_eq!((&view["plan"], &view["bought"]["ending"], &view["bought"]["interval"]), (&json!("pro"), &json!(false), &json!("month")));
    assert_eq!(user.plan().await, "pro");
    assert_eq!(user.bill(buy("year")).await.0, 409, "nobody pays twice");

    assert_eq!(user.bill(act("cancel")).await.1["bought"]["ending"], true);
    assert_eq!(user.plan().await, "pro", "until the end of what is paid");
    assert_eq!(user.bill(act("resume")).await.1["bought"]["ending"], false);

    fake.0.lock().unwrap().paying.clear();
    hear(&api, &service, &customer).await;
    assert_eq!(user.plan().await, "personal");
    assert_eq!(user.bill(buy("year")).await.0, 200, "and again later");
    assert_eq!(fake.0.lock().unwrap().pages[1].0, customer);
}

#[tokio::test]
async fn a_failed_payment_leaves_some_time() {
    let (_turn, api, service, fake, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    user.bill(buy("month")).await;
    let customer = fake.pay();
    fake.change(&customer, |one| one.state = State::Late);
    for _ in 0..2 {
        hear(&api, &service, &customer).await;
        let (_, view) = user.at("GET", "billing", None).await;
        assert_eq!((&view["plan"], &view["bought"]["failed"]), (&json!("pro"), &json!(true)));
    }
    user.force("update billing set late_since = now() - interval '15 days' where workspace_id = app_workspace()").await;
    fake.change(&customer, |one| one.start += TimeDelta::days(30));
    hear(&api, &service, &customer).await;
    assert_eq!(user.plan().await, "personal", "the next unpaid period gives no more time");
    fake.change(&customer, |one| one.state = State::Paid);
    hear(&api, &service, &customer).await;
    assert_eq!((user.plan().await, user.at("GET", "billing", None).await.1["bought"]["failed"].clone()), (json!("pro"), json!(false)));
}

#[tokio::test]
async fn a_payment_is_noticed_without_any_message() {
    let (_turn, api, service, fake, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    user.bill(buy("month")).await;
    // Opening another page does not end the waiting.
    user.bill(act("refresh")).await;
    fake.pay();
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let sooner = sqlx::query("update billing_job set due_at = now() where workspace_id = $1::uuid").bind(&user.workspace).execute(store.pool()).await.unwrap();
    assert_eq!(sooner.rows_affected(), 3);
    service.settle_due().await.unwrap();
    assert_eq!(user.plan().await, "pro");
}

#[tokio::test]
async fn seats_that_cannot_change_lock_nobody_out() {
    let (_turn, api, _, fake, tokens) = open(2).await;
    let ada = User::open(&api, &tokens[0]).await;
    let (_, team) = ada.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let team = team["id"].as_str().unwrap().to_owned();
    let path = format!("teams/{team}/billing");
    ada.at("POST", &path, Some(buy("month"))).await;
    fake.pay();
    ada.at("POST", &path, Some(act("refresh"))).await;
    let crew = Crew::join(&api, &tokens, team.clone()).await;
    fake.0.lock().unwrap().stiff = true;
    let (status, view) = crew.people[0].at("POST", &path, Some(act("cancel"))).await;
    assert_eq!((status, &view["plan"], &view["bought"]["ending"], &view["bought"]["seats"]), (200, &json!("team"), &json!(true), &json!(1)));
    fake.0.lock().unwrap().stiff = false;
    let (_, view) = crew.people[0].at("POST", &path, Some(act("refresh"))).await;
    assert_eq!(view["bought"]["seats"], 2);
}

#[tokio::test]
async fn only_signed_messages_count() {
    let (_turn, api, _, _, _) = open(0).await;
    let tell = async |signature: Option<&str>| {
        let mut request = Request::builder().method("POST").uri("/api/stripe");
        if let Some(signature) = signature {
            request = request.header("stripe-signature", signature);
        }
        api.clone().oneshot(request.body(Body::from("cus_unknown")).unwrap()).await.unwrap().status().as_u16()
    };
    assert_eq!((tell(None).await, tell(Some("wrong")).await), (403, 403));
    assert_eq!(tell(Some("right")).await, 200, "or it would come again for days");
}

#[tokio::test]
async fn invoices_need_an_address_and_a_business() {
    let (_turn, api, _, fake, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    let mut private = buy("month");
    private["business"] = json!(false);
    let mut abroad = buy("month");
    abroad["address"]["postcode"] = json!("1010");
    for wrong in [private, abroad, json!({ "action": "buy", "interval": "week" })] {
        assert_eq!(user.bill(wrong).await.0, 422);
    }
    fake.down(true);
    assert_eq!(user.bill(buy("month")).await.0, 502);
    assert!(fake.0.lock().unwrap().pages.is_empty());
}

#[tokio::test]
async fn a_team_pays_for_everyone_in_it() {
    let (_turn, api, service, fake, tokens) = open(3).await;
    let ada = User::open(&api, &tokens[0]).await;
    let (_, team) = ada.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let team = team["id"].as_str().unwrap().to_owned();
    let path = format!("teams/{team}/billing");
    assert_eq!(ada.at("POST", &path, Some(act("try"))).await.0, 200, "so that it can be set up");
    let crew = Crew::join(&api, &tokens, team.clone()).await;
    let (ada, ben) = (&crew.people[0], &crew.people[1]);
    assert_eq!((ada.plan().await, ben.plan().await), (json!("team"), json!("team")));
    assert_eq!((ben.at("GET", &path, None).await.0, ben.at("POST", &path, Some(act("cancel"))).await.0), (403, 403));

    assert_eq!(ada.at("POST", &path, Some(buy("month"))).await.1["url"], "https://app.example.com/settings/plan?paid");
    let customer = fake.pay();
    assert_eq!(fake.seats(&customer), 3);
    ada.at("POST", &path, Some(act("refresh"))).await;
    ada.force_in(&team, "update billing set trial_until = now() - interval '1 minute' where workspace_id = app_workspace()").await;
    assert_eq!(ben.plan().await, "team");

    // Two leave at the same moment.
    let leave = json!({ "action": "leave" });
    let place = format!("teams/{team}");
    let (one, two) = tokio::join!(crew.people[1].at("POST", &place, Some(leave.clone())), crew.people[2].at("POST", &place, Some(leave)));
    for (status, _) in [one, two] {
        assert!(status == 200 || status == 409, "{status}");
    }
    service.settle_due().await.unwrap();
    let (_, view) = ada.at("GET", &path, None).await;
    assert_eq!(view["people"], json!(fake.seats(&customer)));
    assert!(fake.seats(&customer) < 3);
}

#[tokio::test]
async fn whoever_leaves_keeps_only_their_own_plan() {
    let (_turn, api, _, _, tokens) = open(2).await;
    let ada = User::open(&api, &tokens[0]).await;
    let (_, team) = ada.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let team = team["id"].as_str().unwrap().to_owned();
    ada.at("POST", &format!("teams/{team}/billing"), Some(act("try"))).await;
    let crew = Crew::join(&api, &tokens, team.clone()).await;
    let ben = &crew.people[1];
    assert_eq!(ben.bill(act("try")).await.0, 200);
    assert_eq!(ben.plan().await, "team");
    assert_eq!(ben.at("POST", &format!("teams/{team}"), Some(json!({ "action": "leave" }))).await.0, 200);
    assert_eq!(ben.plan().await, "pro");
}

#[tokio::test]
async fn a_team_without_a_plan_offers_nothing() {
    let (_turn, api, _, _, tokens) = open(1).await;
    let ada = User::open(&api, &tokens[0]).await;
    let (_, team) = ada.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let team = team["id"].as_str().unwrap().to_owned();
    ada.at("POST", &format!("teams/{team}/billing"), Some(act("try"))).await;
    let crew = Crew::join(&api, &tokens, team.clone()).await;
    let save = |active: bool| {
        let mut shared = crew.shared.clone();
        shared["offer"]["active"] = json!(active);
        json!({ "action": "saveOffer", "shared": shared })
    };
    assert_eq!(crew.command(0, save(true)).await.0, 200);
    crew.people[0].force_in(&team, "update billing set trial_until = now() where workspace_id = app_workspace()").await;
    assert_eq!(crew.command(0, save(true)).await.0, 402);
    assert_eq!(crew.command(0, save(false)).await.0, 200, "switching it off always works");
}

#[tokio::test]
async fn nobody_pays_for_what_is_deleted() {
    let (_turn, api, service, fake, tokens) = open(1).await;
    let user = User::open(&api, &tokens[0]).await;
    user.bill(buy("month")).await;
    let own = fake.pay();
    let (_, team) = user.at("POST", "teams", Some(json!({ "name": "Studio Nord", "own": "Ada" }))).await;
    let path = format!("teams/{}/billing", team["id"].as_str().unwrap());
    assert_eq!(user.at("POST", &path, Some(buy("year"))).await.0, 200);
    // The page is still open when the account goes.
    let team = fake.0.lock().unwrap().pages[1].0.clone();

    fake.down(true);
    assert_eq!(user.at("DELETE", "account", None).await.0, 200);
    service.settle_due().await.unwrap();
    assert!(!fake.forgot(&own));
    fake.down(false);
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let left = sqlx::query("update billing_ending set due_at = now() where customer = any($1) returning failures").bind([&own, &team].map(String::clone).to_vec()).fetch_all(store.pool()).await.unwrap();
    assert_eq!(left.len(), 2, "it is not lost while the payment service is away");
    assert!(left.iter().all(|row| row.get::<i32, _>(0) > 0));
    service.settle_due().await.unwrap();
    assert!(fake.forgot(&own) && fake.forgot(&team));
    hear(&api, &service, &own).await;
}

#[tokio::test]
async fn without_plans_there_is_nothing_to_buy() {
    let (api, a, _) = common::api().await;
    let user = User::open(&api, &a).await;
    assert_eq!((user.at("GET", "billing", None).await.0, user.bill(act("try")).await.0), (404, 404));
    let (api, a) = common::api_with_plans().await;
    let user = User::open(&api, &a).await;
    assert_eq!(user.at("GET", "billing", None).await.1["sells"], false);
    assert_eq!((user.bill(buy("month")).await.0, user.bill(act("try")).await.0), (404, 200));
}
