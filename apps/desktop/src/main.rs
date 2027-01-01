mod account;
mod export;
mod schedule;
mod settings;
mod shown;
mod update;

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};

use account::Auth;
use oauth::{Secret, TokenError};
use schedule::{Reminder, Schedule};
use shown::Shown;

/// Forwards requests to the server and adds the token, so the web view never sees it.
struct Server {
    client: Client,
    url: String,
    /// Counts the calls of `watch`; only the latest one goes on.
    watching: AtomicU64,
}

#[derive(Serialize)]
struct Reply {
    status: u16,
    body: String,
}

#[tauri::command]
async fn api(server: State<'_, Server>, auth: State<'_, Auth>, method: String, path: String, body: Option<String>) -> Result<Reply, String> {
    if !path.starts_with("/api/") {
        return Err("not an API path".into());
    }
    let method = Method::from_bytes(method.as_bytes()).map_err(|_| "unknown method")?;
    let mut request = server.client.request(method, format!("{}{path}", server.url));
    if let Some(body) = body {
        request = request.header("content-type", "application/json").body(body);
    }
    let Some(response) = authorized(&auth, request).await? else { return Ok(signed_out()) };
    let status = response.status().as_u16();
    let body = response.text().await.map_err(|_| "connection lost")?;
    Ok(Reply { status, body })
}

/// Written like an answer of our server, because the interface takes anything else for one of a proxy.
fn signed_out() -> Reply {
    Reply { status: 401, body: r#"{"error":"unauthenticated"}"#.into() }
}

/// Sends with the current token and once more with a new one if the server refuses it. `None` means signed out.
async fn authorized(auth: &Auth, request: RequestBuilder) -> Result<Option<Response>, String> {
    // The error of reqwest names the address, which contains the workspace.
    let send = |token: &Secret| {
        let request = request.try_clone().map(|request| request.bearer_auth(token.expose()));
        async { request.ok_or("not repeatable")?.send().await.map_err(|_| "server not reachable".to_owned()) }
    };
    let token = match auth.token().await {
        Ok(token) => token,
        Err(TokenError::SignedOut) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let response = send(&token).await?;
    if response.status().as_u16() != 401 {
        return Ok(Some(response));
    }
    match auth.token_after(&token).await {
        Ok(token) => send(&token).await.map(Some),
        Err(TokenError::SignedOut) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Emits "live" with the data of every message the server sends, first an empty one. Returns when the connection ends.
#[tauri::command]
async fn watch(app: AppHandle, server: State<'_, Server>, auth: State<'_, Auth>, path: String) -> Result<(), String> {
    if !path.starts_with("/api/") {
        return Err("not an API path".into());
    }
    let turn = server.watching.fetch_add(1, Ordering::Relaxed) + 1;
    let request = server.client.get(format!("{}{path}", server.url)).timeout(Duration::from_secs(3600));
    let mut response = authorized(&auth, request).await?.ok_or("signed out")?;
    if response.status().as_u16() != 200 {
        return Err(if response.status().as_u16() == 401 { "signed out" } else { "refused" }.into());
    }
    let _ = app.emit("live", "");
    let mut text = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|_| "connection lost")? {
        if server.watching.load(Ordering::Relaxed) != turn {
            break;
        }
        text.extend_from_slice(&part);
        while let Some(end) = text.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = text.drain(..=end).collect();
            // The read timeout already watches over the signs of life.
            if let Some(data) = line.strip_prefix(b"data: ").filter(|data| !data.starts_with(b"ping")) {
                let _ = app.emit("live", String::from_utf8_lossy(data).trim());
            }
        }
    }
    Ok(())
}

/// Words the user interface provides, so all texts live in one place.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    title: String,
    open: String,
    quit: String,
    still_running: String,
}

/// Whether closing the window keeps the app running, so it can remind.
struct Background {
    on: AtomicBool,
    explained: AtomicBool,
}

#[tauri::command]
fn plan(schedule: State<'_, Arc<Schedule>>, reminders: Vec<Reminder>) {
    schedule.plan(reminders);
}

#[tauri::command]
fn background(state: State<'_, Background>, on: bool) {
    state.on.store(on, Ordering::Relaxed);
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Opens a video call in the browser. Nothing else can be opened.
#[tauri::command]
fn join(url: String) -> Result<(), String> {
    let known = domain::meeting(&url.as_str().into(), &"".into()).filter(|found| found.url == url).ok_or("not a meeting")?;
    browse(&known.url)
}

/// Shows a place on a map in the browser. The address is built here, so nothing else can be opened.
#[tauri::command]
fn show_on_map(place: String) -> Result<(), String> {
    browse(&map_of(&place))
}

/// Opens the page where people make a password for the app.
#[tauri::command]
fn open_apple() -> Result<(), String> {
    browse("https://account.apple.com")
}

/// Opens the privacy policy of the server, which only the server knows.
#[tauri::command]
fn open_policy(url: String) -> Result<(), String> {
    browse(is_page(&url).then_some(&url).ok_or("not a page")?)
}

/// Never a file, a program or an option of the command that opens it.
fn is_page(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphanumeric())) && url.bytes().all(|b| b.is_ascii_graphic())
}

/// Opens the page of the website where an account at this provider is connected.
#[tauri::command]
fn connect_calendar(provider: String) -> Result<(), String> {
    if provider.is_empty() || !provider.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("unknown".into());
    }
    browse(&format!("{}/settings/integrations/{provider}", settings::setting("CALENDAR_SERVER")?.trim_end_matches('/')))
}

/// Opens the page of the website where a plan is paid for.
#[tauri::command]
fn open_plan(team: Option<String>) -> Result<(), String> {
    if team.as_ref().is_some_and(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return Err("unknown".into());
    }
    let site = settings::setting("CALENDAR_SERVER")?;
    let path = team.map_or_else(|| "settings/plan".to_owned(), |team| format!("bookings/team/{team}/plan"));
    browse(&format!("{}/{path}", site.trim_end_matches('/')))
}

fn map_of(place: &str) -> String {
    let query: String = place.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    format!("https://www.openstreetmap.org/search?query={query}")
}

fn browse(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
    let mut child = std::process::Command::new(opener).arg(url).spawn().map_err(|_| "no browser")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The tray is the way back to a hidden window. Its words come from the user interface.
#[tauri::command]
fn tray(app: AppHandle, words: Words) -> Result<(), String> {
    if app.tray_by_id("main").is_some() {
        return Ok(());
    }
    let build = || -> tauri::Result<()> {
        let open = MenuItem::with_id(&app, "open", &words.open, true, None::<&str>)?;
        let quit = MenuItem::with_id(&app, "quit", &words.quit, true, None::<&str>)?;
        let icon = app.default_window_icon().cloned().ok_or(tauri::Error::WindowNotFound)?;
        TrayIconBuilder::with_id("main")
            .icon(icon)
            .tooltip(&words.title)
            .menu(&Menu::with_items(&app, &[&open, &quit])?)
            .on_menu_event(|app, event| match event.id.as_ref() {
                "open" => reveal(app),
                "quit" => app.exit(0),
                _ => {}
            })
            .build(&app)?;
        Ok(())
    };
    build().map_err(|_| "no tray")?;
    app.manage(words);
    Ok(())
}

fn reveal(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The notification server of Linux reads the text as markup.
fn plain(text: &str) -> String {
    if cfg!(target_os = "macos") {
        return text.into();
    }
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

type Notices = Mutex<Shown<Arc<notify_rust::NotificationHandle>>>;

/// Shows it and waits until someone acts on it or it is gone.
#[cfg(target_os = "linux")]
fn show(app: &AppHandle, notification: &notify_rust::Notification, until: i64, act: impl FnOnce(&str)) {
    use notify_rust::NotificationResponse::{Action, Default};
    let notices = app.state::<Notices>();
    let (id, handle) = {
        // Held while sending, so the connection of an earlier one cannot close in between.
        let mut shown = notices.lock().unwrap();
        let Ok(handle) = notification.show().map(Arc::new) else { return eprintln!("notification could not be shown") };
        (shown.add(until, handle.clone()), handle)
    };
    tauri::async_runtime::block_on(handle.wait_for_action_async(|response| match response {
        Default => act("default"),
        Action(action) => act(action),
        _ => {}
    }));
    notices.lock().unwrap().gone(id);
}

/// macOS does not count notifications on the icon, and its interface here cannot take them back.
#[cfg(not(target_os = "linux"))]
fn show(_: &AppHandle, notification: &notify_rust::Notification, _: i64, act: impl FnOnce(&str)) {
    let Ok(handle) = notification.show() else { return eprintln!("notification could not be shown") };
    handle.wait_for_action(act);
}

/// Takes back what is past, or everything without a time. Ubuntu shows the number of those left on the icon.
#[cfg(target_os = "linux")]
fn tidy(app: &AppHandle, now: Option<i64>) {
    let notices = app.state::<Notices>();
    let mut shown = notices.lock().unwrap();
    let close = |handle: &Arc<notify_rust::NotificationHandle>| tauri::async_runtime::block_on(handle.close_async());
    match now {
        Some(now) => shown.close_past(now, close),
        None => shown.close_all(close),
    }
}

#[cfg(not(target_os = "linux"))]
fn tidy(_: &AppHandle, _: Option<i64>) {}

fn notify(app: &AppHandle, reminder: Reminder) {
    let app = app.clone();
    // Waiting for a click blocks until the notification is gone.
    std::thread::spawn(move || {
        let mut notification = notify_rust::Notification::new();
        notification.appname("Trinday").icon(settings::ICON).summary(&reminder.title).body(&plain(&reminder.body));
        // macOS reports a click by itself and would show this as a button without a word.
        if cfg!(not(target_os = "macos")) {
            notification.action("default", "");
        }
        if let Some(call) = &reminder.join {
            notification.action("join", &call.label);
        }
        show(&app, &notification, reminder.until(), |action| match action {
            "join" => drop(reminder.join.map(|call| join(call.url))),
            "default" => {
                reveal(&app);
                let _ = app.emit("show-event", reminder.key);
            }
            _ => {}
        });
    });
}

fn main() {
    let auth = Auth::from_env().unwrap_or_else(|why| panic!("{why}"));
    let url = settings::setting("CALENDAR_SERVER").unwrap_or_else(|_| "http://127.0.0.1:4870".into());
    assert!(oauth::is_safe(&url), "CALENDAR_SERVER needs https");
    let server = Server {
        client: Client::builder()
            .timeout(Duration::from_secs(15))
            // The server sends a sign of life every 20 seconds while the app watches for changes.
            .read_timeout(Duration::from_secs(50))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("failed to set up the connection"),
        url,
        watching: AtomicU64::new(0),
    };
    let mut builder = tauri::Builder::default();
    if update::ON {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        // Two instances would overwrite each other's waiting changes.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| reveal(app)))
        .manage(server)
        .manage(Notices::default())
        .manage(auth)
        .manage(export::Latest::default())
        .manage(update::Ready::default())
        .invoke_handler(tauri::generate_handler![
            account::account, account::cancel_sign_in, account::picture, account::sign_in, account::sign_out,
            api, background, connect_calendar, export::export, export::show_export, join, open_apple, open_plan, open_policy, plan, quit, show_on_map, tray, update::fetch_update, update::install_update,
            update::updates, watch
        ])
        .manage(Background { on: AtomicBool::new(false), explained: AtomicBool::new(false) })
        .setup(|app| {
            // Otherwise macOS shows our notifications as those of the Finder.
            #[cfg(target_os = "macos")]
            let _ = notify_rust::set_application(&app.config().identifier);
            let schedule = Arc::new(Schedule::new(app.path().app_data_dir()?.join("reminded")));
            app.manage(schedule.clone());
            let app = app.handle().clone();
            std::thread::spawn(move || schedule.run(|reminder| notify(&app, reminder), |now| tidy(&app, Some(now))));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Whoever looks at the calendar has seen what comes next.
            if let WindowEvent::Focused(true) = event {
                let app = window.app_handle().clone();
                std::thread::spawn(move || tidy(&app, None));
            }
            let WindowEvent::CloseRequested { api, .. } = event else { return };
            let state = window.state::<Background>();
            // Without a tray there would be no way back.
            let Some(words) = window.try_state::<Words>().filter(|_| state.on.load(Ordering::Relaxed)) else { return };
            api.prevent_close();
            let _ = window.hide();
            if !state.explained.swap(true, Ordering::Relaxed) {
                let mut notification = notify_rust::Notification::new();
                notification.appname("Trinday").icon(settings::ICON).summary(&words.title).body(&words.still_running);
                // It explains a moment, so it does not stay in the list.
                #[cfg(target_os = "linux")]
                notification.hint(notify_rust::Hint::Transient(true));
                let app = window.app_handle().clone();
                std::thread::spawn(move || show(&app, &notification, schedule::now() + 60_000, |_| {}));
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start")
        .run(|app, event| match event {
            RunEvent::Exit => app.state::<Arc<Schedule>>().close(),
            // A click on the icon in the Dock.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { has_visible_windows: false, .. } => reveal(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_place_cannot_leave_the_search() {
        assert_eq!(super::map_of("Zoo 1&x=#/ü"), "https://www.openstreetmap.org/search?query=Zoo%201%26x%3D%23%2F%C3%BC");
    }

    #[test]
    fn only_a_page_opens_as_a_policy() {
        assert!(super::is_page("https://example.com/privacy/"));
        for other in ["http://example.com", "file:///etc/passwd", "--help", "https://", "https:///x", "https://-x", "https://example.com/ x"] {
            assert!(!super::is_page(other), "{other}");
        }
    }
}
