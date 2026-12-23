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

    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    let event = user.event("GEHEIM");
    user.change(json!({ "events": { "upsert": [event] } })).await;
    user.change(json!({ "events": { "upsert": [event] } })).await;
    let mut broken = user.event("GEHEIM");
    broken["when"] = json!("GEHEIM");
    user.change(json!({ "events": { "upsert": [broken] } })).await;

    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("/api/workspaces/{workspace}/changes"), "nothing was captured");
    let leak = log.lines().find(|line| line.contains("GEHEIM")).map(|line| line.chars().take(400).collect::<String>());
    assert_eq!(leak, None, "content in log");
    assert!(!log.contains(&a), "token in log");
}
