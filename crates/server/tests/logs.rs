//! Alone in its process, because log subscribers of parallel tests disturb each other.
mod common;
use std::io::Write;
use std::sync::{Arc, Mutex};

use common::*;
use serde_json::json;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);
impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn logs_show_neither_content_nor_tokens() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || writer.clone()).finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let fake = fake::Fake::start(0).await;
    fake.data().password = "GEHEIM".into();
    fake.data().put("/1/calendars/home/GEHEIM.ics", &fake::event("GEHEIM", "GEHEIM", ""));
    fake.data().put("/1/calendars/home/x.ics", "GEHEIM");
    let a = uuid::Uuid::new_v4().to_string();
    let identity = server::DevIdentity::new([(a.clone(), a.clone())]);
    let store = store_pg::PgStore::connect(&database(), master()).await.unwrap();
    let service = Arc::new(app::Service::new(identity, store, caldav::CalDav::new(caldav::Site::icloud().moved_to(&fake.url).unwrap()).unwrap()));
    let api = server::router(service.clone());
    let user = User::open(&api, &a).await;
    let event = user.event("GEHEIM");
    user.change(json!({ "events": { "upsert": [event] } })).await;
    user.change(json!({ "events": { "upsert": [event] } })).await;
    let mut broken = user.event("GEHEIM");
    broken["when"] = json!("GEHEIM");
    user.change(json!({ "events": { "upsert": [broken] } })).await;

    let path = format!("/api/workspaces/{}/connections", user.workspace);
    for password in ["GEHEIM", "GEHEIMER"] {
        send(&api, Some(&a), "POST", &path, Some(json!({ "provider": "icloud", "account": "ich@example.com", "password": password, "tz": "UTC" }))).await;
        send(&api, Some(&a), "POST", &path, Some(json!({ "provider": "icloud", "account": "ich@example.com", "password": [password] }))).await;
    }
    service.sync_due().await.unwrap();
    assert!(user.snapshot().await["events"].as_array().unwrap().len() > 1);

    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("/api/workspaces/{workspace}/changes"), "nothing was captured");
    let leak = log.lines().find(|line| line.contains("GEHEIM")).map(|line| line.chars().take(400).collect::<String>());
    assert_eq!(leak, None, "content in log");
    assert!(!log.contains(&a), "token in log");
    assert!(!log.contains("ich@example.com") && !log.contains("aWNoQGV4YW1wbGUuY29t"), "account in log");
}
