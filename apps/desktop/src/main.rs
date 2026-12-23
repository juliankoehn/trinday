use std::time::Duration;

use reqwest::{Client, Method};
use serde::Serialize;
use tauri::{Manager, State};

/// Forwards requests to the server and adds the token, so the web view never sees it.
struct Server {
    client: Client,
    url: String,
    token: String,
}

#[derive(Serialize)]
struct Reply {
    status: u16,
    body: String,
}

#[tauri::command]
async fn api(server: State<'_, Server>, method: String, path: String, body: Option<String>) -> Result<Reply, String> {
    if !path.starts_with("/api/") {
        return Err("not an API path".into());
    }
    let method = Method::from_bytes(method.as_bytes()).map_err(|_| "unknown method")?;
    let mut request = server
        .client
        .request(method, format!("{}{path}", server.url))
        .bearer_auth(&server.token);
    if let Some(body) = body {
        request = request.header("content-type", "application/json").body(body);
    }
    // The error of reqwest names the address, which contains the workspace.
    let response = request.send().await.map_err(|_| "server not reachable")?;
    let status = response.status().as_u16();
    let body = response.text().await.map_err(|_| "connection lost")?;
    Ok(Reply { status, body })
}

fn main() {
    let server = Server {
        client: Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("failed to set up the connection"),
        url: std::env::var("CALENDAR_SERVER").unwrap_or_else(|_| "http://127.0.0.1:4870".into()),
        token: std::env::var("CALENDAR_DEV_TOKEN").expect("CALENDAR_DEV_TOKEN is not set, start with scripts/dev"),
    };
    tauri::Builder::default()
        // Two instances would overwrite each other's waiting changes.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .manage(server)
        .invoke_handler(tauri::generate_handler![api])
        .run(tauri::generate_context!())
        .expect("failed to start");
}
