//! Calendars on a CalDAV server (RFC 4791) with changes since a marker (RFC 6578).
//! Nothing here is special to one provider; `Site` says where the servers of one are.

mod answer;
mod outside;

use std::collections::HashMap;
use std::fmt::Write;
use std::time::Duration;

use answer::Answer;
use outside::{Outside, is_outside};
use app::sync::{Credential, Fault, Found, Listing, Look, Offered, Place, Provider, Resource};
use domain::Text;
use reqwest::header::{CONTENT_TYPE, HeaderMap, IF_MATCH, IF_NONE_MATCH, LOCATION, RETRY_AFTER};
use url::Host;
use reqwest::{Client, Method, StatusCode, Url};

const LARGEST_ANSWER: usize = 64 * 1024 * 1024;
const LARGEST_EVENT: usize = 1 << 20;
/// Per calendar. Without a limit one server could fill the memory of this one.
const MOST_EVENTS: usize = 50_000;
const MOST_CALENDARS: usize = 200;
const HOPS: usize = 5;

/// Which servers belong to an account. The password never goes anywhere else, whatever an answer or a redirect says.
#[derive(Clone)]
pub struct Site {
    start: Url,
    /// Any host below this domain. Otherwise only the server of `start`.
    domain: Option<&'static str>,
}

impl Site {
    /// Users live on different servers there, and the first one tells which.
    pub fn icloud() -> Self {
        Self { start: Url::parse("https://caldav.icloud.com/").expect("a fixed address"), domain: Some("icloud.com") }
    }

    /// A server on this computer that takes the place of `self`, for development and tests.
    pub fn moved_to(self, address: &str) -> Option<Self> {
        let start = Url::parse(address).ok().filter(|url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))?;
        Some(Self { start, domain: None })
    }

    fn allows(&self, url: &Url) -> bool {
        match (self.domain, url.host_str()) {
            (Some(domain), Some(host)) => {
                let below = host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'));
                below && url.scheme() == "https" && url.port().is_none()
            }
            _ => url.origin() == self.start.origin(),
        }
    }
}

const NEXTCLOUD: &str = "nextcloud";
/// Any other server that speaks CalDAV.
const OTHER: &str = "caldav";

pub struct CalDav {
    icloud: Site,
    client: Client,
    /// For addresses that users enter. Never reaches anything inside the network of this server.
    outside: Client,
}

struct Request<'a> {
    method: &'static str,
    depth: Option<&'static str>,
    kind: &'static str,
    body: String,
    condition: Option<(reqwest::header::HeaderName, &'a str)>,
}

const FIND_USER: &str = r#"<propfind xmlns="DAV:"><prop><current-user-principal/></prop></propfind>"#;
const FIND_HOME: &str = r#"<propfind xmlns="DAV:"><prop><c:calendar-home-set xmlns:c="urn:ietf:params:xml:ns:caldav"/><c:calendar-user-address-set xmlns:c="urn:ietf:params:xml:ns:caldav"/></prop></propfind>"#;
const FIND_CALENDARS: &str = r#"<propfind xmlns="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/"><prop><resourcetype/><displayname/><sync-token/><current-user-privilege-set/><c:supported-calendar-component-set/><a:calendar-color/></prop></propfind>"#;

const FIND_VERSIONS: &str = r#"<propfind xmlns="DAV:"><prop><getetag/></prop></propfind>"#;

fn propfind(depth: &'static str, body: &str) -> Request<'static> {
    Request { method: "PROPFIND", depth: Some(depth), kind: "application/xml; charset=utf-8", body: body.to_owned(), condition: None }
}
fn report(depth: &'static str, body: String) -> Request<'static> {
    Request { method: "REPORT", ..Request { body, ..propfind(depth, "") } }
}

impl CalDav {
    /// If `icloud` is a server on this computer, users can enter its address too.
    pub fn new(icloud: Site) -> Result<Self, &'static str> {
        // Redirects are followed here, after a look at where they lead. A proxy would look up names by itself.
        let client = || Client::builder().user_agent("Calendar/0.1").redirect(reqwest::redirect::Policy::none()).no_proxy().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(30));
        let build = |client: reqwest::ClientBuilder| client.build().map_err(|_| "no connection possible");
        Ok(Self { icloud, client: build(client())?, outside: build(client().dns_resolver(Outside))? })
    }

    fn is_local(&self, url: &Url) -> bool {
        self.icloud.domain.is_none() && url.origin() == self.icloud.start.origin()
    }

    /// The address of a server someone runs, as a folder.
    fn address(&self, provider: &str, server: &str) -> Option<Url> {
        let server = if server.contains("://") { server.to_owned() } else { format!("https://{server}") };
        let mut url = Url::parse(&server).ok()?;
        let reachable = match url.host()? {
            Host::Domain(_) => true,
            Host::Ipv4(ip) => is_outside(ip.into()),
            Host::Ipv6(ip) => is_outside(ip.into()),
        };
        if !(self.is_local(&url) || (url.scheme() == "https" && reachable)) || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        url.set_query(None);
        url.set_fragment(None);
        let mut path = url.path();
        if provider == NEXTCLOUD {
            // People copy what the browser shows.
            for page in ["/remote.php", "/index.php", "/apps/", "/login", "/settings/", "/s/", "/f/"] {
                path = path.split(page).next().unwrap_or_default();
            }
        }
        let path = format!("{}/", path.trim_end_matches('/'));
        url.set_path(&path);
        (url.as_str().len() <= 300).then_some(url)
    }

    fn site(&self, credential: &Credential) -> Result<Site, Fault> {
        match credential.provider.as_str() {
            "icloud" => Ok(self.icloud.clone()),
            provider => self.address(provider, &credential.server).map(|start| Site { start, domain: None }).ok_or(Fault::Later(None)),
        }
    }

    /// Where to ask who the user is, the best first.
    fn starts(credential: &Credential, site: &Site) -> Vec<Url> {
        let at = |path: &str| site.start.join(path).ok();
        let known = at("/.well-known/caldav");
        let starts = match credential.provider.as_str() {
            NEXTCLOUD => [at("remote.php/dav/"), None],
            OTHER if site.start.path() == "/" => [known, at("")],
            OTHER => [at(""), known],
            _ => [at(""), None],
        };
        starts.into_iter().flatten().collect()
    }

    async fn find_user(&self, credential: &Credential) -> Result<Url, Fault> {
        let mut worst = Fault::Later(None);
        for start in Self::starts(credential, &self.site(credential)?) {
            match self.ask(credential, start, &propfind("0", FIND_USER)).await {
                Ok((_, answers)) => {
                    if let Some(user) = answers.into_iter().find_map(|answer| answer.user) {
                        return Ok(user);
                    }
                }
                Err(Fault::SignIn) => worst = Fault::SignIn,
                Err(_) => {}
            }
        }
        Err(worst)
    }

    /// For servers that cannot tell what changed.
    async fn list_all(&self, place: &Place, url: Url) -> Result<Listing, Fault> {
        let (_, answers) = self.ask(&place.credential, url, &propfind("1", FIND_VERSIONS)).await?;
        if answers.len() > MOST_EVENTS {
            return Err(Fault::Refused);
        }
        let items = answers.into_iter().filter(|answer| !answer.path.ends_with('/')).map(|answer| (answer.path, answer.etag));
        Ok(Listing { items: items.collect(), gone: vec![], marker: None, complete: true, known: vec![] })
    }

    async fn send(&self, credential: &Credential, mut url: Url, request: &Request<'_>) -> Result<(Url, StatusCode, HeaderMap, String), Fault> {
        const LATER: Fault = Fault::Later(None);
        let site = self.site(credential)?;
        let own = credential.provider != "icloud";
        let client = if own && !self.is_local(&site.start) { &self.outside } else { &self.client };
        let largest = if own { LARGEST_ANSWER / 4 } else { LARGEST_ANSWER };
        for _ in 0..HOPS {
            if !site.allows(&url) {
                return Err(LATER);
            }
            let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| Fault::Refused)?;
            let mut call = client.request(method, url.clone()).basic_auth(credential.account.expose(), Some(credential.password.expose()));
            if let Some(depth) = request.depth {
                call = call.header("depth", depth);
            }
            if let Some((name, value)) = &request.condition {
                call = call.header(name, *value);
            }
            if !request.body.is_empty() {
                call = call.header(CONTENT_TYPE, request.kind).body(request.body.clone());
            }
            let mut answer = call.send().await.map_err(|_| LATER)?;
            let status = answer.status();
            if matches!(status.as_u16(), 301 | 302 | 307 | 308) {
                let to = answer.headers().get(LOCATION).and_then(|to| to.to_str().ok()).ok_or(LATER)?;
                url = url.join(to).map_err(|_| LATER)?;
                continue;
            }
            match status.as_u16() {
                401 => return Err(Fault::SignIn),
                408 | 423 | 425 | 429 | 500 | 502..=506 | 508..=599 => {
                    let seconds = answer.headers().get(RETRY_AFTER).and_then(|after| after.to_str().ok()?.trim().parse().ok());
                    return Err(Fault::Later(seconds.map(Duration::from_secs)));
                }
                _ => {}
            }
            let (headers, mut body) = (answer.headers().clone(), vec![]);
            while let Some(part) = answer.chunk().await.map_err(|_| LATER)? {
                if body.len() + part.len() > largest {
                    return Err(LATER);
                }
                body.extend_from_slice(&part);
            }
            return Ok((url, status, headers, String::from_utf8_lossy(&body).into_owned()));
        }
        Err(LATER)
    }

    /// For requests that are answered with several states.
    async fn ask(&self, credential: &Credential, url: Url, request: &Request<'_>) -> Result<(Url, Vec<Answer>), Fault> {
        let (url, status, _, body) = self.send(credential, url, request).await?;
        match status.as_u16() {
            207 => answer::read(&body, &url).map(|answers| (url, answers)).ok_or(Fault::Refused),
            404 | 410 => Err(Fault::Missing),
            _ => Err(Fault::Refused),
        }
    }

    fn url(&self, place: &Place, path: &str) -> Result<Url, Fault> {
        Url::parse(&place.home).and_then(|home| home.join(path)).map_err(|_| Fault::Refused)
    }

    async fn write(&self, place: &Place, path: &str, request: Request<'_>) -> Result<(), Fault> {
        let (_, status, _, _) = self.send(&place.credential, self.url(place, path)?, &request).await?;
        match status.as_u16() {
            200..=299 => Ok(()),
            404 | 410 => Err(Fault::Missing),
            412 => Err(Fault::Changed),
            _ => Err(Fault::Refused),
        }
    }

    /// In the order of `paths`.
    async fn multiget(&self, place: &Place, calendar: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
        let mut body = String::from(r#"<c:calendar-multiget xmlns="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><prop><getetag/><c:calendar-data/></prop>"#);
        for path in paths {
            let _ = write!(body, "<href>{}</href>", escape(path));
        }
        body += "</c:calendar-multiget>";
        let (_, answers) = self.ask(&place.credential, self.url(place, calendar)?, &report("1", body)).await?;
        let mut found = HashMap::new();
        for answer in answers {
            found.entry(answer::plain(&answer.path)).or_insert(answer);
        }
        let found = paths.iter().map(|path| match found.remove(&answer::plain(path)) {
            Some(Answer { etag: Some(etag), data: Some(data), .. }) if data.len() <= LARGEST_EVENT => Look::Is(Resource { path: path.clone(), etag, raw: Text::from(data.as_str()) }),
            Some(Answer { status: Some(404 | 410), .. }) => Look::Gone,
            // One the answer leaves out must not count as deleted.
            _ => Look::Unclear,
        });
        Ok(found.collect())
    }
}

impl Provider for CalDav {
    fn login(&self, provider: &str, server: &str, account: &str) -> Option<(String, String)> {
        match provider {
            "icloud" => (server.is_empty() && account.contains('@')).then(|| (String::new(), account.to_lowercase())),
            // A colon would end the name.
            NEXTCLOUD | OTHER if !account.contains(':') => Some((self.address(provider, server)?.into(), account.to_owned())),
            _ => None,
        }
    }

    async fn find(&self, credential: &Credential, home: Option<&str>) -> Result<Found, Fault> {
        let mut addresses = None;
        let home = match home.and_then(|home| Url::parse(home).ok()) {
            Some(home) => home,
            None => {
                let first = |answers: Vec<Answer>, pick: fn(Answer) -> Option<Url>| answers.into_iter().find_map(pick).ok_or(Fault::Later(None));
                let (_, answers) = self.ask(credential, self.find_user(credential).await?, &propfind("0", FIND_HOME)).await?;
                addresses = Some(answers.iter().flat_map(|answer| answer.addresses.clone()).collect());
                first(answers, |answer| answer.home)?
            }
        };
        let (home, answers) = self.ask(credential, home, &propfind("1", FIND_CALENDARS)).await?;
        let complete = !answers.is_empty() && answers.iter().all(|answer| answer.typed);
        let mut calendars: Vec<_> = answers.into_iter().filter(|answer| answer.is_calendar).collect();
        let complete = complete && calendars.len() <= MOST_CALENDARS;
        calendars.truncate(MOST_CALENDARS);
        let calendars = calendars.into_iter().map(|answer| Offered {
            path: answer.path,
            name: answer.name.as_str().into(),
            color: answer.color,
            writable: answer.writable,
            shared: answer.shared,
            wanted: true,
            calls: true,
            marker: answer.marker,
        });
        Ok(Found { calendars: calendars.collect(), home: home.into(), addresses, complete })
    }

    async fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> Result<Listing, Fault> {
        let url = self.url(place, calendar)?;
        let mut listing = Listing { items: vec![], gone: vec![], marker: since.map(Into::into), complete: since.is_none(), known: vec![] };
        let mut size = 0;
        // Long lists come in parts.
        for _ in 0..1000 {
            let marker = escape(listing.marker.as_deref().unwrap_or_default());
            let body = format!(r#"<sync-collection xmlns="DAV:"><sync-token>{marker}</sync-token><sync-level>1</sync-level><prop><getetag/></prop></sync-collection>"#);
            let (url, status, _, body) = self.send(&place.credential, url.clone(), &report("0", body)).await?;
            match status.as_u16() {
                207 => {}
                400 | 403 | 409 | 410 | 412 if listing.marker.is_some() => return Err(Fault::Marker),
                404 => return Err(Fault::Missing),
                _ if since.is_none() && listing.marker.is_none() => return self.list_all(place, url).await,
                _ => return Err(Fault::Refused),
            }
            size += body.len();
            if size > LARGEST_ANSWER || listing.items.len() + listing.gone.len() > MOST_EVENTS {
                return Err(Fault::Refused);
            }
            let marker = answer::marker(&body);
            let mut more = false;
            for answer in answer::read(&body, &url).ok_or(Fault::Later(None))? {
                match answer {
                    Answer { status: Some(507), .. } => more = true,
                    Answer { status: Some(404 | 410), path, .. } => listing.gone.push(path),
                    // The calendar itself can be in the list.
                    Answer { path, .. } if path.ends_with('/') => {}
                    Answer { etag, path, .. } => listing.items.push((path, etag)),
                }
            }
            let stuck = marker.is_none() || marker == listing.marker;
            listing.marker = marker;
            if !more {
                return Ok(listing);
            }
            if stuck {
                break;
            }
        }
        Err(Fault::Later(None))
    }

    async fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
        match self.multiget(place, calendar, paths).await {
            // One of them can spoil the answer for all.
            Err(Fault::Refused) if paths.len() > 1 => {
                let mut found = vec![];
                for path in paths {
                    found.push(match self.multiget(place, calendar, std::slice::from_ref(path)).await {
                        Err(Fault::Refused) => Look::Unclear,
                        one => one?.pop().unwrap_or(Look::Unclear),
                    });
                }
                Ok(found)
            }
            Err(Fault::Refused) => Ok(paths.iter().map(|_| Look::Unclear).collect()),
            found => found,
        }
    }

    async fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
        let condition = etag.map_or((IF_NONE_MATCH, "*"), |etag| (IF_MATCH, etag));
        let request = Request { method: "PUT", depth: None, kind: "text/calendar; charset=utf-8", body: raw.to_owned(), condition: Some(condition) };
        self.write(place, path, request).await
    }

    async fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> Result<(), Fault> {
        let request = Request { method: "DELETE", depth: None, kind: "", body: String::new(), condition: etag.map(|etag| (IF_MATCH, etag)) };
        self.write(place, path, request).await
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_stays_with_the_provider() {
        let allows = |site: &Site, url: &str| site.allows(&Url::parse(url).unwrap());
        let icloud = Site::icloud();
        assert!(allows(&icloud, "https://caldav.icloud.com/") && allows(&icloud, "https://p42-caldav.icloud.com:443/1/calendars/"));
        for url in ["http://caldav.icloud.com/", "https://icloud.com.example.org/", "https://evilicloud.com/", "https://example.org/icloud.com", "https://caldav.icloud.com:8443/", "https://caldav.icloud.com@example.org/", "http://127.0.0.1/"] {
            assert!(!allows(&icloud, url), "{url}");
        }
        assert!(Site::icloud().moved_to("http://example.org/").is_none() && Site::icloud().moved_to("https://192.168.0.1/").is_none());
        let local = Site::icloud().moved_to("http://127.0.0.1:81/").unwrap();
        assert!(allows(&local, "http://127.0.0.1:81/x") && !allows(&local, "http://127.0.0.1:82/x") && !allows(&local, "https://caldav.icloud.com/"));
    }

    #[test]
    fn addresses_are_understood_however_they_are_written() {
        let caldav = CalDav::new(Site::icloud()).unwrap();
        let server = |provider, server| caldav.login(provider, server, "Kim").map(|(server, _)| server);
        for typed in ["cloud.example.org", "https://cloud.example.org", "https://cloud.example.org/index.php/apps/calendar/dayGridMonth/now", "https://cloud.example.org/remote.php/dav/", "https://cloud.example.org/login?a=b#c", "https://cloud.example.org/settings/user/security"] {
            assert_eq!(server(NEXTCLOUD, typed).as_deref(), Some("https://cloud.example.org/"), "{typed}");
        }
        assert_eq!(server(NEXTCLOUD, "example.org/cloud/apps/files").as_deref(), Some("https://example.org/cloud/"));
        assert_eq!(server(OTHER, "example.org:8443/dav.php").as_deref(), Some("https://example.org:8443/dav.php/"));
        for typed in ["", "http://cloud.example.org", "ftp://example.org", "https://kim:geheim@example.org", "https://127.0.0.1", "10.0.0.1", "https://[::1]/", "https://2130706433/", "http://127.0.0.1:81/"] {
            assert_eq!(server(NEXTCLOUD, typed), None, "{typed}");
        }
        assert_eq!(caldav.login(NEXTCLOUD, "example.org", "Kim:x"), None);
        assert_eq!(caldav.login("icloud", "", "Kim@Example.com"), Some((String::new(), "kim@example.com".into())));
        assert_eq!(caldav.login("icloud", "example.org", "kim@example.com"), None);
        assert_eq!(caldav.login("other", "example.org", "kim@example.com"), None);
    }
}
