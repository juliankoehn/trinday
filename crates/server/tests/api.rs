mod common;
use axum::http::{Request, StatusCode};
use common::*;
use futures_util::StreamExt;
use serde_json::json;
use server::Endpoint;
use store_pg::PgStore;
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
async fn first_session_brings_one_calendar_and_stays_the_same() {
    let (api, a, _) = api().await;
    let first = User::open(&api, &a).await;
    let again = User::open(&api, &a).await;
    assert_eq!((&first.workspace, &first.calendar), (&again.workspace, &again.calendar));
    assert_eq!(first.snapshot().await["calendars"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn simultaneous_first_sessions_create_one_user() {
    let (api, a, _) = api().await;
    let (one, two) = tokio::join!(User::open(&api, &a), User::open(&api, &a));
    assert_eq!(one.workspace, two.workspace);
}

#[tokio::test]
async fn nobody_reaches_the_workspace_of_another_user() {
    let (api, a, b) = api().await;
    let (owner, stranger) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let event = owner.event("Arzt");
    assert_eq!(owner.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let before = owner.snapshot().await;

    for endpoint in Endpoint::ALL {
        let path = endpoint.path().replace("{workspace}", &owner.workspace).replace("{connection}", &owner.calendar).replace("{calendar}", &owner.calendar).replace("{team}", &owner.calendar).replace("{assistant}", &owner.calendar);
        let attempts = match endpoint {
            Endpoint::Session => {
                let (_, own) = send(&api, Some(&b), "GET", &path, None).await;
                assert_ne!(own["workspaceId"], json!(owner.workspace));
                vec![]
            }
            Endpoint::Account => vec![("DELETE", None)],
            Endpoint::Connections => vec![("POST", Some(json!({ "provider": "icloud", "account": "a@example.com", "password": "x", "tz": "UTC" })))],
            Endpoint::Connection => vec![("DELETE", None), ("POST", Some(json!({ "action": "sync" })))],
            Endpoint::Booking => vec![("GET", None), ("POST", Some(json!({ "action": "deleteOffer", "id": owner.calendar })))],
            Endpoint::Brand | Endpoint::TeamBrand => vec![("GET", None), ("POST", Some(json!({ "action": "style", "color": "#1c4480", "plain": false })))],
            Endpoint::Preview => {
                let offer = json!({ "id": Uuid::new_v4(), "slug": "a", "title": "a", "description": "", "minutes": 30, "step": 30, "before": 0, "after": 0, "notice": 0, "ahead": 9, "confirm": false, "active": true, "scheduleId": owner.calendar, "calendarId": null });
                vec![("POST", Some(json!({ "offer": offer, "range": { "from": "2030-01-01T00:00:00Z", "to": "2030-01-02T00:00:00Z" } })))]
            }
            Endpoint::Teams => vec![("GET", None), ("POST", Some(json!({ "name": "a", "own": "a" })))],
            Endpoint::TeamBooking => vec![("GET", None), ("POST", Some(json!({ "action": "sit", "scheduleId": null, "calendarId": null })))],
            Endpoint::TeamPreview => {
                let offer = json!({ "id": Uuid::new_v4(), "slug": "a", "title": "a", "description": "", "minutes": 30, "step": 30, "before": 0, "after": 0, "notice": 0, "ahead": 9, "confirm": false, "active": true, "scheduleId": Uuid::nil(), "calendarId": null });
                vec![("POST", Some(json!({ "shared": { "offer": offer, "who": { "everyone": true } }, "range": { "from": "2030-01-01T00:00:00Z", "to": "2030-01-02T00:00:00Z" } })))]
            }
            Endpoint::TeamTakers => vec![("POST", Some(json!({ "of": [] })))],
            Endpoint::Team => vec![("GET", None), ("POST", Some(json!({ "action": "leave" })))],
            Endpoint::Invitation => vec![("POST", Some(json!({ "key": "a" })))],
            Endpoint::Assistants => {
                let request = json!({ "response_type": "code", "client_id": "a", "redirect_uri": "https://a.example/", "code_challenge": "a", "code_challenge_method": "S256" });
                vec![("GET", None), ("POST", Some(json!({ "action": "admit", "request": request, "rights": ["read"] })))]
            }
            Endpoint::Assistant => vec![("DELETE", None)],
            Endpoint::Mirror => vec![("POST", Some(json!({ "sources": [] })))],
            Endpoint::Billing | Endpoint::TeamBilling => vec![("GET", None), ("POST", Some(json!({ "action": "try" })))],
            Endpoint::Snapshot | Endpoint::Live | Endpoint::Plan => vec![("GET", None)],
            Endpoint::Changes => vec![
                ("POST", Some(json!({ "id": Uuid::new_v4(), "events": { "upsert": [event] } }))),
                ("POST", Some(json!({ "id": Uuid::new_v4(), "events": { "delete": [{ "id": event["id"], "version": 1 }] } }))),
                ("POST", Some(json!({ "id": Uuid::new_v4(), "calendars": { "delete": [{ "id": owner.calendar, "version": 1 }] } }))),
            ],
        };
        let valid = attempts.iter().rev().find_map(|(_, body)| body.clone());
        for (method, body) in attempts {
            assert_eq!(send(&api, Some(&b), method, &path, body).await, (StatusCode::NOT_FOUND, json!({ "error": "notFound" })));
        }
        let method = match endpoint {
            Endpoint::Changes | Endpoint::Connections | Endpoint::Connection | Endpoint::Mirror | Endpoint::Preview | Endpoint::TeamPreview | Endpoint::TeamTakers | Endpoint::Invitation => "POST",
            Endpoint::Account | Endpoint::Assistant => "DELETE",
            _ => "GET",
        };
        assert_eq!(send(&api, None, method, &path, None).await.0, 401);
        assert_eq!(send(&api, Some("wrong"), method, &path, valid).await.0, 401);
    }

    // From the stranger's own workspace: foreign ids neither work nor reveal anything.
    let mut smuggled = stranger.event("x");
    smuggled["calendarId"] = json!(owner.calendar);
    assert_eq!(stranger.change(json!({ "events": { "upsert": [smuggled] } })).await.0, 404);
    let gone = json!({ "events": { "delete": [{ "id": event["id"], "version": 1 }] } });
    assert_eq!(stranger.change(gone).await.0, 200);
    assert_eq!(owner.snapshot().await, before);
}

#[tokio::test]
async fn row_level_security_hides_rows_without_a_workspace() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    user.change(json!({ "events": { "upsert": [user.event("Arzt")] } })).await;
    let store = PgStore::connect(&database(), master()).await.unwrap();
    for table in ["select count(*) from workspace", "select count(*) from membership", "select count(*) from calendar", "select count(*) from event", "select count(*) from operation", "select count(*) from connection", "select count(*) from credential", "select count(*) from credential_access", "select count(*) from user_key", "select count(*) from remote", "select count(*) from booking_brand", "select count(*) from assistant"] {
        let count: i64 = sqlx::query_scalar(table).fetch_one(store.pool()).await.unwrap();
        assert_eq!(count, 0, "{table}");
    }
}

#[tokio::test]
async fn a_stale_version_changes_nothing() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let (_, saved) = user.change(json!({ "events": { "upsert": [user.event("Eins")] } })).await;
    let mut event = saved["events"][0].clone();
    assert_eq!(event["version"], 1);
    event["title"] = json!("Zwei");
    let (status, saved) = user.change(json!({ "events": { "upsert": [event] } })).await;
    assert_eq!((status.as_u16(), &saved["events"][0]["version"]), (200, &json!(2)));
    let before = user.snapshot().await;

    let other = user.event("Neu");
    assert_eq!(user.change(json!({ "events": { "upsert": [other, event] } })).await.0, 409);
    assert_eq!(user.change(json!({ "events": { "delete": [{ "id": event["id"], "version": 1 }] } })).await.0, 409);
    assert_eq!(user.snapshot().await, before);
}

#[tokio::test]
async fn the_same_change_twice_applies_once() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let change = json!({ "id": Uuid::new_v4(), "events": { "upsert": [user.event("Einmal")] } });
    let first = user.change(change.clone()).await;
    assert_eq!(first, user.change(change).await);
    assert_eq!(user.snapshot().await["events"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn deleting_a_calendar_needs_its_events_named_and_the_last_one_stays() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let second = json!({ "id": Uuid::new_v4(), "name": "Sport", "color": "green", "visible": true });
    let mut event = user.event("Klettern");
    event["calendarId"] = second["id"].clone();
    assert_eq!(user.change(json!({ "calendars": { "upsert": [&second] }, "events": { "upsert": [&event] } })).await.0, 200);
    let delete = json!([{ "id": second["id"], "version": 1 }]);
    // An event the request does not name was never seen by the user.
    assert_eq!(user.change(json!({ "calendars": { "delete": delete } })).await.0, 409);
    let named = json!([{ "id": event["id"], "version": 1 }]);
    assert_eq!(user.change(json!({ "calendars": { "delete": delete }, "events": { "delete": named } })).await.0, 200);
    let left = user.snapshot().await;
    assert_eq!((left["calendars"].as_array().unwrap().len(), left["events"].as_array().unwrap().len()), (1, 0));
    assert_eq!(user.change(json!({ "calendars": { "delete": [{ "id": user.calendar, "version": 1 }] } })).await.0, 422);
}

#[tokio::test]
async fn invalid_input_is_refused() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let mut backwards = user.event("x");
    backwards["when"]["end"] = json!("2026-12-23T08:00");
    let mut rule = user.event("x");
    rule["rule"] = json!("FREQ=DAILY\nEXDATE:20261224T090000Z");
    for bad in [json!({ "events": { "upsert": [backwards] } }), json!({ "events": { "upsert": [rule] } }), json!({ "events": 5 }), json!({ "typo": [] })] {
        assert_eq!(user.change(bad).await, (StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": "invalid" })));
    }
}

#[tokio::test]
async fn marks_tasks_and_calendar_options_come_back_as_sent() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let mut event = user.event("x");
    for (name, value) in [("color", json!("red")), ("free", json!(true)), ("private", json!(true)), ("task", json!({ "done": false, "planned": true, "due": "2026-12-24", "minutes": 45 }))] {
        event[name] = value;
    }
    let mut calendar = user.snapshot().await["calendars"][0].clone();
    (calendar["reminders"], calendar["allDayReminders"], calendar["sets"]) = (json!([5]), json!([]), json!([1, 9]));
    let sent = json!({ "calendars": { "upsert": [calendar] }, "events": { "upsert": [event] } });
    assert_eq!(user.change(sent).await.0, 200);
    let mut now = user.snapshot().await;
    for name in ["color", "free", "private", "task"] {
        assert_eq!(now["events"][0][name], event[name]);
    }
    for name in ["reminders", "allDayReminders", "sets"] {
        assert_eq!(now["calendars"][0][name], calendar[name]);
    }
    now["calendars"][0]["sets"] = json!([10]);
    assert_eq!(user.change(json!({ "calendars": { "upsert": [now["calendars"][0]] } })).await.0, 422);
}

/// Reads until `count` ids arrived.
async fn ids(body: axum::body::Body, count: usize) -> Vec<String> {
    let mut stream = body.into_data_stream();
    let mut text = String::new();
    while text.matches("\n\n").count() < count {
        let part = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next()).await.expect("nothing arrived").unwrap().unwrap();
        text.push_str(std::str::from_utf8(&part).unwrap());
    }
    text.lines().filter_map(|line| line.strip_prefix("data: ")).map(Into::into).collect()
}

#[tokio::test]
async fn a_watcher_hears_of_saved_changes_in_its_workspace_and_nothing_else() {
    let (api, a, b) = api().await;
    let (user, stranger) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let request = Request::get(format!("/api/workspaces/{}/live", user.workspace)).header("authorization", format!("Bearer {a}"));
    let response = api.clone().oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap();
    assert_eq!((response.status().as_u16(), response.headers()["content-type"].to_str().unwrap()), (200, "text/event-stream"));

    assert_eq!(stranger.change(json!({ "events": { "upsert": [stranger.event("GEHEIM")] } })).await.0, 200);
    let mut broken = user.event("x");
    broken["when"]["end"] = json!("2026-12-23T08:00");
    assert_eq!(user.change(json!({ "events": { "upsert": [broken] } })).await.0, 422);
    let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [one, two] {
        assert_eq!(user.change(json!({ "id": id, "events": { "upsert": [user.event("x")] } })).await.0, 200);
    }
    assert_eq!(ids(response.into_body(), 2).await, [one.to_string(), two.to_string()]);
}

#[tokio::test]
async fn health_needs_no_sign_in_and_tells_nothing() {
    let (api, ..) = api().await;
    assert_eq!(send(&api, None, "GET", "/health", None).await, (StatusCode::OK, json!({ "ok": true })));
}

#[tokio::test]
async fn passwords_cannot_be_tried_out_endlessly() {
    let (api, a, b) = api().await;
    let (one, other) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let account = json!({ "provider": "icloud", "account": "a@example.com", "password": "x", "tz": "UTC" });
    let connect = |user: &User| (user.token.to_owned(), format!("/api/workspaces/{}/connections", user.workspace));
    let (token, path) = connect(&one);
    for _ in 0..10 {
        assert_eq!(send(&api, Some(&token), "POST", &path, Some(account.clone())).await.0, 502);
    }
    assert_eq!(send(&api, Some(&token), "POST", &path, Some(account.clone())).await, (StatusCode::TOO_MANY_REQUESTS, json!({ "error": "tooMany" })));
    let (token, path) = connect(&other);
    assert_eq!(send(&api, Some(&token), "POST", &path, Some(account)).await.0, 502);
}
