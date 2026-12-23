mod common;
use common::*;
use domain::{Service, expand, meeting};

fn found(text: &str) -> Option<(Service, String)> {
    meeting(&text.into(), &"".into()).map(|m| (m.service, m.url))
}

#[test]
fn links_of_known_services_are_found_in_running_text() {
    for (text, service, url) in [
        ("Join https://meet.google.com/abc-defg-hij?authuser=0.", Service::Meet, "https://meet.google.com/abc-defg-hij?authuser=0"),
        ("<https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d>", Service::Teams, "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d"),
        ("https://teams.live.com/meet/9123?p=x", Service::Teams, "https://teams.live.com/meet/9123?p=x"),
        ("(https://us02web.zoom.us/j/8123?pwd=a.1)", Service::Zoom, "https://us02web.zoom.us/j/8123?pwd=a.1"),
        ("HTTPS://Meet.Jit.si/OurRoom", Service::Jitsi, "https://meet.jit.si/OurRoom"),
    ] {
        assert_eq!(found(text), Some((service, url.into())), "{text}");
    }
}
#[test]
fn other_and_disguised_addresses_are_not_meetings() {
    for text in [
        "", "https://example.com/meet.google.com/abc", "http://meet.google.com/abc-defg-hij", "https://meet.google.com.evil.example/abc-defg-hij",
        "https://meet.google.com@evil.example/abc", "https://evilzoom.us/j/1", "https://meet.google.com:8443/abc", "https://meet.google.com", "https://meet.google.com/",
        "https://meet.google.com\\@evil.example/abc", "https://zoom.us/pricing", "https://teams.microsoft.com/downloads", "https://ümeet.google.com/abc",
    ] {
        assert_eq!(found(text), None, "{text}");
    }
}
#[test]
fn a_later_link_counts_when_the_first_is_none_and_the_location_comes_first() {
    assert!(matches!(found("https://example.com and https://zoom.us/my/room"), Some((Service::Zoom, _))));
    let both = meeting(&"https://meet.jit.si/A".into(), &"https://zoom.us/j/1".into()).unwrap();
    assert_eq!(both.service, Service::Jitsi);
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    event.details.notes = "https://meet.jit.si/A".into();
    assert_eq!(expand(&event, day("2026-12-23"), day("2026-12-24"), "Europe/Berlin").unwrap()[0].meeting.as_ref().unwrap().url, "https://meet.jit.si/A");
}
