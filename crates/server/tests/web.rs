//! Sign-in with a browser.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use app::Service;
use axum::{Json, Router};
use axum::body::{Body, Bytes, to_bytes};
use axum::http::Uri;
use axum::http::{HeaderMap, Request, StatusCode};
use common::provider::{AUDIENCE, Provider};
use common::{database, master, nowhere, send};
use google::{Google, Keys, SCOPES};
use microsoft::Microsoft;
use serde_json::{Value, json};
use server::{Providers, Web, router_with};
use store_pg::PgStore;
use tower::ServiceExt;
use uuid::Uuid;

const SITE: &str = "https://app.example.com";

async fn site(provider: &Provider) -> Router {
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let web = Web::new(SITE, provider.issuer.clone(), "web".into(), AUDIENCE.into()).unwrap();
    router_with(Arc::new(Service::new(provider.identity(), store, nowhere())), Some(web))
}

async fn ask(api: &Router, method: &str, path: &str, cookie: &str, from: Option<&str>) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(path).header("cookie", cookie).header("content-type", "application/json");
    if let Some(from) = from {
        request = request.header("sec-fetch-site", from);
    }
    let response = api.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, serde_json::from_slice(&body).unwrap_or(Value::Null))
}
const OWN: Option<&str> = Some("same-origin");

fn cookies(headers: &HeaderMap) -> Vec<&str> {
    headers.get_all("set-cookie").iter().map(|value| value.to_str().unwrap()).collect()
}
/// The cookie `name` as the browser sends it back.
fn sent(headers: &HeaderMap, name: &str) -> String {
    let set = cookies(headers).into_iter().find(|cookie| cookie.starts_with(name)).unwrap_or_else(|| panic!("no {name}"));
    set.split(';').next().unwrap().into()
}
fn to(headers: &HeaderMap) -> &str {
    headers["location"].to_str().unwrap()
}

/// The way to the sign-in service. Returns the cookie of the attempt and its state.
async fn start(api: &Router, provider: &Provider) -> (String, String) {
    start_at(api, provider, "/auth/sign-in").await
}
async fn start_at(api: &Router, provider: &Provider, path: &str) -> (String, String) {
    let (status, headers, _) = ask(api, "GET", path, "", Some("none")).await;
    assert_eq!(status, 303);
    let url = reqwest::Url::parse(to(&headers)).unwrap();
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!((query["redirect_uri"].as_str(), query["audience"].as_str(), query["code_challenge_method"].as_str()), ("https://app.example.com/auth/callback", AUDIENCE, "S256"));
    *provider.challenge.lock().unwrap() = query["code_challenge"].clone();
    (sent(&headers, "__Host-sign-in"), query["state"].clone())
}

/// Signs `subject` in and returns the cookie of the session.
async fn sign_in(api: &Router, provider: &Provider, subject: &str) -> String {
    let (attempt, state) = start(api, provider).await;
    let id = format!("x.{}.x", common::provider::encode(&json!({ "sub": subject, "name": "Ada", "email": "ada@example.com" })));
    *provider.tokens.lock().unwrap() = json!({ "access_token": provider.token(|c| c["sub"] = json!(subject)), "id_token": id, "expires_in": 3600 });
    let (status, headers, _) = ask(api, "GET", &format!("/auth/callback?code=one&state={state}"), &attempt, Some("cross-site")).await;
    assert_eq!((status.as_u16(), to(&headers)), (303, "/"));
    let session = sent(&headers, "__Host-session");
    let whole = cookies(&headers).into_iter().find(|cookie| cookie.starts_with("__Host-session")).unwrap();
    for part in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(whole.contains(part), "{part}");
    }
    session
}

fn someone() -> String {
    format!("auth0|{}", Uuid::new_v4())
}

#[tokio::test]
async fn a_browser_signs_in_uses_the_api_and_signs_out() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let subject = someone();
    let session = sign_in(&api, &provider, &subject).await;
    let (status, _, account) = ask(&api, "GET", "/auth/account", &session, OWN).await;
    assert_eq!((status.as_u16(), account), (200, json!({ "id": subject, "name": "Ada", "email": "ada@example.com" })));
    let (status, _, found) = ask(&api, "GET", "/api/session", &session, OWN).await;
    assert_eq!(status, 200);
    let snapshot = format!("/api/workspaces/{}/snapshot", found["workspaceId"].as_str().unwrap());
    assert_eq!(ask(&api, "GET", &snapshot, &session, OWN).await.0, 200);

    let (status, headers, _) = ask(&api, "POST", "/auth/sign-out", &session, OWN).await;
    assert_eq!(status, 200);
    assert!(cookies(&headers)[0].contains("Max-Age=0"));
    for path in ["/api/session", "/auth/account", snapshot.as_str()] {
        assert_eq!(ask(&api, "GET", path, &session, OWN).await.0, 401, "{path}");
    }
}

#[tokio::test]
async fn whoever_comes_to_sign_up_is_marked_and_gets_in() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    assert!(!start(&api, &provider).await.1.ends_with("-new"));
    let (attempt, state) = start_at(&api, &provider, "/auth/sign-in?new").await;
    assert!(state.ends_with("-new") && state.len() > 40, "{state}");
    let id = format!("x.{}.x", common::provider::encode(&json!({ "sub": "x", "name": "Ada", "email": "ada@example.com" })));
    *provider.tokens.lock().unwrap() = json!({ "access_token": provider.token(|_| ()), "id_token": id, "expires_in": 3600 });
    let (status, headers, _) = ask(&api, "GET", &format!("/auth/callback?code=one&state={state}"), &attempt, Some("cross-site")).await;
    assert_eq!((status.as_u16(), to(&headers)), (303, "/"));
}

#[tokio::test]
async fn browser_and_app_share_one_account_and_strangers_see_nothing() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let (a, b) = (someone(), someone());
    let (ours, theirs) = (sign_in(&api, &provider, &a).await, sign_in(&api, &provider, &b).await);
    let mine = ask(&api, "GET", "/api/session", &ours, OWN).await.2;
    let app = send(&api, Some(&provider.token(|c| c["sub"] = json!(a))), "GET", "/api/session", None).await.1;
    assert_eq!(mine["workspaceId"], app["workspaceId"]);
    let snapshot = format!("/api/workspaces/{}/snapshot", mine["workspaceId"].as_str().unwrap());
    assert_eq!(ask(&api, "GET", &snapshot, &theirs, OWN).await.0, 404);
}

#[tokio::test]
async fn other_sites_cannot_use_the_cookie() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let session = sign_in(&api, &provider, &someone()).await;
    for from in [None, Some("cross-site"), Some("same-site"), Some("none")] {
        assert_eq!(ask(&api, "GET", "/api/session", &session, from).await.0, 401, "{from:?}");
        assert_eq!(ask(&api, "POST", "/auth/sign-out", &session, from).await.0, 401, "{from:?}");
    }
    assert_eq!(ask(&api, "GET", "/api/session", &session, OWN).await.0, 200, "still signed in");
}

#[tokio::test]
async fn an_answer_counts_only_in_the_browser_that_asked() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let (attempt, state) = start(&api, &provider).await;
    *provider.tokens.lock().unwrap() = json!({ "access_token": provider.token(|_| {}) });
    let (other, _) = start(&api, &provider).await;
    let tries = [
        ("", format!("code=one&state={state}"), "failed"),
        (other.as_str(), format!("code=one&state={state}"), "failed"),
        (attempt.as_str(), "code=one&state=made-up".into(), "failed"),
        (attempt.as_str(), "code=one".into(), "failed"),
        ("__Host-sign-in=.x", "code=one&state=".into(), "failed"),
        // The challenge now belongs to the other attempt.
        (attempt.as_str(), format!("code=one&state={state}"), "failed"),
        (attempt.as_str(), format!("error=access_denied&state={state}"), "denied"),
        (attempt.as_str(), format!("error=invalid_request&state={state}"), "failed"),
    ];
    for (cookie, query, why) in tries {
        let (status, headers, _) = ask(&api, "GET", &format!("/auth/callback?{query}"), cookie, Some("cross-site")).await;
        assert_eq!((status.as_u16(), to(&headers)), (303, format!("/?signIn={why}").as_str()), "{query}");
        assert!(!cookies(&headers).iter().any(|cookie| cookie.starts_with("__Host-session")), "{query}");
    }
}

#[tokio::test]
async fn a_token_for_someone_else_signs_nobody_in() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let (attempt, state) = start(&api, &provider).await;
    *provider.tokens.lock().unwrap() = json!({ "access_token": provider.token(|c| c["aud"] = json!("other")) });
    let (_, headers, _) = ask(&api, "GET", &format!("/auth/callback?code=one&state={state}"), &attempt, None).await;
    assert_eq!(to(&headers), "/?signIn=failed");
}

#[tokio::test]
async fn after_a_deletion_every_browser_hears_that_the_account_is_gone() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let subject = someone();
    let (one, two) = (sign_in(&api, &provider, &subject).await, sign_in(&api, &provider, &subject).await);
    let session = ask(&api, "GET", "/api/session", &one, OWN).await.2;
    let account = format!("/api/workspaces/{}/account", session["workspaceId"].as_str().unwrap());
    assert_eq!(ask(&api, "DELETE", &account, &one, OWN).await.0, 200);
    for cookie in [&one, &two] {
        for path in ["/auth/account", "/api/session"] {
            assert_eq!(ask(&api, "GET", path, cookie, OWN).await.0, 410, "{path}");
        }
    }
    // The answer can get lost, so asking again says the same.
    assert_eq!(ask(&api, "DELETE", &account, &one, OWN).await.0, 410);
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let named: i64 = sqlx::query_scalar("select count(*) from web_session where subject = $1 and (name is not null or email is not null)").bind(&subject).fetch_one(store.pool()).await.unwrap();
    assert_eq!(named, 0);
    assert_eq!(ask(&api, "POST", "/auth/sign-out", &one, OWN).await.0, 200);
}

#[tokio::test]
async fn the_key_of_a_cookie_is_no_token_and_is_not_stored() {
    let provider = Provider::start().await;
    let api = site(&provider).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let key = session.split_once('=').unwrap().1;
    for token in [key.to_owned(), format!("web:{key}")] {
        assert_eq!(send(&api, Some(&token), "GET", "/api/session", None).await.0, 401);
    }
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let found: bool = sqlx::query_scalar("select exists (select 1 from web_session s where position($1 in s::text) > 0)").bind(key).fetch_one(store.pool()).await.unwrap();
    assert!(!found);
}

/// Stands in for Google: gives out tokens for the code `one` and has one calendar.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<String>>>);

async fn google_site(provider: &Provider, asked: &Asked) -> Router {
    let (service, web) = google_service(provider, asked).await;
    router_with(service, Some(web))
}

async fn google_service(provider: &Provider, asked: &Asked) -> (Arc<Service<impl app::Identity, PgStore, Providers>>, Web) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let notes = asked.clone();
    let answer = move |uri: Uri, body: Bytes| async move {
        let body = String::from_utf8_lossy(&body).into_owned();
        notes.0.lock().unwrap().push(format!("{} {body}", uri.path()));
        match uri.path() {
            "/token" if body.contains("code=other") => (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))),
            "/token" if body.contains("client_id=office") => {
                // Microsoft gives a new refresh token each time and does not list the scope for it.
                let next = if body.contains("refresh_token=first") { "second" } else { "first" };
                let scope = if body.contains("code=half") { "User.Read" } else { "Calendars.ReadWrite User.Read" };
                (StatusCode::OK, Json(json!({ "access_token": "short", "refresh_token": next, "expires_in": 3600, "scope": scope })))
            }
            "/token" => {
                let scope = if body.contains("code=half") { SCOPES[1].to_owned() } else { SCOPES.join(" ") };
                (StatusCode::OK, Json(json!({ "access_token": "short", "refresh_token": "1//lasting", "expires_in": 3600, "scope": scope })))
            }
            "/v3/users/me/calendarList" => (StatusCode::OK, Json(json!({ "items": [{ "id": "ada@example.com", "summary": "Ada", "primary": true, "accessRole": "owner" }] }))),
            "/v1.0/me/calendars" => (StatusCode::OK, Json(json!({ "value": [{ "id": "main", "name": "Büro", "isDefaultCalendar": true, "canEdit": true, "owner": { "address": "ada@example.com" } }, { "id": "plain", "name": "Ohne Teams", "canEdit": true, "allowedOnlineMeetingProviders": ["skypeForConsumer"], "owner": { "address": "ada@example.com" } }] }))),
            "/v1.0/me/calendars/main/events" | "/v1.0/me/calendars/plain/events" => (StatusCode::OK, Json(json!({ "value": [] }))),
            _ => (StatusCode::OK, Json(json!({}))),
        }
    };
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let keys = Keys { token_url: format!("{address}/token"), revoke_url: format!("{address}/revoke"), api: format!("{address}/v3"), ..Keys::new("calendar".into(), "hidden".into()) };
    let office = microsoft::Keys { token_url: format!("{address}/token"), api: format!("{address}/v1.0"), ..microsoft::Keys::new("office".into(), "hidden".into(), "common") };
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let web = Web::new(SITE, provider.issuer.clone(), "web".into(), AUDIENCE.into()).unwrap().with_google(&keys).with_microsoft(&office);
    let providers = Providers { caldav: nowhere(), google: Some(Google::new(keys).unwrap()), microsoft: Some(Microsoft::new(office).unwrap()) };
    (Arc::new(Service::new(provider.identity(), store, providers)), web)
}

async fn tell(api: &Router, path: &str, cookie: &str, from: Option<&str>, body: Value) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method("POST").uri(path).header("cookie", cookie).header("content-type", "application/json");
    if let Some(from) = from {
        request = request.header("sec-fetch-site", from);
    }
    let response = api.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn workspace(api: &Router, session: &str) -> String {
    ask(api, "GET", "/api/session", session, OWN).await.2["workspaceId"].as_str().unwrap().into()
}

/// The way to Google. Returns the cookie of the attempt and its state.
async fn to_google(api: &Router, session: &str, workspace: &str) -> (String, String) {
    let (status, headers, body) = tell(api, "/auth/calendar/google", session, OWN, json!({ "workspace": workspace })).await;
    assert_eq!(status, 200);
    let url = reqwest::Url::parse(body["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("accounts.google.com"));
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!((query["redirect_uri"].as_str(), query["access_type"].as_str(), query["code_challenge_method"].as_str()), ("https://app.example.com/auth/calendar/google/callback", "offline", "S256"));
    assert_eq!(query["scope"], "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly");
    (sent(&headers, "__Host-grant"), query["state"].clone())
}

#[tokio::test]
async fn google_calendars_are_connected_and_given_back() {
    let provider = Provider::start().await;
    let asked = Asked::default();
    let api = google_site(&provider, &asked).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    let (begun, state) = to_google(&api, &session, &ws).await;
    // Google sends the browser back from another site, so without who is signed in.
    let (status, headers, _) = ask(&api, "GET", &format!("/auth/calendar/google/callback?code=4%2F0one&state={state}"), &begun, Some("cross-site")).await;
    assert_eq!((status.as_u16(), to(&headers)), (303, "/settings/integrations/googleCalendar?connect=finish"));
    let whole = cookies(&headers)[0].to_owned();
    assert!(whole.contains("HttpOnly") && whole.contains("Secure"));
    let both = format!("{session}; {}", sent(&headers, "__Host-grant"));
    let finish = json!({ "workspace": ws, "tz": "Europe/Berlin" });
    let (status, headers, body) = tell(&api, "/auth/calendar/google/finish", &both, OWN, finish.clone()).await;
    assert_eq!(status, 200, "{body}");
    assert!(cookies(&headers)[0].contains("Max-Age=0"));

    let snapshot = ask(&api, "GET", &format!("/api/workspaces/{ws}/snapshot"), &session, OWN).await.2;
    assert_eq!((&snapshot["connections"][0]["provider"], &snapshot["connections"][0]["account"]), (&json!("googleCalendar"), &json!("ada@example.com")));
    assert!(snapshot["calendars"].as_array().unwrap().iter().any(|calendar| calendar["name"] == "Ada"));
    assert!(!snapshot.to_string().contains("lasting"));

    let gone = format!("/api/workspaces/{ws}/connections/{}", body["id"].as_str().unwrap());
    assert_eq!(ask(&api, "DELETE", &gone, &session, OWN).await.0, 200);
    assert!(asked.0.lock().unwrap().iter().any(|one| one.starts_with("/revoke token=1%2F%2Flasting")));
}

#[tokio::test]
async fn microsoft_calendars_are_connected() {
    let provider = Provider::start().await;
    let asked = Asked::default();
    let (service, web) = google_service(&provider, &asked).await;
    let api = router_with(service.clone(), Some(web));
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    for (code, expected) in [("half", 403), ("one", 200)] {
        let (status, headers, body) = tell(&api, "/auth/calendar/microsoft", &session, OWN, json!({ "workspace": ws })).await;
        assert_eq!(status, 200);
        let url = reqwest::Url::parse(body["url"].as_str().unwrap()).unwrap();
        assert_eq!((url.host_str(), url.path()), (Some("login.microsoftonline.com"), "/common/oauth2/v2.0/authorize"));
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!((query["redirect_uri"].as_str(), query["scope"].as_str()), ("https://app.example.com/auth/calendar/microsoft/callback", "https://graph.microsoft.com/Calendars.ReadWrite offline_access"));
        let begun = sent(&headers, "__Host-grant");
        let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/microsoft/callback?code={code}&state={}", query["state"]), &begun, Some("cross-site")).await;
        assert_eq!(to(&headers), "/settings/integrations/microsoft365?connect=finish");
        let both = format!("{session}; {}", sent(&headers, "__Host-grant"));
        let (status, _, body) = tell(&api, "/auth/calendar/microsoft/finish", &both, OWN, json!({ "workspace": ws, "tz": "Europe/Berlin" })).await;
        assert_eq!(status, expected, "{body}");
    }
    let snapshot = ask(&api, "GET", &format!("/api/workspaces/{ws}/snapshot"), &session, OWN).await.2;
    assert_eq!((&snapshot["connections"][0]["provider"], &snapshot["connections"][0]["account"]), (&json!("microsoft365"), &json!("ada@example.com")));
    assert!(snapshot["calendars"].as_array().unwrap().iter().any(|calendar| calendar["name"] == "Büro"));
    // Microsoft replaces what opens the account with each use, so the next start of the server needs the new one.
    let store = PgStore::connect(&database(), master()).await.unwrap();
    for (server, used) in [(&service, "refresh_token=first"), (&google_service(&provider, &asked).await.0, "refresh_token=second")] {
        sqlx::query("update sync_job set due_at = case when workspace_id = $1 then now() else 'infinity' end").bind(ws.parse::<Uuid>().unwrap()).execute(store.pool()).await.unwrap();
        server.sync_due().await.unwrap();
        let last = asked.0.lock().unwrap().iter().rfind(|one| one.contains("client_id=office") && one.contains("refresh_token=")).cloned().unwrap();
        assert!(last.contains(used), "{last}");
    }
    let snapshot = ask(&api, "GET", &format!("/api/workspaces/{ws}/snapshot"), &session, OWN).await.2;
    assert_eq!(snapshot["connections"][0]["state"], "ready");
    assert_eq!(tell(&api, "/auth/calendar/elsewhere", &session, OWN, json!({ "workspace": ws })).await.0, 404);
}

#[tokio::test]
async fn calls_are_only_kept_where_the_calendar_makes_them() {
    let provider = Provider::start().await;
    let api = google_site(&provider, &Asked::default()).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    let (_, headers, body) = tell(&api, "/auth/calendar/microsoft", &session, OWN, json!({ "workspace": ws })).await;
    let url = reqwest::Url::parse(body["url"].as_str().unwrap()).unwrap();
    let state = url.query_pairs().find(|(name, _)| name == "state").unwrap().1.into_owned();
    let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/microsoft/callback?code=one&state={state}"), &sent(&headers, "__Host-grant"), Some("cross-site")).await;
    let both = format!("{session}; {}", sent(&headers, "__Host-grant"));
    assert_eq!(tell(&api, "/auth/calendar/microsoft/finish", &both, OWN, json!({ "workspace": ws, "tz": "Europe/Berlin" })).await.0, 200);
    let snapshot = || async { ask(&api, "GET", &format!("/api/workspaces/{ws}/snapshot"), &session, OWN).await.2 };
    let calendars = snapshot().await["calendars"].as_array().unwrap().clone();
    for (name, calls, call) in [("Büro", true, json!("teams")), ("Ohne Teams", false, Value::Null)] {
        let calendar = calendars.iter().find(|one| one["name"] == name).unwrap();
        assert_eq!(calendar["calls"], calls, "{name}");
        let when = json!({ "kind": "timed", "start": "2099-01-12T10:00", "end": "2099-01-12T11:00", "tz": "Europe/Berlin" });
        let event = json!({ "id": Uuid::new_v4(), "calendarId": calendar["id"], "title": name, "location": "", "notes": "", "when": when, "rule": null, "exceptions": [], "reminders": [], "call": "teams", "version": 0 });
        let (status, _, body) = tell(&api, &format!("/api/workspaces/{ws}/changes"), &session, OWN, json!({ "id": Uuid::new_v4(), "events": { "upsert": [event] } })).await;
        assert_eq!(status, 200, "{body}");
        let after = snapshot().await;
        assert_eq!(after["events"].as_array().unwrap().iter().find(|one| one["title"] == name).unwrap()["call"], call, "{name}");
    }
}

#[tokio::test]
async fn administrators_let_their_organisation_connect() {
    let provider = Provider::start().await;
    let api = google_site(&provider, &Asked::default()).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let opened = ask(&api, "GET", "/api/session", &session, OWN).await.2;
    assert_eq!(opened["approvals"], json!({ "microsoft365": "https://app.example.com/auth/calendar/microsoft/approve" }));

    // They need no account here.
    let (status, headers, _) = ask(&api, "GET", "/auth/calendar/microsoft/approve", "", None).await;
    assert_eq!(status, 303);
    let url = reqwest::Url::parse(to(&headers)).unwrap();
    assert_eq!((url.host_str(), url.path()), (Some("login.microsoftonline.com"), "/organizations/v2.0/adminconsent"));
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!((query["client_id"].as_str(), query["scope"].as_str()), ("office", "https://graph.microsoft.com/Calendars.ReadWrite offline_access"));
    assert_eq!(query["redirect_uri"], "https://app.example.com/auth/calendar/microsoft/approved");
    assert_eq!(ask(&api, "GET", "/auth/calendar/google/approve", "", None).await.0, 404);

    for (query, lang, says) in [
        ("admin_consent=True&tenant=x", "de-DE,de;q=0.9", "Trinday ist freigegeben"),
        ("admin_consent=True&tenant=x", "en", "Trinday is approved"),
        ("admin_consent=True&error=access_denied&error_description=%3Cscript%3E", "en", "Trinday is not approved yet"),
        ("", "fr", "Trinday is not approved yet"),
    ] {
        let request = Request::builder().uri(format!("/auth/calendar/microsoft/approved?{query}")).header("accept-language", lang).body(Body::empty()).unwrap();
        let response = api.clone().oneshot(request).await.unwrap();
        assert!(response.headers()["content-security-policy"].to_str().unwrap().starts_with("default-src 'none'"));
        let page = String::from_utf8(to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
        assert!(page.contains(&format!("<h1>{says}</h1>")) && !page.contains("<script"), "{page}");
    }
}

#[tokio::test]
async fn a_missing_approval_is_told_apart_from_a_failure() {
    let provider = Provider::start().await;
    let api = google_site(&provider, &Asked::default()).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    for (error, end) in [("access_denied", "denied"), ("consent_required", "denied"), ("server_error", "failed")] {
        let (begun, state) = to_google(&api, &session, &ws).await;
        let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/google/callback?error={error}&state={state}"), &begun, Some("cross-site")).await;
        assert_eq!(to(&headers), format!("/settings/integrations/googleCalendar?connect={end}"));
    }
}

#[tokio::test]
async fn half_of_the_access_connects_nothing() {
    let provider = Provider::start().await;
    let api = google_site(&provider, &Asked::default()).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    let (begun, state) = to_google(&api, &session, &ws).await;
    let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/google/callback?code=half&state={state}"), &begun, Some("cross-site")).await;
    let both = format!("{session}; {}", sent(&headers, "__Host-grant"));
    assert_eq!(tell(&api, "/auth/calendar/google/finish", &both, OWN, json!({ "workspace": ws, "tz": "Europe/Berlin" })).await.0, 403);
    let snapshot = ask(&api, "GET", &format!("/api/workspaces/{ws}/snapshot"), &session, OWN).await.2;
    assert_eq!(snapshot["connections"], json!([]));
}

#[tokio::test]
async fn nobody_gets_calendars_of_others_slipped_in() {
    let provider = Provider::start().await;
    let asked = Asked::default();
    let api = google_site(&provider, &asked).await;
    let session = sign_in(&api, &provider, &someone()).await;
    let ws = workspace(&api, &session).await;
    let (begun, state) = to_google(&api, &session, &ws).await;
    for (cookie, query, why) in [
        ("", format!("code=one&state={state}"), "failed"),
        (begun.as_str(), "code=one&state=made-up".into(), "failed"),
        (begun.as_str(), "code=one".into(), "failed"),
        (begun.as_str(), format!("code=one%3B%20x&state={state}"), "failed"),
        (begun.as_str(), format!("error=access_denied&state={state}"), "denied"),
    ] {
        let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/google/callback?{query}"), cookie, Some("cross-site")).await;
        assert_eq!(to(&headers), format!("/settings/integrations/googleCalendar?connect={why}"), "{query}");
        assert!(cookies(&headers)[0].contains("Max-Age=0"), "{query}");
    }

    // What began at one provider does not go on at another.
    let (_, headers, _) = ask(&api, "GET", &format!("/auth/calendar/microsoft/callback?code=one&state={state}"), &begun, Some("cross-site")).await;
    assert_eq!(to(&headers), "/settings/integrations/microsoft365?connect=failed");
    let finish = json!({ "workspace": ws, "tz": "Europe/Berlin" });
    assert_eq!(tell(&api, "/auth/calendar/microsoft/finish", &format!("{session}; {begun}.one"), OWN, finish.clone()).await.0, 403);
    let path = "/auth/calendar/google/finish";
    let both = |code: &str| format!("{session}; {begun}.{code}");
    assert_eq!(tell(&api, path, &both("one"), Some("cross-site"), finish.clone()).await.0, 401);
    assert_eq!(tell(&api, path, &format!("{begun}.one"), OWN, finish.clone()).await.0, 401);
    assert_eq!(tell(&api, path, &format!("{session}; {begun}"), OWN, finish.clone()).await.0, 403, "without a code");
    assert_eq!(tell(&api, path, &both("other"), OWN, finish.clone()).await.0, 403, "a code that does not work");
    assert_eq!(tell(&api, path, &both("one"), OWN, json!({ "workspace": ws, "tz": "Nowhere" })).await.0, 422);
    // Someone else signed in meanwhile.
    let other = sign_in(&api, &provider, &someone()).await;
    let theirs = workspace(&api, &other).await;
    let mixed = format!("{other}; {begun}.one");
    assert_eq!(tell(&api, path, &mixed, OWN, json!({ "workspace": theirs, "tz": "Europe/Berlin" })).await.0, 403);
    assert_eq!(tell(&api, path, &mixed, OWN, finish).await.0, 404);
    assert_eq!(tell(&api, "/auth/calendar/google", &session, Some("cross-site"), json!({ "workspace": ws })).await.0, 401);
    // A password of an app has no meaning there.
    let typed = json!({ "provider": "googleCalendar", "account": "ada@example.com", "password": "x", "tz": "Europe/Berlin" });
    assert_eq!(tell(&api, &format!("/api/workspaces/{ws}/connections"), &session, OWN, typed).await.0, 422);
    // This server has no access to Google.
    let plain = site(&provider).await;
    assert_eq!(tell(&plain, "/auth/calendar/google", &session, OWN, json!({ "workspace": ws })).await.0, 404);
}
