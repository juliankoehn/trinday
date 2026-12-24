use std::fmt;

use serde::{Deserialize, Serialize};

use crate::event::Text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Service {
    Meet,
    Teams,
    Zoom,
    Jitsi,
}

/// A video call that the provider of the calendar still has to make. Its link becomes the place of the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Call {
    Meet,
    Teams,
}
impl Call {
    pub fn name(self) -> &'static str {
        match self {
            Self::Meet => "meet",
            Self::Teams => "teams",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        [Self::Meet, Self::Teams].into_iter().find(|call| call.name() == name)
    }
}

/// A video call named in an event. The address lets anyone in, so `Debug` hides it.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Meeting {
    pub service: Service,
    pub url: String,
}
impl fmt::Debug for Meeting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} [redacted]", self.service)
    }
}

/// The first video call in the location, else in the notes.
pub fn meeting(location: &Text, notes: &Text) -> Option<Meeting> {
    [location, notes].into_iter().find_map(|text| find(text.expose()))
}

fn find(text: &str) -> Option<Meeting> {
    // ASCII only, so every position fits the original text too.
    let lower = text.to_ascii_lowercase();
    lower.match_indices("https://").find_map(|(at, scheme)| {
        let rest = &text[at + scheme.len()..];
        let end = rest.find(|c: char| c.is_whitespace() || c.is_control() || "<>\"'`\\".contains(c)).unwrap_or(rest.len());
        read(rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']))
    })
}

/// `address` comes without its scheme. A user name, a port or an unknown host is refused.
fn read(address: &str) -> Option<Meeting> {
    let (host, path) = address.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| path.len() > prefix.len() && path.starts_with(prefix));
    let service = match host.as_str() {
        "meet.google.com" if starts(&[""]) => Service::Meet,
        "teams.microsoft.com" | "teams.live.com" if starts(&["l/meetup-join/", "meet/"]) => Service::Teams,
        "meet.jit.si" if starts(&[""]) => Service::Jitsi,
        "zoom.us" if starts(&["j/", "my/", "s/", "w/"]) => Service::Zoom,
        _ if host.strip_suffix(".zoom.us").is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)))
            && starts(&["j/", "my/", "s/", "w/"]) => Service::Zoom,
        _ => return None,
    };
    Some(Meeting { service, url: format!("https://{host}/{path}") })
}
