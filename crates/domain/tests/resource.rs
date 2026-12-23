mod common;
use chrono::{DateTime, Utc};
use common::*;
use domain::{Event, Lock, Reading, When, expand, read, same_content, write};
use uuid::Uuid;

const BERLIN: &str = "Europe/Berlin";

fn berlin() -> domain::Owner {
    domain::Owner { tz: BERLIN.into(), addresses: vec![], mark: "ich".into(), calendars: vec![] }
}

fn now() -> DateTime<Utc> {
    "2026-12-23T12:00:00Z".parse().unwrap()
}
fn file(lines: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Apple Inc.//iOS 26//EN\n{}\nEND:VCALENDAR\n", lines.trim()).replace('\n', "\r\n")
}
fn one(lines: &str) -> String {
    file(&format!("BEGIN:VEVENT\nUID:A-1\n{}\nEND:VEVENT", lines.trim()))
}
fn got(text: &str) -> Event {
    match read(text, Uuid::from_u128(1), Uuid::from_u128(9), &berlin()) {
        Reading::Event(event) => *event,
        Reading::Nothing => panic!("nothing"),
        Reading::Unreadable => panic!("unreadable"),
    }
}
fn is_nothing(text: &str) -> bool {
    matches!(read(text, Uuid::nil(), Uuid::nil(), &berlin()), Reading::Nothing)
}
fn is_unreadable(text: &str) -> bool {
    matches!(read(text, Uuid::nil(), Uuid::nil(), &berlin()), Reading::Unreadable)
}
fn changed(raw: &str, edit: impl FnOnce(&mut Event)) -> String {
    let mut event = got(raw);
    edit(&mut event);
    let text = write(&event, Some(raw), None, &berlin(), now()).unwrap();
    assert!(same_content(&got(&text), &event), "reads back as written:\n{text}");
    text
}

const SERIES: &str = "DTSTART;TZID=Europe/Berlin:20261207T090000
DTEND;TZID=Europe/Berlin:20261207T100000
RRULE:FREQ=WEEKLY;UNTIL=20270131T225959Z
EXDATE;TZID=Europe/Berlin:20261221T090000
SUMMARY:Yoga
X-APPLE-TRAVEL-DURATION;VALUE=DURATION:PT15M
END:VEVENT
BEGIN:VEVENT
UID:A-1
RECURRENCE-ID;TZID=Europe/Berlin:20261214T090000
DTSTART;TZID=Europe/Berlin:20261214T110000
DTEND;TZID=Europe/Berlin:20261214T120000
SUMMARY:Yoga spät
X-KEEP:ja";

#[test]
fn reads_what_the_app_knows() {
    let event = got(&one("DTSTART;TZID=Europe/Berlin:20261223T090000\nDTEND;TZID=Europe/Berlin:20261223T103000\nSUMMARY:Essen\\, dann \n Kino\nLOCATION;LANGUAGE=\"de:x\":Mitte\\nBerlin\nDESCRIPTION:a\\\\b\\;c\nTRANSP:TRANSPARENT\nCLASS:PRIVATE\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT1H30M\nEND:VALARM\nBEGIN:VALARM\nACTION:AUDIO\nTRIGGER;RELATED=END:PT0S\nEND:VALARM"));
    let details = &event.details;
    assert_eq!((details.title.expose(), details.location.expose(), details.notes.expose()), ("Essen, dann Kino", "Mitte\nBerlin", "a\\b;c"));
    assert_eq!((details.free, details.private, &details.reminders[..], event.locked), (true, true, &[90][..], None));
    assert_eq!(details.when, When::timed("2026-12-23T09:00", "2026-12-23T10:30", BERLIN).unwrap());
}

#[test]
fn reads_every_form_of_time() {
    let when = |lines: &str| got(&one(lines)).details.when;
    let timed = |from: &str, to: &str, tz: &str| When::timed(from, to, tz).unwrap();
    let days = |from: &str, to: &str| When::AllDay { start: day(from), end: day(to) };
    assert_eq!(when("DTSTART:20261223T080000Z\nDURATION:PT45M"), timed("2026-12-23T08:00", "2026-12-23T08:45", "UTC"));
    assert_eq!(when("DTSTART:20261223T080059"), timed("2026-12-23T08:00", "2026-12-23T08:00", BERLIN));
    assert_eq!(when("DTSTART;VALUE=DATE:20261224"), days("2026-12-24", "2026-12-25"));
    assert_eq!(when("DTSTART;VALUE=DATE:20261224\nDTEND;VALUE=DATE:20261224"), days("2026-12-24", "2026-12-25"));
    assert_eq!(when("DTSTART;VALUE=DATE:20261224\nDURATION:P3D"), days("2026-12-24", "2026-12-27"));
    assert_eq!(when("DTSTART;TZID=Europe/Berlin:20261223T220000\nDTEND;TZID=America/New_York:20261223T180000"), timed("2026-12-23T22:00", "2026-12-24T00:00", BERLIN));
    assert_eq!(when("DTSTART;TZID=W. Europe Standard Time:20261223T080000"), timed("2026-12-23T08:00", "2026-12-23T08:00", BERLIN));
    assert_eq!(when("DTSTART;TZID=/example.org/Europe/Paris:20261223T080000"), timed("2026-12-23T08:00", "2026-12-23T08:00", "Europe/Paris"));
    assert!(is_unreadable(&one("DTSTART;TZID=Mond:20261223T080000")));
}

#[test]
fn finds_a_zone_that_is_only_described() {
    let zone = "BEGIN:VTIMEZONE\nTZID:Meine Zeit\nBEGIN:STANDARD\nDTSTART:19701101T020000\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:19700308T020000\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nEND:DAYLIGHT\nEND:VTIMEZONE";
    let event = got(&file(&format!("{zone}\nBEGIN:VEVENT\nUID:1\nDTSTART;TZID=Meine Zeit:20261223T080000\nEND:VEVENT")));
    assert_eq!(event.details.when, When::timed("2026-12-23T08:00", "2026-12-23T08:00", "America/New_York").unwrap());
}

#[test]
fn reads_series_with_changed_and_cancelled_dates() {
    let event = got(&one(SERIES));
    assert_eq!(event.rule.as_deref(), Some("FREQ=WEEKLY;UNTIL=20270131"));
    let dates: Vec<_> = event.exceptions.iter().map(|e| (e.original.as_str(), e.details.as_ref().map(|d| d.title.expose()))).collect();
    assert_eq!(dates, [("2026-12-14T09:00", Some("Yoga spät")), ("2026-12-21T09:00", None)]);
    let shown = expand(&event, day("2026-12-01"), day("2027-01-01"), BERLIN).unwrap();
    assert_eq!(shown.iter().map(|o| o.start.as_str()).collect::<Vec<_>>(), ["2026-12-07T09:00", "2026-12-14T11:00", "2026-12-28T09:00"]);
}

#[test]
fn locks_what_saving_could_harm() {
    let locked = |lines: &str| got(&one(&format!("DTSTART:20261223T080000Z\n{lines}"))).locked;
    assert_eq!(locked("ORGANIZER:mailto:a@example.com\nATTENDEE:mailto:b@example.com"), Some(Lock::Guests));
    assert_eq!(locked("ORGANIZER:mailto:a@example.com"), None);
    assert_eq!(locked(&format!("DESCRIPTION:{}", "x".repeat(20_001))), Some(Lock::Format));
    assert_eq!(locked("RDATE:20261230T080000Z"), Some(Lock::Format));
    let extra = got(&one("DTSTART:20261223T080000Z\nRDATE:20261230T080000Z"));
    assert_eq!(expand(&extra, day("2026-12-01"), day("2027-01-01"), "UTC").unwrap().len(), 2);
    // The start counts although the rule names another day.
    let odd = got(&one("DTSTART:20261223T080000Z\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=2"));
    assert_eq!((odd.locked, expand(&odd, day("2026-12-01"), day("2027-02-01"), "UTC").unwrap().len()), (Some(Lock::Format), 3));
}

#[test]
fn tells_nothing_from_unreadable() {
    assert!(is_nothing(&file("BEGIN:VTODO\nUID:1\nEND:VTODO")));
    assert!(is_nothing(&one("DTSTART:20261223T080000Z\nSTATUS:CANCELLED")));
    assert!(is_unreadable("<html>"));
    assert!(is_unreadable(&one("DTSTART:20261223T080000Z\nRRULE:FREQ=HOURLY")));
    assert!(is_unreadable("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nEND:VCALENDAR"));
}

#[test]
fn only_single_dates_of_a_series() {
    let event = got(&file("BEGIN:VEVENT\nUID:1\nRECURRENCE-ID:20261223T080000Z\nDTSTART:20261223T100000Z\nSUMMARY:a\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nRECURRENCE-ID:20261230T080000Z\nDTSTART:20261230T080000Z\nSUMMARY:b\nEND:VEVENT"));
    let shown = expand(&event, day("2026-12-01"), day("2027-01-01"), "UTC").unwrap();
    assert_eq!(shown.iter().map(|o| (o.start.as_str(), o.title.expose())).collect::<Vec<_>>(), [("2026-12-23T10:00", "a"), ("2026-12-30T08:00", "b")]);
    assert_eq!(event.locked, Some(Lock::Format));
}

#[test]
fn an_unchanged_event_keeps_its_text() {
    let raw = one(SERIES);
    let event = got(&raw);
    assert_eq!(write(&event, Some(&raw), None, &berlin(), now()).unwrap(), raw);
    let mut coloured = event;
    coloured.details.color = Some("red".into());
    assert_eq!(write(&coloured, Some(&raw), None, &berlin(), now()).unwrap(), raw);
}

#[test]
fn a_change_touches_nothing_else() {
    let raw = one("DTSTART;TZID=Europe/Berlin:20261223T090030\nDURATION:PT1H\nSUMMARY;LANGUAGE=de:Alt\nSEQUENCE:4\nLOCATION:Hier\nX-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"Hier: a;b\":geo:1,2\nATTACH:https://example.com/a?b=1:2\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT10M\nX-WR-ALARMUID:Z\nEND:VALARM\nBEGIN:VALARM\nACTION:NONE\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\nEND:VALARM");
    let text = changed(&raw, |event| event.details.title = "Neu; ja".into());
    for kept in ["DTSTART;TZID=Europe/Berlin:20261223T090030\r\n", "DURATION:PT1H\r\n", "X-WR-ALARMUID:Z\r\n", "ATTACH:https://example.com/a?b=1:2\r\n", "X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"Hier: a;b\":geo:1,2\r\n", "SUMMARY:Neu\\; ja\r\n", "SEQUENCE:5\r\n"] {
        assert!(text.contains(kept), "{kept} missing in\n{text}");
    }
    let text = changed(&raw, |event| {
        event.details.location = "Dort".into();
        event.details.reminders = vec![10, 60];
    });
    assert!(!text.contains("STRUCTURED") && text.contains("X-WR-ALARMUID:Z") && text.contains("TRIGGER:-PT60M") && text.contains("ACTION:NONE"));
    let text = changed(&raw, |event| event.details.when = When::timed("2026-12-24T09:00", "2026-12-24T10:00", BERLIN).unwrap());
    assert!(!text.contains("DURATION") && text.contains("DTEND;TZID=Europe/Berlin:20261224T100000") && text.contains("BEGIN:VTIMEZONE"));
}

#[test]
fn changes_single_dates_of_a_series() {
    let raw = one(SERIES);
    let text = changed(&raw, |event| {
        let mut own = event.details.clone();
        own.title = "Nur heute".into();
        own.when = When::timed("2027-01-04T10:00", "2027-01-04T11:00", BERLIN).unwrap();
        event.exceptions.push(domain::Exception { original: "2027-01-04T09:00".into(), details: Some(own) });
    });
    assert!(text.contains("X-KEEP:ja") && text.contains("RECURRENCE-ID;TZID=Europe/Berlin:20270104T090000"));
    assert_eq!((text.matches("RRULE").count(), text.matches("X-APPLE-TRAVEL-DURATION").count()), (1, 2), "the new date is a copy without the rule");

    let text = changed(&raw, |event| event.exceptions[0].details = None);
    assert_eq!((text.matches("BEGIN:VEVENT").count(), text.matches("EXDATE").count()), (1, 2));

    let text = changed(&raw, |event| {
        event.rule = None;
        event.exceptions.clear();
    });
    assert!(!text.contains("RRULE") && !text.contains("EXDATE") && !text.contains("RECURRENCE-ID"));
}

#[test]
fn moving_a_series_moves_everything_that_belongs_to_it() {
    let text = changed(&one(SERIES), |event| {
        event.details.when = When::timed("2026-12-07T08:00", "2026-12-07T09:00", BERLIN).unwrap();
        for exception in &mut event.exceptions {
            exception.original = exception.original.replace("T09", "T08");
        }
    });
    assert!(text.contains("EXDATE;TZID=Europe/Berlin:20261221T080000") && text.contains("RECURRENCE-ID;TZID=Europe/Berlin:20261214T080000"));
}

#[test]
fn a_new_event_reads_back_the_same() {
    let mut events = vec![
        timed("2026-12-23T09:00", "2026-12-23T10:00", None),
        timed("2026-12-23T09:00", "2026-12-23T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20270301")),
        all_day("2026-12-24", "2026-12-27", Some("FREQ=YEARLY;UNTIL=20301224")),
    ];
    events[0].details.reminders = vec![10, -30];
    events[1].details.private = true;
    events[2].details.free = true;
    for event in events {
        let text = write(&event, None, Some("neu-1"), &berlin(), now()).unwrap();
        assert!(text.contains("UID:neu-1\r\n"));
        let back = got(&text);
        assert!(same_content(&back, &event) && back.locked.is_none(), "{text}");
    }
}

#[test]
fn a_copy_gets_its_own_name() {
    let raw = one(SERIES);
    let text = write(&got(&raw), Some(&raw), Some("B-2"), &berlin(), now()).unwrap();
    assert_eq!((text.matches("UID:B-2\r\n").count(), text.contains("A-1")), (2, false));
}

#[test]
fn nothing_locked_is_written() {
    let raw = one("DTSTART:20261223T080000Z\nATTENDEE:mailto:b@example.com");
    let mut event = got(&raw);
    event.details.title = "x".into();
    assert_eq!(write(&event, Some(&raw), None, &berlin(), now()).unwrap(), raw);
}

#[test]
fn a_zone_that_is_only_described_keeps_its_summer() {
    let zone = |standard: &str, summer: &str| {
        format!(
            "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VTIMEZONE\nTZID:Custom\nBEGIN:STANDARD\nDTSTART:16010101T000000\nRRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH={standard}\nTZOFFSETFROM:-0300\nTZOFFSETTO:-0400\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T000000\nRRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH={summer}\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0300\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:z\nDTSTART;TZID=Custom:20261223T090000\nDTEND;TZID=Custom:20261223T100000\nSUMMARY:x\nEND:VEVENT\nEND:VCALENDAR\n"
        )
    };
    for (text, expected) in [(zone("4", "9"), "America/Santiago"), (zone("11", "3"), "America/Halifax")] {
        let domain::Reading::Event(event) = domain::read(&text, uuid::Uuid::nil(), uuid::Uuid::nil(), &berlin()) else { panic!("{expected}") };
        assert!(matches!(&event.details.when, domain::When::Timed { tz, .. } if tz == expected), "{expected}: {:?}", event.details.when);
    }
}

#[test]
fn a_cancelled_date_brings_its_zone_along() {
    let raw = "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:w\nDTSTART;TZID=W. Europe Standard Time:20261223T090000\nDTEND;TZID=W. Europe Standard Time:20261223T100000\nRRULE:FREQ=DAILY;COUNT=5\nSUMMARY:x\nEND:VEVENT\nEND:VCALENDAR\n";
    let domain::Reading::Event(mut event) = domain::read(raw, uuid::Uuid::nil(), uuid::Uuid::nil(), &berlin()) else { panic!() };
    event.exceptions.push(domain::Exception { original: "2026-12-24T09:00".into(), details: None });
    let text = domain::write(&event, Some(raw), None, &berlin(), chrono::Utc::now()).unwrap();
    assert!(text.contains("EXDATE;TZID=Europe/Berlin:20261224T090000") && text.contains("TZID:Europe/Berlin"), "{text}");
}
