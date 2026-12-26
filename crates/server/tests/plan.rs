mod common;

use axum::http::StatusCode;
use common::host::Host;
use common::{User, api, api_with_plans, database, send};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

async fn buy(user: &User<'_>, plan: &str) {
    let mut db = PgConnection::connect(&database()).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&user.workspace).execute(&mut *tx).await.unwrap();
    let done = sqlx::query("update workspace set plan = $1 where id = $2").bind(plan).bind(Uuid::parse_str(&user.workspace).unwrap()).execute(&mut *tx).await.unwrap();
    assert_eq!(done.rows_affected(), 1);
    tx.commit().await.unwrap();
}
async fn included(user: &User<'_>) -> Value {
    let (status, body) = send(user.api, Some(user.token), "GET", &format!("/api/workspaces/{}/plan", user.workspace), None).await;
    assert_eq!(status, 200);
    body
}
fn needs_plan() -> (StatusCode, Value) {
    (StatusCode::PAYMENT_REQUIRED, json!({ "error": "plan" }))
}
fn with(offer: &Value, change: Value) -> Value {
    let mut offer = offer.clone();
    offer.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    json!({ "action": "saveOffer", "offer": offer })
}
fn another() -> Value {
    json!({ "id": Uuid::new_v4(), "slug": format!("o-{}", &Uuid::new_v4().simple().to_string()[..8]) })
}
async fn calendars(user: &User<'_>, count: usize) -> Vec<String> {
    let ids: Vec<_> = (0..count).map(|_| Uuid::new_v4().to_string()).collect();
    let all: Vec<_> = ids.iter().map(|id| json!({ "id": id, "name": "K", "color": "blue", "visible": true, "version": 0 })).collect();
    let (status, body) = user.change(json!({ "calendars": { "upsert": all } })).await;
    assert_eq!(status, 200, "{body}");
    ids
}
async fn copy(user: &User<'_>, target: &str, sources: &[&str]) -> (StatusCode, Value) {
    send(user.api, Some(user.token), "POST", &format!("/api/workspaces/{}/mirrors/{target}", user.workspace), Some(json!({ "sources": sources }))).await
}

#[tokio::test]
async fn without_plans_everything_is_free() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let body = included(&host.user).await;
    assert_eq!((&body["plan"], &body["set"]["teams"], &body["set"]["offers"]), (&Value::Null, &json!(true), &Value::Null));
    for _ in 0..2 {
        host.ask(with(&host.offer, another())).await;
    }
    host.ask(with(&host.offer, json!({ "before": 10 }))).await;
}

#[tokio::test]
async fn offers_stay_within_the_plan() {
    let (api, a) = api_with_plans().await;
    let host = Host::open(&api, &a).await;
    let body = included(&host.user).await;
    assert_eq!((&body["plan"], &body["set"]["offers"], &body["set"]["syncedCalendars"]), (&json!("personal"), &json!(1), &json!(2)));
    let second = with(&host.offer, another());
    assert_eq!(host.try_ask(second.clone()).await, needs_plan());
    assert_eq!(host.try_ask(with(&host.offer, json!({ "after": 10 }))).await, needs_plan());
    host.ask(with(&host.offer, json!({ "title": "Neu" }))).await;
    let mut hidden = second.clone();
    hidden["offer"]["active"] = json!(false);
    host.ask(hidden).await;
    assert_eq!(host.try_ask(second.clone()).await, needs_plan(), "nor by switching it on");

    buy(&host.user, "pro").await;
    host.ask(second).await;
    host.ask(with(&host.offer, json!({ "after": 10 }))).await;
    assert_eq!(included(&host.user).await["set"]["teams"], false);
}

#[tokio::test]
async fn two_offers_at_once_do_not_slip_through() {
    let (api, a) = api_with_plans().await;
    let host = Host::open(&api, &a).await;
    host.ask(with(&host.offer, json!({ "active": false }))).await;
    let all = futures_util::future::join_all((0..4).map(|_| host.try_ask(with(&host.offer, another())))).await;
    assert_eq!(all.iter().filter(|(status, _)| *status == 200).count(), 1);
}

#[tokio::test]
async fn two_calendars_can_copy_to_each_other() {
    let (api, a) = api_with_plans().await;
    let user = User::open(&api, &a).await;
    let ids = calendars(&user, 3).await;
    let [x, y, z] = [&*ids[0], &*ids[1], &*ids[2]];
    assert_eq!(copy(&user, x, &[y]).await.0, 200);
    assert_eq!(copy(&user, y, &[x]).await.0, 200);
    assert_eq!(copy(&user, x, &[y, z]).await, needs_plan());
    assert_eq!(copy(&user, z, &[x]).await, needs_plan());

    buy(&user, "pro").await;
    assert_eq!(copy(&user, z, &[x, y]).await.0, 200);
    buy(&user, "personal").await;
    assert_eq!(copy(&user, z, &[x]).await.0, 200, "fewer is always fine");
    assert_eq!(copy(&user, z, &[]).await.0, 200);
    assert_eq!(copy(&user, z, &[x]).await, needs_plan());
}

#[tokio::test]
async fn the_app_learns_where_the_privacy_policy_is() {
    let a = uuid::Uuid::new_v4().to_string();
    let service = |identity| async { app::Service::new(identity, store_pg::PgStore::connect(&database(), common::master()).await.unwrap(), common::nowhere()) };
    let identity = || server::DevIdentity::new([(a.clone(), a.clone())]);
    let known = service(identity()).await.with_privacy([("en".to_owned(), "https://example.com/privacy/".to_owned())].into());
    let (_, session) = send(&server::router(std::sync::Arc::new(known)), Some(&a), "GET", "/api/session", None).await;
    assert_eq!(session["privacy"]["en"], "https://example.com/privacy/");
    assert!(session["workspaceId"].is_string());
    let (_, session) = send(&server::router(std::sync::Arc::new(service(identity()).await)), Some(&a), "GET", "/api/session", None).await;
    assert!(session.get("privacy").is_none());
}
