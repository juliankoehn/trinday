//! Programs with an AI: how they get in, what they can do, and what they never see.

mod common;

use std::sync::Arc;

use app::Service;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use common::{User, database, master, nowhere, send};
use serde_json::{Value, json};
use server::{DevIdentity, Endpoint, Web, router_with};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use store_pg::PgStore;
use tower::ServiceExt;
use uuid::Uuid;

const SITE: &str = "https://app.example.com";
const BACK: &str = "https://ai.example/callback?x=1";
const VERIFIER: &str = "a-verifier-that-is-long-enough-for-the-rules-0123456789";

async fn site(plans: bool) -> (Router, String, String) {
    let (a, b) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    let store = PgStore::connect(&database(), master()).await.unwrap();
    let identity = DevIdentity::new([(a.clone(), a.clone()), (b.clone(), b.clone())]);
    let service = Service::new(identity, store, nowhere());
    let web = Web::new(SITE, "http://localhost".into(), "web".into(), "api".into()).unwrap();
    (router_with(Arc::new(if plans { service.with_plans() } else { service }), Some(web)), a, b)
}

async fn ask(api: &Router, method: &str, path: &str, headers: &[(&str, &str)], body: String) -> (StatusCode, HeaderMap, Value) {
    let request = headers.iter().fold(Request::builder().method(method).uri(path), |request, (name, value)| request.header(*name, *value));
    let response = api.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, headers, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn introduce(api: &Router) -> String {
    let body = json!({ "client_name": "Helper", "redirect_uris": ["cursor://x", BACK], "token_endpoint_auth_method": "none" }).to_string();
    let (status, _, client) = ask(api, "POST", "/auth/assistants/register", &[("content-type", "application/json")], body).await;
    assert_eq!((status.as_u16(), &client["redirect_uris"]), (201, &json!([BACK])));
    client["client_id"].as_str().unwrap().into()
}
fn request(client: &str) -> Value {
    json!({ "response_type": "code", "client_id": client, "redirect_uri": BACK, "code_challenge": oauth::challenge(VERIFIER), "code_challenge_method": "S256", "state": "a b&c", "resource": format!("{SITE}/mcp"), "scope": "read events setup" })
}
async fn admit(user: &User<'_>, request: Value, rights: &[&str]) -> (StatusCode, Value) {
    send(user.api, Some(user.token), "POST", &format!("/api/workspaces/{}/assistants", user.workspace), Some(json!({ "action": "admit", "request": request, "rights": rights }))).await
}
async fn code(user: &User<'_>, client: &str, rights: &[&str]) -> String {
    let (status, answer) = admit(user, request(client), rights).await;
    assert_eq!(status, 200);
    let url = reqwest::Url::parse(answer["url"].as_str().unwrap()).unwrap();
    let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    assert_eq!((url.host_str(), &query[0].0[..], &query[2], &query[3]), (Some("ai.example"), "x", &("state".into(), "a b&c".into()), &("iss".into(), SITE.into())));
    assert_eq!(query[1].0, "code");
    query[1].1.clone()
}
async fn fetch(api: &Router, form: &[(&str, &str)]) -> (StatusCode, Value) {
    let body = reqwest::Url::parse_with_params("http://x/", form).unwrap().query().unwrap().to_owned();
    let (status, headers, body) = ask(api, "POST", "/auth/assistants/token", &[("content-type", "application/x-www-form-urlencoded")], body).await;
    assert_eq!(headers["cache-control"], "no-store");
    (status, body)
}
async fn redeem(api: &Router, client: &str, code: &str, verifier: &str) -> (StatusCode, Value) {
    fetch(api, &[("grant_type", "authorization_code"), ("client_id", client), ("code", code), ("redirect_uri", BACK), ("code_verifier", verifier), ("resource", &format!("{SITE}/mcp"))]).await
}
async fn renew(api: &Router, client: &str, refresh: &str) -> (StatusCode, Value) {
    fetch(api, &[("grant_type", "refresh_token"), ("client_id", client), ("refresh_token", refresh)]).await
}

/// A key that opens the tools.
async fn key(user: &User<'_>, rights: &[&str]) -> String {
    let client = introduce(user.api).await;
    let code = code(user, &client, rights).await;
    let (status, keys) = redeem(user.api, &client, &code, VERIFIER).await;
    assert_eq!(status, 200);
    keys["access_token"].as_str().unwrap().into()
}

async fn rpc(api: &Router, key: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string();
    let (status, _, answer) = ask(api, "POST", "/mcp", &[("authorization", &format!("Bearer {key}")), ("mcp-protocol-version", "2025-11-25")], body).await;
    assert_eq!((status.as_u16(), &answer["id"]), (200, &json!(7)), "{answer}");
    answer
}
/// What the tool returned, or what it said instead.
async fn try_tool(api: &Router, key: &str, name: &str, input: Value) -> Result<Value, String> {
    let answer = rpc(api, key, "tools/call", json!({ "name": name, "arguments": input })).await;
    let (result, text) = (&answer["result"], answer["result"]["content"][0]["text"].as_str().unwrap());
    if result["isError"] == true {
        return Err(text.into());
    }
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), result["structuredContent"]);
    Ok(result["structuredContent"].clone())
}
async fn tool(api: &Router, key: &str, name: &str, input: Value) -> Value {
    try_tool(api, key, name, input).await.unwrap_or_else(|text| panic!("{name}: {text}"))
}

#[tokio::test]
async fn a_program_finds_its_way_in_and_only_as_far_as_the_user_lets_it() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let (status, headers, _) = ask(&api, "POST", "/mcp", &[], "{}".into()).await;
    assert_eq!(status, 401);
    let how = headers["www-authenticate"].to_str().unwrap();
    let place = how.split('"').nth(1).unwrap().strip_prefix(SITE).unwrap();
    let resource = ask(&api, "GET", place, &[], String::new()).await.2;
    assert_eq!((&resource["resource"], &resource["authorization_servers"]), (&json!(format!("{SITE}/mcp")), &json!([SITE])));
    let issuer = ask(&api, "GET", "/.well-known/oauth-authorization-server", &[], String::new()).await.2;
    assert_eq!((&issuer["issuer"], &issuer["authorization_endpoint"]), (&json!(SITE), &json!(format!("{SITE}/connect"))));

    let client = introduce(&api).await;
    let path = format!("/api/workspaces/{}/assistants", user.workspace);
    let (_, shown) = send(&api, Some(&a), "POST", &path, Some(json!({ "action": "describe", "request": request(&client) }))).await;
    assert_eq!((&shown["name"], &shown["host"], &shown["rights"]), (&json!("Helper"), &json!("ai.example"), &json!(["read", "events", "setup"])));
    assert!(shown["deny"].as_str().unwrap().starts_with("https://ai.example/callback?x=1&error=access_denied&"));

    let code = code(&user, &client, &["read"]).await;
    // Nobody sees it before it came back for its keys.
    assert_eq!(send(&api, Some(&a), "GET", &path, None).await.1, json!({ "url": format!("{SITE}/mcp"), "assistants": [] }));
    let (_, keys) = redeem(&api, &client, &code, VERIFIER).await;
    assert_eq!((&keys["scope"], &keys["expires_in"], &keys["token_type"]), (&json!("read"), &json!(3600), &json!("Bearer")));
    let key = keys["access_token"].as_str().unwrap();
    let list = rpc(&api, key, "tools/list", json!({})).await;
    let names: Vec<_> = list["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["get_overview", "list_events", "find_free_times"]);
    let refused = try_tool(&api, key, "create_event", json!({ "title": "x", "start": "2026-12-28", "timeZone": "Europe/Berlin" })).await.unwrap_err();
    assert!(refused.contains("did not allow"), "{refused}");

    // It opens nothing but the tools.
    for endpoint in Endpoint::ALL {
        let path = endpoint.path().replace("{workspace}", &user.workspace);
        let path = ["{connection}", "{calendar}", "{team}", "{assistant}"].iter().fold(path, |path, name| path.replace(name, &user.calendar));
        for token in [key.to_owned(), format!("ai:{key}")] {
            for method in ["GET", "POST", "DELETE"] {
                let status = send(&api, Some(&token), method, &path, Some(json!({}))).await.0;
                // A body that makes no sense is refused before anyone asks who sent it.
                let senseless = status == 422 && method == "POST";
                assert!(status == 401 || status == 405 || senseless, "{method} {path} {status}");
            }
        }
    }

    for token in [key.to_owned(), format!("ai:{key}")] {
        let change = json!({ "id": Uuid::new_v4(), "events": { "upsert": [user.event("x")] } });
        assert_eq!(send(&api, Some(&token), "POST", &format!("/api/workspaces/{}/changes", user.workspace), Some(change)).await.0, 401);
    }

    let known = send(&api, Some(&a), "GET", &path, None).await.1["assistants"][0].clone();
    assert_eq!((&known["name"], &known["host"], &known["rights"]), (&json!("Helper"), &json!("ai.example"), &json!(["read"])));
    assert_eq!(send(&api, Some(&a), "DELETE", &format!("{path}/{}", known["id"].as_str().unwrap()), None).await.0, 200);
    assert_eq!(ask(&api, "POST", "/mcp", &[("authorization", &format!("Bearer {key}"))], "{}".into()).await.0, 401);
    assert_eq!(renew(&api, &client, keys["refresh_token"].as_str().unwrap()).await, (StatusCode::BAD_REQUEST, json!({ "error": "invalid_grant" })));
}

#[tokio::test]
async fn a_code_works_once_and_only_for_who_asked() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let client = introduce(&api).await;
    let first = code(&user, &client, &["read"]).await;
    assert_eq!(redeem(&api, &client, &first, "someone-else-who-saw-the-code-but-not-the-verifier").await.1, json!({ "error": "invalid_grant" }));
    assert_eq!(redeem(&api, &client, &first, VERIFIER).await.0, 400, "a wrong try ends it");
    let second = code(&user, &client, &["read"]).await;
    let (status, keys) = redeem(&api, &client, &second, VERIFIER).await;
    assert_eq!(status, 200);
    assert_eq!(redeem(&api, &client, &second, VERIFIER).await.0, 400);
    assert_eq!(renew(&api, &client, keys["refresh_token"].as_str().unwrap()).await.0, 400, "a code that comes twice ends what it gave");
    assert_eq!(redeem(&api, &client, "", VERIFIER).await.0, 400);

    for (name, bad) in [("redirect_uri", json!("https://evil.example/")), ("code_challenge_method", json!("plain")), ("code_challenge", json!("short")), ("resource", json!("https://other.example/mcp")), ("response_type", json!("token")), ("client_id", json!("made-up"))] {
        let mut request = request(&client);
        request[name] = bad;
        assert_eq!(admit(&user, request, &["read"]).await.0, 422, "{name}");
    }
    for rights in [&["events"][..], &[], &["read", "read"]] {
        assert_eq!(admit(&user, request(&client), rights).await.0, 422, "{rights:?}");
    }
}

#[tokio::test]
async fn keys_change_and_an_old_one_ends_it() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let client = introduce(&api).await;
    let code = code(&user, &client, &["read"]).await;
    let first = redeem(&api, &client, &code, VERIFIER).await.1;
    let refresh = first["refresh_token"].as_str().unwrap();
    assert_eq!(renew(&api, "other", refresh).await.0, 400);
    let (status, second) = renew(&api, &client, refresh).await;
    assert_eq!(status, 200);
    let works = async |keys: &Value| ask(&api, "POST", "/mcp", &[("authorization", &format!("Bearer {}", keys["access_token"].as_str().unwrap()))], "{}".into()).await.0 != 401;
    assert!(works(&second).await && !works(&first).await);
    // The answer got lost, so the program asks again.
    let (status, third) = renew(&api, &client, refresh).await;
    assert_eq!(status, 200);
    assert!(works(&third).await && third == second, "both answers have to work, whichever the program keeps");

    let mut db = PgConnection::connect(&database()).await.unwrap();
    let mut run = async |sql: &str| {
        let mut tx = db.begin().await.unwrap();
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&user.workspace).execute(&mut *tx).await.unwrap();
        let done = sqlx::query(AssertSqlSafe(sql.to_owned())).execute(&mut *tx).await.unwrap().rows_affected();
        tx.commit().await.unwrap();
        done
    };
    assert_eq!(run("update assistant set token_until = now() - interval '1 second'").await, 1);
    assert!(!works(&third).await);
    assert_eq!(run("update assistant set token_until = now() + interval '1 hour', turned_at = now() - interval '2 minutes'").await, 1);
    assert!(works(&third).await);
    // Much later only a thief comes with a used one.
    assert_eq!(renew(&api, &client, refresh).await.0, 400);
    assert!(!works(&third).await);
    assert_eq!(renew(&api, &client, third["refresh_token"].as_str().unwrap()).await.0, 400);

    // However often the thief went on in the meantime.
    let code = self::code(&user, &client, &["read"]).await;
    let stolen = redeem(&api, &client, &code, VERIFIER).await.1;
    let mut last = stolen.clone();
    for _ in 0..3 {
        last = renew(&api, &client, last["refresh_token"].as_str().unwrap()).await.1;
    }
    assert!(works(&last).await);
    assert_eq!(renew(&api, &client, stolen["refresh_token"].as_str().unwrap()).await.0, 400);
    assert!(!works(&last).await);
}

#[tokio::test]
async fn both_kinds_of_programs_are_understood() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let key = key(&user, &["read"]).await;
    let bearer = format!("Bearer {key}");
    let hello = rpc(&api, &key, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "x", "version": "1" } })).await;
    assert_eq!((&hello["result"]["protocolVersion"], &hello["result"]["serverInfo"]["name"]), (&json!("2025-06-18"), &json!("trinday")));
    assert_eq!(rpc(&api, &key, "initialize", json!({ "protocolVersion": "1999-01-01" })).await["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(rpc(&api, &key, "ping", json!({})).await["result"], json!({}));
    assert_eq!(rpc(&api, &key, "resources/list", json!({})).await["error"]["code"], -32601);
    assert_eq!(rpc(&api, &key, "tools/call", json!({ "name": "x" })).await["error"]["code"], -32602);
    let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    assert_eq!(ask(&api, "POST", "/mcp", &[("authorization", &bearer)], note).await.0, 202);
    for method in ["GET", "DELETE"] {
        assert_eq!(ask(&api, method, "/mcp", &[("authorization", &bearer)], String::new()).await.0, 405);
    }
    for (body, code) in [("{", -32700), ("[]", -32600), ("{\"id\":1}", -32600)] {
        let (status, _, answer) = ask(&api, "POST", "/mcp", &[("authorization", &bearer)], body.into()).await;
        assert_eq!((status.as_u16(), &answer["error"]["code"]), (400, &json!(code)));
    }
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    assert_eq!(ask(&api, "POST", "/mcp", &[("authorization", &bearer), ("origin", "https://evil.example")], ping).await.0, 403);

    let modern = async |method: &str, name: Option<&str>, version: &str, headers: &[(&str, &str)]| {
        let mut params = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {} } });
        if let Some(name) = name {
            params["name"] = json!(name);
        }
        let headers: Vec<_> = headers.iter().copied().chain([("authorization", bearer.as_str())]).collect();
        let (status, _, answer) = ask(&api, "POST", "/mcp", &headers, json!({ "jsonrpc": "2.0", "id": "a", "method": method, "params": params }).to_string()).await;
        (status.as_u16(), answer)
    };
    const NOW: &str = "2026-07-28";
    let (status, found) = modern("server/discover", None, NOW, &[("mcp-protocol-version", NOW), ("mcp-method", "server/discover")]).await;
    assert_eq!((status, &found["result"]["supportedVersions"], &found["result"]["resultType"]), (200, &json!([NOW]), &json!("complete")));
    let call = [("mcp-protocol-version", NOW), ("mcp-method", "tools/call"), ("mcp-name", "get_overview")];
    let (status, done) = modern("tools/call", Some("get_overview"), NOW, &call).await;
    assert_eq!((status, &done["result"]["isError"], &done["result"]["resultType"]), (200, &json!(false), &json!("complete")));
    let (status, other) = modern("tools/call", Some("list_events"), NOW, &call).await;
    assert_eq!((status, &other["error"]["code"]), (400, &json!(-32020)));
    let (status, future) = modern("tools/list", None, "2030-01-01", &[("mcp-protocol-version", "2030-01-01"), ("mcp-method", "tools/list")]).await;
    assert_eq!((status, &future["error"]["code"], &future["error"]["data"]["requested"]), (400, &json!(-32022), &json!("2030-01-01")));
    assert_eq!(modern("ping", None, NOW, &[("mcp-protocol-version", NOW), ("mcp-method", "ping")]).await.0, 404);
}

#[tokio::test]
async fn it_keeps_the_calendar() {
    let (api, a, b) = site(false).await;
    let (user, stranger) = (User::open(&api, &a).await, User::open(&api, &b).await);
    let key = key(&user, &["read", "events"]).await;
    let all = json!({ "from": "2026-12-28", "to": "2027-01-31", "timeZone": "Europe/Berlin" });
    let read = async || tool(&api, &key, "list_events", all.clone()).await["events"].as_array().unwrap().clone();

    let made = tool(&api, &key, "create_event", json!({ "title": "Zahnarzt", "start": "2026-12-28T15:00", "end": "2026-12-28T15:45", "timeZone": "Europe/Berlin", "location": "Kiel" })).await;
    let event = &made["event"];
    assert_eq!((&event["title"], &event["start"], &event["end"], &event["calendarId"]), (&json!("Zahnarzt"), &json!("2026-12-28T15:00"), &json!("2026-12-28T15:45"), &json!(user.calendar)));
    // From now on it knows the zone of the user.
    let moved = tool(&api, &key, "update_event", json!({ "id": event["id"], "start": "2026-12-29T10:00" })).await;
    assert_eq!((&moved["event"]["start"], &moved["event"]["end"], &moved["event"]["location"]), (&json!("2026-12-29T10:00"), &json!("2026-12-29T10:45"), &json!("Kiel")));

    let weekly = tool(&api, &key, "create_event", json!({ "title": "Sport", "start": "2027-01-04T18:00", "repeat": "RRULE:FREQ=WEEKLY;COUNT=4" })).await;
    let id = &weekly["event"]["id"];
    let second = read().await.into_iter().find(|one| one["start"] == "2027-01-11T18:00").unwrap();
    let changed = tool(&api, &key, "update_event", json!({ "id": id, "occurrence": second["occurrence"], "title": "Yoga" })).await;
    assert_eq!((&changed["event"]["title"], &changed["event"]["start"]), (&json!("Yoga"), &json!("2027-01-11T18:00")));
    // On a day that has another date of the series already.
    for (to, start) in [("2027-01-18T19:00", "2027-01-18T19:00"), ("2027-01-11T18:00", "2027-01-11T18:00")] {
        let moved = tool(&api, &key, "update_event", json!({ "id": id, "occurrence": second["occurrence"], "start": to })).await;
        assert_eq!((&moved["event"]["title"], &moved["event"]["start"]), (&json!("Yoga"), &json!(start)));
    }
    let third = read().await.into_iter().find(|one| one["start"] == "2027-01-18T18:00").unwrap();
    assert!(try_tool(&api, &key, "delete_event", json!({ "id": id, "scope": "this" })).await.is_err());
    tool(&api, &key, "delete_event", json!({ "id": id, "occurrence": third["occurrence"] })).await;
    let titles: Vec<_> = read().await.iter().map(|one| one["title"].as_str().unwrap().to_owned()).collect();
    assert_eq!(titles, ["Zahnarzt", "Sport", "Yoga", "Sport"]);

    let free = tool(&api, &key, "find_free_times", json!({ "from": "2036-12-29", "to": "2036-12-29", "minutes": 60 })).await;
    assert_eq!(free["free"], json!([{ "start": "2036-12-29T09:00", "end": "2036-12-29T18:00" }]));
    tool(&api, &key, "create_event", json!({ "title": "x", "start": "2036-12-29T09:30", "end": "2036-12-29T12:00" })).await;
    let free = tool(&api, &key, "find_free_times", json!({ "from": "2036-12-29", "to": "2036-12-29", "minutes": 60 })).await;
    assert_eq!(free["free"], json!([{ "start": "2036-12-29T12:00", "end": "2036-12-29T18:00" }]));

    // Guests need a calendar whose provider writes to them.
    assert!(try_tool(&api, &key, "create_event", json!({ "title": "x", "start": "2026-12-28", "guests": ["ada@example.com"] })).await.unwrap_err().contains("connected account"));
    assert!(try_tool(&api, &key, "create_event", json!({ "titel": "x" })).await.unwrap_err().contains("titel"));

    // Someone else's events and calendars do not exist.
    let theirs = stranger.change(json!({ "events": { "upsert": [stranger.event("Geheim")] } })).await.1["events"][0].clone();
    for (name, input) in [("delete_event", json!({ "id": theirs["id"] })), ("update_event", json!({ "id": theirs["id"], "title": "x" })), ("create_event", json!({ "title": "x", "start": "2026-12-28", "calendarId": stranger.calendar }))] {
        assert!(try_tool(&api, &key, name, input).await.is_err(), "{name}");
    }
    assert!(!tool(&api, &key, "list_events", json!({ "from": "2026-12-01", "to": "2026-12-31" })).await.to_string().contains("Geheim"));
    assert_eq!(stranger.snapshot().await["events"][0], theirs);

    tool(&api, &key, "delete_event", json!({ "id": event["id"] })).await;
    assert!(!read().await.iter().any(|one| one["title"] == "Zahnarzt"));
}

#[tokio::test]
async fn private_events_only_show_that_the_time_is_taken() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let key = key(&user, &["read", "events"]).await;
    let mut event = user.event("Geheim");
    (event["private"], event["notes"], event["location"]) = (json!(true), json!("Geheim"), json!("Geheim"));
    assert_eq!(user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let seen = tool(&api, &key, "list_events", json!({ "from": "2026-12-23", "to": "2026-12-23" })).await;
    assert_eq!((&seen["events"][0]["private"], &seen["events"][0]["start"]), (&json!(true), &json!("2026-12-23T09:00")));
    assert!(!seen.to_string().contains("Geheim"));
    // Not even by asking for the words in it.
    assert_eq!(tool(&api, &key, "list_events", json!({ "from": "2026-12-23", "to": "2026-12-23", "query": "geheim" })).await["events"], json!([]));
    assert!(try_tool(&api, &key, "update_event", json!({ "id": event["id"], "private": false })).await.is_err());
    let moved = tool(&api, &key, "update_event", json!({ "id": event["id"], "start": "2026-12-23T11:00" })).await;
    assert!(!moved.to_string().contains("Geheim"));
    // An invitation would tell the guest.
    assert!(try_tool(&api, &key, "update_event", json!({ "id": event["id"], "guests": ["someone@example.com"] })).await.is_err());
    assert!(try_tool(&api, &key, "list_events", json!({ "from": "2026-12-23", "to": "+262142-12-31" })).await.is_err());
    assert_eq!(user.snapshot().await["events"][0]["title"], "Geheim");
}

#[tokio::test]
async fn it_sets_up_a_booking_page_that_guests_can_use() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let key = key(&user, &["read", "events", "setup"]).await;
    assert_eq!(tool(&api, &key, "get_booking_setup", json!({})).await["page"], Value::Null);
    assert!(try_tool(&api, &key, "save_booking_type", json!({ "title": "x" })).await.unwrap_err().contains("save_booking_page"));
    let handle = format!("studio-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let setup = tool(&api, &key, "save_booking_page", json!({ "handle": handle, "name": "Studio Nord", "timeZone": "Europe/Berlin", "language": "de" })).await;
    assert_eq!((&setup["page"]["url"], &setup["workingHours"][0]["name"]), (&json!(format!("{SITE}/b/{handle}")), &json!("Arbeitszeit")));
    let hours = &setup["workingHours"][0]["id"];
    let saved = tool(&api, &key, "save_working_hours", json!({ "id": hours, "weekly": { "monday": ["09:00-12:00"], "saturday": [] }, "days": { "2036-12-31": [] } })).await;
    assert_eq!((&saved["workingHours"]["weekly"]["monday"], &saved["workingHours"]["weekly"]["tuesday"], &saved["workingHours"]["days"]), (&json!(["09:00-12:00"]), &json!(["09:00-17:00"]), &json!({ "2036-12-31": [] })));

    let made = tool(&api, &key, "save_booking_type", json!({ "title": "Erstes Gespräch", "minutes": 60, "step": 60, "notice": 0, "questions": [{ "label": "Worum geht es?", "kind": "short" }], "places": [{ "kind": "phone" }] })).await;
    let offer = &made["bookingType"];
    assert_eq!((&offer["slug"], &offer["active"], &offer["url"]), (&json!("erstes-gespraech"), &json!(true), &json!(format!("{SITE}/b/{handle}/erstes-gespraech"))));
    let paused = tool(&api, &key, "save_booking_type", json!({ "id": offer["id"], "description": "Kurz" })).await;
    assert_eq!((&paused["bookingType"]["description"], &paused["bookingType"]["questions"]), (&json!("Kurz"), &offer["questions"]));
    assert!(try_tool(&api, &key, "save_booking_type", json!({ "title": "Erstes Gespräch" })).await.unwrap_err().contains("slug"));
    assert!(try_tool(&api, &key, "save_booking_type", json!({ "title": "Video", "places": [{ "kind": "meet" }] })).await.unwrap_err().contains("Google"));
    assert!(try_tool(&api, &key, "delete_working_hours", json!({ "id": hours })).await.is_err());

    let from = chrono::Utc::now().date_naive() + chrono::TimeDelta::days(7);
    let times = tool(&api, &key, "get_bookable_times", json!({ "id": offer["id"], "from": from, "to": from + chrono::TimeDelta::days(6) })).await;
    let times = times["times"].as_array().unwrap();
    // Three on Monday and eight on each of the other four days.
    assert_eq!(times.len(), 35);

    assert_eq!(tool(&api, &key, "list_bookings", json!({})).await["bookings"], json!([]));
    tool(&api, &key, "delete_booking_type", json!({ "id": offer["id"] })).await;
    assert_eq!(tool(&api, &key, "get_booking_setup", json!({})).await["bookingTypes"], json!([]));

    let calendar = tool(&api, &key, "save_calendar", json!({ "name": "Verein", "color": "green" })).await["calendar"].clone();
    assert!(try_tool(&api, &key, "save_calendar", json!({ "id": calendar["id"], "color": "javascript" })).await.is_err());
    tool(&api, &key, "set_busy_copies", json!({ "target": calendar["id"], "sources": [user.calendar] })).await;
    let overview = tool(&api, &key, "get_overview", json!({})).await;
    assert_eq!((&overview["busyCopies"][0]["sources"], &overview["timeZone"], &overview["usualCalendarId"]), (&json!([user.calendar]), &json!("Europe/Berlin"), &json!(user.calendar)));
}

#[tokio::test]
async fn guests_who_booked_stay_between_them_and_the_user() {
    let (api, a, _) = site(false).await;
    let user = User::open(&api, &a).await;
    let key = key(&user, &["read", "events", "setup"]).await;
    let handle = format!("studio-{}", &Uuid::new_v4().simple().to_string()[..12]);
    tool(&api, &key, "save_booking_page", json!({ "handle": handle, "name": "Studio Nord", "timeZone": "Europe/Berlin", "language": "de" })).await;
    let offer = tool(&api, &key, "save_booking_type", json!({ "title": "Termin", "notice": 0, "confirm": true, "places": [{ "kind": "phone" }] })).await["bookingType"].clone();
    let from = chrono::Utc::now().date_naive() + chrono::TimeDelta::days(7);
    let path = format!("/api/pages/{handle}/termin?from={from}T00:00:00Z&to={}T00:00:00Z", from + chrono::TimeDelta::days(7));
    let free = send(&api, None, "GET", &path, None).await.1;
    let visitor = json!({ "name": "Ada",  "email": "geheim@example.com", "notes": "GEHEIM", "tz": "Europe/Berlin" });
    let body = json!({ "key": oauth::random(), "start": free["slots"][0], "visitor": visitor, "choices": { "place": offer["places"][0]["id"], "detail": "+49 431 5550123" } });
    let (status, answer) = send(&api, None, "POST", &format!("/api/pages/{handle}/termin"), Some(body)).await;
    assert_eq!(status, 200, "{answer}");

    let waiting = tool(&api, &key, "list_bookings", json!({ "waiting": true })).await;
    let booking = &waiting["bookings"][0];
    assert_eq!((&booking["guest"], &booking["status"]), (&json!("Ada"), &json!("pending")));
    let done = tool(&api, &key, "decide_booking", json!({ "id": booking["id"], "decision": "accept" })).await;
    assert_eq!(done["booking"]["status"], "accepted");
    let events = tool(&api, &key, "list_events", json!({ "from": from, "to": from + chrono::TimeDelta::days(7) })).await;
    assert!(events["events"][0]["booking"].is_string(), "{events}");
    for seen in [&waiting, &done, &events, &offer] {
        assert!(!["geheim", "GEHEIM", "5550123"].iter().any(|secret| seen.to_string().contains(secret)), "{seen}");
    }
    // Nor by making another event out of it, or when its account was connected anew.
    let id = &events["events"][0]["id"];
    for (name, value) in [("repeat", json!("FREQ=DAILY;COUNT=3")), ("guests", json!(["someone@example.com"])), ("calendarId", tool(&api, &key, "save_calendar", json!({ "name": "Verein" })).await["calendar"]["id"].clone())] {
        assert!(try_tool(&api, &key, "update_event", json!({ "id": id, name: value })).await.is_err(), "{name}");
    }
    tool(&api, &key, "update_event", json!({ "id": id, "reminders": [5] })).await;
    let again = user.change(json!({ "events": { "upsert": [user.event("Neu")] } })).await.1["events"][0].clone();
    let mut db = PgConnection::connect(&database()).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(&user.workspace).execute(&mut *tx).await.unwrap();
    sqlx::query("update booking set uid = 'u-1'").execute(&mut *tx).await.unwrap();
    let place = sqlx::query("insert into remote (workspace_id, calendar_id, path, raw, event_id) values ($1::uuid, $2::uuid, '/x', E'BEGIN:VEVENT\\r\\nUID:u-1\\r\\n', $3::uuid)");
    place.bind(&user.workspace).bind(&user.calendar).bind(again["id"].as_str().unwrap()).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let near = tool(&api, &key, "list_events", json!({ "from": "2026-12-23", "to": "2026-12-23" })).await;
    assert!(near["events"][0]["booking"].is_string(), "{near}");
    // The words cannot be found either.
    assert_eq!(tool(&api, &key, "list_events", json!({ "from": from, "to": from + chrono::TimeDelta::days(7), "query": "geheim" })).await["events"], json!([]));
}

#[tokio::test]
async fn a_plan_counts_for_programs_too() {
    let (api, a, _) = site(true).await;
    let user = User::open(&api, &a).await;
    let key = key(&user, &["read", "setup"]).await;
    let handle = format!("studio-{}", &Uuid::new_v4().simple().to_string()[..12]);
    tool(&api, &key, "save_booking_page", json!({ "handle": handle, "name": "Studio Nord", "timeZone": "Europe/Berlin", "language": "de" })).await;
    tool(&api, &key, "save_booking_type", json!({ "title": "Eins" })).await;
    assert!(try_tool(&api, &key, "save_booking_type", json!({ "title": "Zwei" })).await.unwrap_err().contains("another active booking type"));
    let asking = json!({ "title": "Drei", "questions": [{ "label": "Thema?", "kind": "short" }] });
    assert!(try_tool(&api, &key, "save_booking_type", asking).await.unwrap_err().contains("`questions`"));
}
