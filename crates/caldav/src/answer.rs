//! Reads multi-status answers. The prefixes of namespaces differ between servers, so only the names behind them count.

use reqwest::Url;
use roxmltree::{Document, Node, ParsingOptions};

const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const CALENDAR_SERVER: &str = "http://calendarserver.org/ns/";
const APPLE: &str = "http://apple.com/ns/ical/";

#[derive(Default)]
pub struct Answer {
    pub path: String,
    /// Set when the resource as a whole has one.
    pub status: Option<u16>,
    pub etag: Option<String>,
    pub data: Option<String>,
    pub user: Option<Url>,
    pub home: Option<Url>,
    pub addresses: Vec<String>,
    /// Said what kind of thing it is.
    pub typed: bool,
    /// Holds events; lists of reminders look alike but do not.
    pub is_calendar: bool,
    pub name: String,
    pub color: Option<String>,
    pub writable: bool,
    pub shared: bool,
    pub marker: Option<String>,
}

/// `url` is where the answer comes from.
pub fn read(body: &str, url: &Url) -> Option<Vec<Answer>> {
    let body = legal(body);
    let document = parse(&body)?;
    let root = document.root_element();
    if !root.has_tag_name((DAV, "multistatus")) {
        return None;
    }
    Some(root.children().filter(|node| node.has_tag_name((DAV, "response"))).filter_map(|node| response(node, url)).collect())
}

pub fn marker(body: &str) -> Option<String> {
    let body = legal(body);
    let document = parse(&body)?;
    text(child(document.root_element(), DAV, "sync-token")?)
}

fn parse(body: &str) -> Option<Document<'_>> {
    // Tiny elements take much more memory than text.
    Document::parse_with_options(body, ParsingOptions { nodes_limit: 1_000_000, ..ParsingOptions::default() }).ok()
}

/// Without the control characters that events can contain but XML cannot.
fn legal(body: &str) -> String {
    body.chars().filter(|c| !matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')).collect()
}

/// The same for all ways a server may encode a path.
pub fn plain(path: &str) -> Vec<u8> {
    let (bytes, mut out, mut at) = (path.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| path.get(at + 1..at + 3)).flatten().and_then(|two| u8::from_str_radix(two, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    out
}

fn child<'a, 'i>(node: Node<'a, 'i>, space: &str, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|node| node.tag_name().name() == name && node.tag_name().namespace() == Some(space))
}

fn text(node: Node) -> Option<String> {
    let text: String = node.descendants().filter(Node::is_text).filter_map(|node| node.text()).collect();
    (!text.trim().is_empty()).then_some(text)
}

/// From a line like `HTTP/1.1 404 Not Found`.
fn status(node: Node) -> Option<u16> {
    text(child(node, DAV, "status")?)?.split_whitespace().nth(1)?.parse().ok()
}

/// In lower case, without the kind of address, the preferred one first.
fn addresses(set: Node) -> Vec<String> {
    let mut found: Vec<_> = set.children().filter(|node| node.has_tag_name((DAV, "href"))).collect();
    found.sort_by_key(|node| node.attribute("preferred") != Some("1"));
    let plain = |node: Node| {
        let address = text(node)?.trim().to_lowercase();
        Some(address.strip_prefix("mailto:").unwrap_or(&address).to_owned()).filter(|address| !address.is_empty())
    };
    found.into_iter().filter_map(plain).collect()
}

fn response(node: Node, url: &Url) -> Option<Answer> {
    let link = |node: Node| url.join(text(child(node, DAV, "href")?)?.trim()).ok();
    let mut answer = Answer { path: link(node)?.path().to_owned(), status: status(node), writable: true, ..Answer::default() };
    for found in node.children().filter(|node| node.has_tag_name((DAV, "propstat"))) {
        if status(found) != Some(200) {
            continue;
        }
        for property in child(found, DAV, "prop").into_iter().flat_map(|prop| prop.children()).filter(Node::is_element) {
            let has = |space, name| child(property, space, name).is_some();
            match (property.tag_name().namespace(), property.tag_name().name()) {
                (Some(DAV), "getetag") => answer.etag = text(property).map(|etag| etag.trim().to_owned()),
                (Some(CALDAV), "calendar-data") => answer.data = text(property),
                (Some(DAV), "current-user-principal") => answer.user = link(property),
                (Some(CALDAV), "calendar-home-set") => answer.home = link(property),
                (Some(CALDAV), "calendar-user-address-set") => answer.addresses = addresses(property),
                (Some(DAV), "displayname") => answer.name = text(property).unwrap_or_default(),
                (Some(DAV), "sync-token") => answer.marker = text(property),
                (Some(APPLE), "calendar-color") => answer.color = text(property).map(|color| color.trim().to_owned()),
                (Some(DAV), "resourcetype") => {
                    answer.typed = true;
                    answer.is_calendar = has(CALDAV, "calendar");
                    answer.shared = has(CALENDAR_SERVER, "shared") || has(CALENDAR_SERVER, "shared-owner");
                }
                (Some(DAV), "current-user-privilege-set") => {
                    let granted = |name| property.descendants().any(|node| node.has_tag_name((DAV, name)));
                    answer.writable = granted("all") || granted("write") || granted("write-content");
                }
                _ => {}
            }
        }
        let kinds = found.descendants().find(|node| node.has_tag_name((CALDAV, "supported-calendar-component-set")));
        if let Some(kinds) = kinds {
            let events = kinds.children().any(|kind| kind.attribute("name").is_some_and(|name| name.eq_ignore_ascii_case("VEVENT")));
            answer.is_calendar &= events || !kinds.children().any(|kind| kind.is_element());
        }
    }
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> Url {
        Url::parse("https://p42-caldav.icloud.com/1/calendars/").unwrap()
    }

    #[test]
    fn reads_calendars_with_any_prefixes() {
        let body = r#"<?xml version="1.0" encoding="UTF-8"?><multistatus xmlns="DAV:">
          <response><href>/1/calendars/</href><propstat><prop><resourcetype><collection/></resourcetype></prop><status>HTTP/1.1 200 OK</status></propstat></response>
          <response><href>/1/calendars/home/</href><propstat><prop>
            <resourcetype><collection/><calendar xmlns="urn:ietf:params:xml:ns:caldav"/><shared-owner xmlns="http://calendarserver.org/ns/"/></resourcetype>
            <displayname>Familie &amp; Co</displayname><sync-token>t1</sync-token>
            <current-user-privilege-set><privilege><read/></privilege><privilege><write/></privilege></current-user-privilege-set>
            <supported-calendar-component-set xmlns="urn:ietf:params:xml:ns:caldav"><comp name="VEVENT"/></supported-calendar-component-set>
            <calendar-color xmlns="http://apple.com/ns/ical/" symbolic-color="blue">#1BADF8FF</calendar-color></prop><status>HTTP/1.1 200 OK</status></propstat></response>
          <response><href>/1/calendars/ro/</href><propstat><prop>
            <resourcetype><C:calendar xmlns:C="urn:ietf:params:xml:ns:caldav"/></resourcetype>
            <current-user-privilege-set><privilege><read/></privilege></current-user-privilege-set></prop><status>HTTP/1.1 200 OK</status></propstat>
            <propstat><prop><displayname/></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>
          <response><href>/1/calendars/tasks/</href><propstat><prop>
            <resourcetype><C:calendar xmlns:C="urn:ietf:params:xml:ns:caldav"/></resourcetype>
            <C:supported-calendar-component-set xmlns:C="urn:ietf:params:xml:ns:caldav"><C:comp name="VTODO"/></C:supported-calendar-component-set></prop><status>HTTP/1.1 200 OK</status></propstat></response>
        </multistatus>"#;
        let answers = read(body, &at()).unwrap();
        let seen: Vec<_> = answers.iter().map(|a| (a.path.as_str(), a.is_calendar, a.writable, a.shared, a.name.as_str())).collect();
        assert_eq!(seen, [
            ("/1/calendars/", false, true, false, ""),
            ("/1/calendars/home/", true, true, true, "Familie & Co"),
            ("/1/calendars/ro/", true, false, false, ""),
            ("/1/calendars/tasks/", false, true, false, ""),
        ]);
        assert_eq!((answers[1].marker.as_deref(), answers[1].color.as_deref()), (Some("t1"), Some("#1BADF8FF")));
    }

    #[test]
    fn reads_the_addresses_of_the_user() {
        let body = r#"<multistatus xmlns="DAV:"><response><href>/1/principal/</href><propstat><prop><C:calendar-user-address-set xmlns:C="urn:ietf:params:xml:ns:caldav">
            <href>/1/principal/</href><href>mailto:Ich@me.com</href><href preferred="1">MAILTO:ich@example.com</href></C:calendar-user-address-set></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#;
        assert_eq!(read(body, &at()).unwrap()[0].addresses, ["ich@example.com", "/1/principal/", "ich@me.com"]);
    }

    #[test]
    fn reads_what_changed_and_what_is_gone() {
        let body = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/1/calendars/home/a%40b.ics</d:href><d:propstat><d:prop><d:getetag>"x"</d:getetag><c:calendar-data><![CDATA[BEGIN:VCALENDAR
A&B]]></c:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
          <d:response><d:href>https://p42-caldav.icloud.com:443/1/calendars/home/c.ics</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>
          <d:sync-token>next</d:sync-token></d:multistatus>"#;
        let answers = read(body, &at()).unwrap();
        assert!(plain(&answers[0].path) == plain("/1/calendars/home/a@b.ics") && plain("/a%2") != plain("/a"));
        assert_eq!((answers[0].etag.as_deref(), answers[0].data.as_deref()), (Some("\"x\""), Some("BEGIN:VCALENDAR\nA&B")));
        assert_eq!((answers[1].path.as_str(), answers[1].status), ("/1/calendars/home/c.ics", Some(404)));
        assert_eq!(marker(body).as_deref(), Some("next"));
        assert_eq!(marker(&body.replace("next", "ne\u{b}xt")).as_deref(), Some("next"));
        assert!(read("<html/>", &at()).is_none() && read("", &at()).is_none());
    }
}
