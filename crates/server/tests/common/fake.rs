//! A small CalDAV server that behaves like iCloud where it matters, and fails on demand.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use tokio::sync::Notify;

pub struct Calendar {
    pub path: String,
    pub name: String,
    pub color: String,
    pub writable: bool,
    pub shared: bool,
    pub kind: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Fail {
    /// Answers with this status and does nothing.
    With(u16),
    /// Does it, but the answer gets lost.
    After,
}

#[derive(Default)]
pub struct Data {
    pub password: String,
    /// Like small servers that cannot tell what changed since a marker.
    pub simple: bool,
    pub calendars: Vec<Calendar>,
    /// Path to version and text.
    pub items: BTreeMap<String, (u64, String)>,
    history: Vec<String>,
    /// Markers before this one are no longer known.
    pub forgotten: usize,
    /// For the next request with this method.
    pub fail: Option<(&'static str, Fail)>,
    /// Entries per answer.
    pub page: usize,
    /// Resources that only ever answer with an error.
    pub broken: Vec<String>,
    /// A calendar whose properties cannot be read at the moment.
    pub unclear: Option<String>,
    /// Holds back the answer to the next PUT: tells that it is done, then waits.
    pub hold: Option<(Arc<Notify>, Arc<Notify>)>,
    pub requests: Vec<String>,
}

impl Data {
    pub fn put(&mut self, path: &str, raw: &str) {
        self.history.push(path.into());
        self.items.insert(path.into(), (self.history.len() as u64, raw.into()));
    }
    pub fn remove(&mut self, path: &str) {
        self.history.push(path.into());
        self.items.remove(path);
    }
    /// The only resource whose text contains this.
    pub fn with(&self, text: &str) -> (String, String) {
        let found: Vec<_> = self.items.iter().filter(|(_, (_, raw))| raw.contains(text)).collect();
        assert_eq!(found.len(), 1, "{text}");
        (found[0].0.clone(), found[0].1.1.clone())
    }
}

#[derive(Clone)]
pub struct Fake {
    data: Arc<Mutex<Data>>,
    pub url: String,
}

pub fn event(uid: &str, title: &str, more: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:{uid}\nDTSTART;TZID=Europe/Berlin:20261223T090000\nDTEND;TZID=Europe/Berlin:20261223T100000\nSUMMARY:{title}\n{more}X-KEEP:ja\nEND:VEVENT\nEND:VCALENDAR\n").replace('\n', "\r\n")
}

impl Fake {
    pub async fn start(port: u16) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let calendar = |path: &str, name: &str, color: &str, writable, shared, kind| Calendar { path: format!("/1/calendars/{path}/"), name: name.into(), color: color.into(), writable, shared, kind };
        let calendars = vec![
            calendar("home", "Privat", "#1BADF8FF", true, false, "VEVENT"),
            calendar("family", "Familie", "#CC73E1FF", true, true, "VEVENT"),
            calendar("school", "Schule", "#63DA38FF", false, true, "VEVENT"),
            calendar("tasks", "Erinnerungen", "#FF9500FF", true, false, "VTODO"),
        ];
        let data = Data { password: "abcd-efgh".into(), calendars, page: usize::MAX, ..Data::default() };
        let fake = Self { data: Arc::new(Mutex::new(data)), url };
        let router = Router::new().fallback(answer).with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        fake
    }
    pub fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap()
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

fn multi(inner: &str) -> Response {
    (StatusCode::from_u16(207).unwrap(), format!(r#"<?xml version="1.0"?><multistatus xmlns="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">{inner}</multistatus>"#)).into_response()
}

fn found(path: &str, props: &str) -> String {
    format!("<response><href>{path}</href><propstat><prop>{props}</prop><status>HTTP/1.1 200 OK</status></propstat></response>")
}

fn failed(path: &str) -> String {
    format!("<response><href>{path}</href><status>HTTP/1.1 500 Internal Server Error</status></response>")
}

async fn answer(State(fake): State<Fake>, request: Request) -> Response {
    let (method, path, headers) = (request.method().to_string(), request.uri().path().to_owned(), request.headers().clone());
    let body = String::from_utf8(to_bytes(request.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
    let (done, hold) = take(&fake, &method, &path, &headers, &body);
    if let Some((reached, go)) = hold {
        reached.notify_one();
        go.notified().await;
    }
    done
}

type Hold = Option<(Arc<Notify>, Arc<Notify>)>;

fn take(fake: &Fake, method: &str, path: &str, headers: &HeaderMap, body: &str) -> (Response, Hold) {
    let mut data = fake.data();
    data.requests.push(format!("{method} {path}"));
    let given = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let fits = |name| given == Some(&format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{name}:{}", data.password))));
    if !(fits("ich@example.com") || fits("Kim")) {
        return (StatusCode::UNAUTHORIZED.into_response(), None);
    }
    let fail = data.fail.filter(|(on, _)| *on == method).map(|(_, fail)| fail);
    if fail.is_some() {
        data.fail = None;
    }
    if let Some(Fail::With(status)) = fail {
        return (StatusCode::from_u16(status).unwrap().into_response(), None);
    }
    let done = act(&mut data, method, path, headers, body);
    let hold = if method == "PUT" { data.hold.take() } else { None };
    (if fail == Some(Fail::After) { StatusCode::BAD_GATEWAY.into_response() } else { done }, hold)
}

fn act(data: &mut Data, method: &str, path: &str, headers: &HeaderMap, body: &str) -> Response {
    let condition = |name| headers.get(name).and_then(|v: &axum::http::HeaderValue| v.to_str().ok()).map(str::to_owned);
    let etag = |version: u64| format!("\"v{version}\"");
    match method {
        "PROPFIND" if path == "/.well-known/caldav" => (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, "/")]).into_response(),
        "PROPFIND" if path == "/" || path == "/cloud/remote.php/dav/" => multi(&found(path, "<current-user-principal><href>/1/principal/</href></current-user-principal>")),
        "PROPFIND" if path == "/1/principal/" => multi(&found(path, "<c:calendar-home-set><href>/1/calendars/</href></c:calendar-home-set><c:calendar-user-address-set><href>mailto:Alias@example.com</href><href>/1/principal/</href></c:calendar-user-address-set>")),
        "PROPFIND" if path == "/1/calendars/" => {
            let marker = data.history.len();
            let list: String = data
                .calendars
                .iter()
                .map(|c| {
                    if data.unclear.as_ref() == Some(&c.path) {
                        return format!("<response><href>{}</href><propstat><prop><resourcetype/></prop><status>HTTP/1.1 500 Internal Server Error</status></propstat></response>", c.path);
                    }
                    let shared = if c.shared { r#"<shared xmlns="http://calendarserver.org/ns/"/>"# } else { "" };
                    let marker = if data.simple { String::new() } else { format!("<sync-token>t{marker}</sync-token>") };
                    let write = if c.writable { "<privilege><write/></privilege>" } else { "" };
                    found(
                        &c.path,
                        &format!(
                            r#"<resourcetype><collection/><c:calendar/>{shared}</resourcetype><displayname>{}</displayname>{marker}
                            <current-user-privilege-set><privilege><read/></privilege>{write}</current-user-privilege-set>
                            <c:supported-calendar-component-set><c:comp name="{}"/></c:supported-calendar-component-set>
                            <calendar-color xmlns="http://apple.com/ns/ical/">{}</calendar-color>"#,
                            c.name, c.kind, c.color
                        ),
                    )
                })
                .collect();
            multi(&format!("{}{list}", found(path, "<resourcetype><collection/></resourcetype>")))
        }
        "PROPFIND" if data.calendars.iter().any(|c| c.path == path) => {
            let items = data.items.iter().filter(|(p, _)| p.starts_with(path));
            let list: String = items.map(|(p, (version, _))| found(p, &format!("<getetag>{}</getetag>", etag(*version)))).collect();
            multi(&format!("{}{list}", found(path, "")))
        }
        "REPORT" if body.contains("sync-collection") && data.simple => StatusCode::NOT_IMPLEMENTED.into_response(),
        "REPORT" if body.contains("sync-collection") => {
            let since = body.split("<sync-token>").nth(1).and_then(|rest| rest.split('<').next()).unwrap_or_default();
            let from: usize = since.trim_start_matches('t').parse().unwrap_or(0);
            if !since.is_empty() && from < data.forgotten {
                return (StatusCode::FORBIDDEN, r#"<error xmlns="DAV:"><valid-sync-token/></error>"#).into_response();
            }
            let to = data.history.len().min(from.saturating_add(data.page));
            let mut paths: Vec<_> = data.history[from..to].iter().filter(|p| p.starts_with(path)).collect();
            paths.sort();
            paths.dedup();
            let list: String = paths
                .into_iter()
                .filter_map(|p| match data.items.get(p) {
                    Some(_) if data.broken.contains(p) => Some(failed(p)),
                    Some((version, _)) => Some(found(p, &format!("<getetag>{}</getetag>", etag(*version)))),
                    None if since.is_empty() => None,
                    None => Some(format!("<response><href>{p}</href><status>HTTP/1.1 404 Not Found</status></response>")),
                })
                .collect();
            let more = if to < data.history.len() { format!("<response><href>{path}</href><status>HTTP/1.1 507 Insufficient Storage</status></response>") } else { String::new() };
            multi(&format!("{list}{more}<sync-token>t{to}</sync-token>"))
        }
        "REPORT" => {
            let paths = body.split("<href>").skip(1).filter_map(|rest| rest.split('<').next());
            let list: String = paths
                .map(|p| match data.items.get(p) {
                    Some(_) if data.broken.iter().any(|broken| broken == p) => failed(p),
                    Some((version, raw)) => found(p, &format!("<getetag>{}</getetag><c:calendar-data>{}</c:calendar-data>", etag(*version), escape(raw))),
                    None => format!("<response><href>{p}</href><status>HTTP/1.1 404 Not Found</status></response>"),
                })
                .collect();
            multi(&list)
        }
        "PUT" | "DELETE" => {
            let current = data.items.get(path).map(|(version, _)| etag(*version));
            if condition("if-none-match").is_some() && current.is_some() || condition("if-match").is_some_and(|wanted| current.as_ref() != Some(&wanted)) {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            if method == "DELETE" {
                if current.is_none() {
                    return StatusCode::NOT_FOUND.into_response();
                }
                data.remove(path);
                return StatusCode::NO_CONTENT.into_response();
            }
            if !data.calendars.iter().any(|c| c.writable && path.starts_with(&c.path)) {
                return StatusCode::FORBIDDEN.into_response();
            }
            data.put(path, body);
            StatusCode::CREATED.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
