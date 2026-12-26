//! Deleting an account, here and at the sign-in service.
mod common;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app::{Error, Identity, Login, Service, Subject};
use axum::extract::{OriginalUri, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{delete, post};
use axum::{Json, Router, body::Body};
use common::*;
use futures_util::StreamExt;
use serde_json::{Value, json};
use server::{FerrisKey, router};
use store_pg::PgStore;
use tower::ServiceExt;
use uuid::Uuid;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Tokens look like `name@seconds`.
#[derive(Clone, Default)]
struct Provider {
    /// Its own in every test, because `tidy` looks at all rows of the shared database.
    issuer: String,
    down: Arc<Mutex<bool>>,
    gone: Arc<Mutex<HashSet<String>>>,
}
impl Identity for Provider {
    async fn verify(&self, token: &str) -> Result<Login, Error> {
        let (name, at) = token.split_once('@').ok_or(Error::Unauthenticated)?;
        Ok(Login { subject: Subject { issuer: self.issuer.clone(), subject: name.into() }, issued_at: at.parse().unwrap() })
    }
    fn deletes(&self) -> bool {
        true
    }
    async fn delete(&self, subject: &Subject) -> Result<(), Error> {
        if *self.down.lock().unwrap() || subject.issuer != self.issuer {
            return Err(Error::Identity);
        }
        self.gone.lock().unwrap().insert(subject.subject.clone());
        Ok(())
    }
}

async fn setup() -> (Router, Arc<Service<Provider, PgStore, caldav::CalDav>>, Provider, String) {
    let provider = Provider { issuer: Uuid::new_v4().to_string(), ..Provider::default() };
    let service = Arc::new(Service::new(provider.clone(), PgStore::connect(&database(), master()).await.unwrap(), nowhere()));
    (router(service.clone()), service, provider, Uuid::new_v4().to_string())
}
async fn erase(api: &Router, token: &str, workspace: &str) -> (StatusCode, Value) {
    send(api, Some(token), "DELETE", &format!("/api/workspaces/{workspace}/account"), None).await
}
async fn open(api: &Router, token: &str) -> String {
    session(api, token).await.1["workspaceId"].as_str().unwrap().to_owned()
}
async fn session(api: &Router, token: &str) -> (StatusCode, Value) {
    send(api, Some(token), "GET", "/api/session", None).await
}
fn erased() -> (StatusCode, Value) {
    (StatusCode::GONE, json!({ "error": "erased" }))
}

/// How many rows each table holds for one workspace, past the row-level security.
async fn rows(workspace: &str) -> Vec<i64> {
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(workspace).execute(&mut *tx).await.unwrap();
    let mut counts = vec![];
    for table in ["select count(*) from workspace", "select count(*) from calendar", "select count(*) from event", "select count(*) from operation", "select count(*) from booking_brand"] {
        counts.push(sqlx::query_scalar(table).fetch_one(&mut *tx).await.unwrap());
    }
    counts
}

#[tokio::test]
async fn deleting_the_account_leaves_nothing_and_touches_nobody_else() {
    let (api, a, b) = api().await;
    let (gone, stays) = (User::open(&api, &a).await, User::open(&api, &b).await);
    for user in [&gone, &stays] {
        assert_eq!(user.change(json!({ "events": { "upsert": [user.event("Arzt")] } })).await.0, 200);
        assert_eq!(user.at("POST", "booking/brand", Some(json!({ "action": "style", "color": "#1c4480", "plain": false }))).await.0, 200);
    }
    assert_eq!(rows(&gone.workspace).await, [1, 1, 1, 1, 1]);
    let before = stays.snapshot().await;

    // The development identity cannot delete the sign-in, and says so.
    assert_eq!(erase(&api, &a, &gone.workspace).await, (StatusCode::OK, json!({ "signIn": "kept" })));
    assert_eq!(rows(&gone.workspace).await, [0, 0, 0, 0, 0]);
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let users: i64 = sqlx::query_scalar("select count(*) from app_user where subject = $1").bind(&a).fetch_one(store.pool()).await.unwrap();
    assert_eq!(users, 0);
    assert_eq!(stays.snapshot().await, before);

    let fresh = User::open(&api, &a).await;
    assert_ne!(fresh.workspace, gone.workspace);
    assert_eq!(fresh.snapshot().await["events"], json!([]));
}

#[tokio::test]
async fn a_sign_in_from_before_never_brings_the_account_back() {
    let (api, _, provider, name) = setup().await;
    let old = format!("{name}@{}", now() - 100);
    let workspace = open(&api, &old).await;
    assert_eq!(erase(&api, &old, &workspace).await, (StatusCode::OK, json!({ "signIn": "deleted" })));
    assert!(provider.gone.lock().unwrap().contains(&name));
    assert_eq!(session(&api, &old).await, erased());
    assert_eq!(erase(&api, &old, &workspace).await, erased(), "when the first answer was lost");

    // Another device renews its login by itself. It still knows the old workspace, so that is no new sign-up.
    let renewed = format!("{name}@{}", now() + 5);
    let known = format!("/api/session?workspace={workspace}");
    assert_eq!(send(&api, Some(&renewed), "GET", &known, None).await, erased());
    assert_eq!(erase(&api, &renewed, &workspace).await, erased());

    // Whoever signs up again starts anew, and nothing from before reaches the new account.
    let new = open(&api, &renewed).await;
    assert_ne!(new, workspace);
    assert_eq!(send(&api, Some(&renewed), "GET", &known, None).await.1["workspaceId"], json!(new));
    assert_eq!(erase(&api, &old, &new).await, erased());
    assert_eq!(erase(&api, &renewed, &workspace).await.0, 404, "the old window shows another account");
    assert_eq!(open(&api, &renewed).await, new);
}

#[tokio::test]
async fn without_the_provider_the_data_goes_at_once_and_the_sign_in_later() {
    let (api, service, provider, name) = setup().await;
    let token = format!("{name}@{}", now() - 100);
    let workspace = open(&api, &token).await;
    *provider.down.lock().unwrap() = true;
    assert_eq!(erase(&api, &token, &workspace).await, (StatusCode::OK, json!({ "signIn": "pending" })));
    assert_eq!(rows(&workspace).await, [0, 0, 0, 0, 0]);
    // A new account now would lose its sign-in when the old one finally goes.
    let later = format!("{name}@{}", now() + 5);
    assert_eq!(session(&api, &later).await, erased());

    assert!(service.tidy().await.unwrap() >= 1);
    assert_eq!(session(&api, &later).await, erased());
    *provider.down.lock().unwrap() = false;
    service.tidy().await.unwrap();
    assert!(provider.gone.lock().unwrap().contains(&name));
    assert_eq!(session(&api, &later).await.0, 200);
}

#[tokio::test]
async fn finished_deletions_are_forgotten_after_the_backups() {
    let (api, service, _, name) = setup().await;
    let token = format!("{name}@{}", now() - 100);
    let workspace = open(&api, &token).await;
    erase(&api, &token, &workspace).await;
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let left = async || -> i64 { sqlx::query_scalar("select count(*) from erasure where subject = $1").bind(&name).fetch_one(store.pool()).await.unwrap() };
    service.tidy().await.unwrap();
    assert_eq!(left().await, 1);
    sqlx::query("update erasure set erased_at = now() - interval '31 days' where subject = $1").bind(&name).execute(store.pool()).await.unwrap();
    service.tidy().await.unwrap();
    assert_eq!(left().await, 0);
}

#[tokio::test]
async fn other_windows_hear_of_it() {
    let (api, _, _, name) = setup().await;
    let token = format!("{name}@{}", now() - 100);
    let workspace = open(&api, &token).await;
    let request = Request::get(format!("/api/workspaces/{workspace}/live")).header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap();
    let mut body = api.clone().oneshot(request).await.unwrap().into_body().into_data_stream();
    erase(&api, &token, &workspace).await;
    let heard = tokio::time::timeout(Duration::from_secs(5), body.next()).await.unwrap().unwrap().unwrap();
    assert!(String::from_utf8_lossy(&heard).contains(&Uuid::nil().to_string()));
}

type Seen = Arc<Mutex<Vec<String>>>;

/// Behaves like FerrisKey and writes down what it is asked.
async fn ferriskey(status: StatusCode) -> (FerrisKey, Seen) {
    let seen = Seen::default();
    let token = async |State(seen): State<Seen>, body: String| {
        let right = body.contains("client_secret=right");
        seen.lock().unwrap().push(body);
        if right { Ok(Json(json!({ "access_token": "management" }))) } else { Err(StatusCode::UNAUTHORIZED) }
    };
    let remove = async move |State(seen): State<Seen>, OriginalUri(uri): OriginalUri, headers: HeaderMap| {
        seen.lock().unwrap().push(format!("{} {}", uri.path(), headers["authorization"].to_str().unwrap()));
        status
    };
    let app = Router::new().route("/realms/trinday/protocol/openid-connect/token", post(token)).route("/realms/trinday/users/{id}", delete(remove)).with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}/realms/trinday", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (FerrisKey::new(&issuer, "client".into(), "right".into()).unwrap(), seen)
}

#[tokio::test]
async fn ferriskey_deletes_exactly_this_user() {
    let (accounts, seen) = ferriskey(StatusCode::NO_CONTENT).await;
    accounts.delete("google-oauth2|1/../2?x").await.unwrap();
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    assert_eq!(seen[0], "grant_type=client_credentials&client_id=client&client_secret=right");
    assert_eq!(seen[1], "/realms/trinday/users/google-oauth2%7C1%2F..%2F2%3Fx Bearer management");
    for nobody in ["", ".", ".."] {
        assert!(accounts.delete(nobody).await.is_err());
    }
}

#[tokio::test]
async fn a_user_already_gone_is_fine_and_a_refusal_is_not() {
    assert!(ferriskey(StatusCode::NOT_FOUND).await.0.delete("auth0|1").await.is_ok());
    for status in [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS, StatusCode::BAD_GATEWAY] {
        assert_eq!(ferriskey(status).await.0.delete("auth0|1").await, Err(Error::Identity));
    }
    assert!(FerrisKey::new("http://example.com/", String::new(), String::new()).is_err());
}

#[tokio::test]
async fn teams_go_on_without_whoever_left_and_end_with_the_last() {
    let (api, a, b) = api().await;
    let (ada, ben) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let teams = |user: &User<'_>| format!("/api/workspaces/{}/teams", user.workspace);
    let mut founded = vec![];
    for _ in 0..2 {
        founded.push(send(&api, Some(&a), "POST", &teams(&ada), Some(json!({ "name": "T", "own": "Ada" }))).await.1["id"].as_str().unwrap().to_owned());
    }
    let [shared, alone] = &founded[..] else { unreachable!() };
    let invite = |email: &'static str| json!({ "action": "invite", "email": email, "role": "member", "lang": "de" });
    let key = send(&api, Some(&a), "POST", &format!("{}/{shared}", teams(&ada)), Some(invite("a@example.com"))).await.1["key"].clone();
    let join = format!("/api/workspaces/{}/invitation", ben.workspace);
    assert_eq!(send(&api, Some(&b), "POST", &join, Some(json!({ "key": key, "name": "Ben" }))).await.0, 200);
    let open = send(&api, Some(&a), "POST", &format!("{}/{shared}", teams(&ada)), Some(invite("b@example.com"))).await.1["key"].clone();

    assert_eq!(erase(&api, &a, &ada.workspace).await.0, 200);
    let (status, view) = send(&api, Some(&b), "GET", &format!("{}/{shared}", teams(&ben)), None).await;
    assert_eq!((status.as_u16(), &view["role"], view["members"].as_array().unwrap().len()), (200, &json!("admin"), 1));
    assert_eq!(view["invitations"], json!([]));
    assert_eq!(send(&api, Some(&b), "POST", &join, Some(json!({ "key": open }))).await.0, 404);
    assert_eq!(rows(alone).await[0], 0);
    assert_eq!(rows(&ada.workspace).await[0], 0);
    assert_eq!(rows(shared).await[0], 1);

    assert_eq!(erase(&api, &b, &ben.workspace).await.0, 200);
    assert_eq!(rows(shared).await[0], 0);
}
