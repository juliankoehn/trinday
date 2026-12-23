//! Checks what the app needs from Google Calendar. Prints check names and status codes, never event content.

use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use oauth::{Pages, ProviderConfig, Secret, refresh, sign_in};
use spike_oauth::vault;

const API: &str = "https://www.googleapis.com/calendar/v3";
const CALENDAR: &str = "Calendar Spike";

struct Google {
    http: Client,
    token: Secret,
}

impl Google {
    async fn call(&self, method: Method, path: &str, query: &[(&str, &str)], etag: Option<&str>, body: Option<Value>) -> anyhow::Result<(StatusCode, Value)> {
        let mut url = url::Url::parse(&format!("{API}{path}"))?;
        url.query_pairs_mut().extend_pairs(query);
        let mut request = self.http.request(method, url).bearer_auth(self.token.expose());
        if let Some(etag) = etag {
            request = request.header("If-Match", etag);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|_| anyhow!("Google could not be reached"))?;
        Ok((response.status(), response.json().await.unwrap_or(Value::Null)))
    }

    /// Returns the changed events and the next sync token.
    async fn changes(&self, events: &str, sync_token: Option<&str>) -> anyhow::Result<(Vec<Value>, String)> {
        let mut items = Vec::new();
        let mut page = String::new();
        loop {
            let mut query = vec![("maxResults", "250")];
            query.extend(sync_token.map(|token| ("syncToken", token)));
            if !page.is_empty() {
                query.push(("pageToken", &page));
            }
            let (status, body) = self.call(Method::GET, events, &query, None, None).await?;
            if status != 200 {
                bail!("listing events answered {status}");
            }
            items.extend(body["items"].as_array().cloned().unwrap_or_default());
            if let Some(token) = body["nextSyncToken"].as_str() {
                return Ok((items, token.to_owned()));
            }
            page = body["nextPageToken"].as_str().context("neither page nor sync token")?.to_owned();
        }
    }
}

fn check(name: &str, passed: bool, status: StatusCode) -> bool {
    if passed { println!("{name:<8} ok") } else { println!("{name:<8} FAIL {}", status.as_u16()) }
    passed
}

fn text<'a>(value: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    value[key].as_str().with_context(|| format!("answer has no {key}"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cfg = ProviderConfig {
        auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token_url: "https://oauth2.googleapis.com/token".into(),
        client_id: vault::ask("google-client-id", "Google client ID (input stays hidden)")?.expose().to_owned(),
        client_secret: Some(vault::ask("google-client-secret", "Google client secret (input stays hidden)")?),
        scopes: vec![
            "https://www.googleapis.com/auth/calendar.events".into(),
            "https://www.googleapis.com/auth/calendar.calendarlist.readonly".into(),
        ],
        extra: vec![("access_type".into(), "offline".into()), ("prompt".into(), "consent".into())],
        ports: vec![],
        timeout: Duration::from_secs(900),
        pages: Pages { title: "Kalender".into(), done: "Fertig.".into(), cancelled: "Abgebrochen.".into() },
    };

    if std::env::args().nth(1).as_deref() == Some("refresh-only") {
        let token = vault::get("google-refresh")?.context("sign in first")?;
        refresh(&cfg, &token).await?;
        println!("refresh ok");
        return Ok(());
    }

    let tokens = sign_in(&cfg, |url| {
        println!("browser opened, waiting up to 15 minutes");
        if Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_err() {
            println!("could not open the browser");
        }
    })
    .await?;
    let token = tokens.refresh.context("Google sent no refresh token")?;
    vault::put("google-refresh", &token)?;
    let google = Google {
        token: refresh(&cfg, &token).await?.access,
        http: Client::builder().timeout(Duration::from_secs(20)).build()?,
    };
    println!("sign-in and refresh ok");

    let (status, list) = google.call(Method::GET, "/users/me/calendarList", &[("maxResults", "250")], None, None).await?;
    let calendar = list["items"].as_array().into_iter().flatten().find(|c| c["summary"] == CALENDAR && c["accessRole"] == "owner");
    if !check("list", calendar.is_some(), status) {
        bail!("no own calendar named {CALENDAR:?}, nothing was written");
    }
    let calendar: String = url::form_urlencoded::byte_serialize(text(calendar.unwrap(), "id")?.as_bytes()).collect();
    let events = format!("/calendars/{calendar}/events");

    let body = json!({
        "summary": "Spike",
        "start": { "dateTime": "2027-01-15T10:00:00", "timeZone": "Europe/Berlin" },
        "end": { "dateTime": "2027-01-15T11:00:00", "timeZone": "Europe/Berlin" },
        "conferenceData": { "createRequest": { "requestId": format!("spike-{}", std::process::id()), "conferenceSolutionKey": { "type": "hangoutsMeet" } } }
    });
    let (status, created) = google.call(Method::POST, &events, &[("conferenceDataVersion", "1"), ("sendUpdates", "none")], None, Some(body)).await?;
    if status != 200 {
        check("create", false, status);
        bail!("could not create the test event");
    }
    let event = format!("{events}/{}", text(&created, "id")?);

    let result = run_checks(&google, &events, &event, text(&created, "id")?).await;
    let (status, _) = google.call(Method::DELETE, &event, &[("sendUpdates", "none")], None, None).await?;
    let (sync_token, mut passed) = match result {
        Ok(done) => done,
        Err(error) => {
            println!("test event removed: {}", status == 204);
            return Err(error);
        }
    };
    let (changed, _) = google.changes(&events, Some(&sync_token)).await?;
    let gone = changed.len() == 1 && changed[0]["status"] == "cancelled";
    passed &= check("delete", status == 204 && gone, status);
    if !passed {
        bail!("at least one check failed");
    }
    println!("all checks passed");
    Ok(())
}

async fn run_checks(google: &Google, events: &str, event: &str, id: &str) -> anyhow::Result<(String, bool)> {
    let mut link = false;
    let mut status = StatusCode::OK;
    for _ in 0..5 {
        let (now, body) = google.call(Method::GET, event, &[], None, None).await?;
        status = now;
        link = body["hangoutLink"].is_string();
        if link {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let mut passed = check("create", link, status);

    let mark = json!({ "extendedProperties": { "private": { "calendarCopy": "1" } } });
    google.call(Method::PATCH, event, &[("sendUpdates", "none")], None, Some(mark)).await?;
    let (status, marked) = google.call(Method::GET, event, &[], None, None).await?;
    passed &= check("mark", marked["extendedProperties"]["private"]["calendarCopy"] == "1", status);

    let (_, sync_token) = google.changes(events, None).await?;
    let old = text(&marked, "etag")?;
    let (status, _) = google.call(Method::PATCH, event, &[("sendUpdates", "none")], Some(old), Some(json!({ "location": "Spike A" }))).await?;
    passed &= check("update", status == 200, status);
    let (status, _) = google.call(Method::PATCH, event, &[("sendUpdates", "none")], Some(old), Some(json!({ "location": "Spike B" }))).await?;
    passed &= check("stale", status == 412, status);

    let (changed, sync_token) = google.changes(events, Some(&sync_token)).await?;
    passed &= check("sync", changed.len() == 1 && changed[0]["id"] == id, StatusCode::OK);

    google.call(Method::PATCH, event, &[("sendUpdates", "none")], None, Some(json!({ "visibility": "private" }))).await?;
    let (status, hidden) = google.call(Method::GET, event, &[], None, None).await?;
    passed &= check("private", hidden["visibility"] == "private", status);
    Ok((sync_token, passed))
}
