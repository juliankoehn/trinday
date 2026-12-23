mod common;

use chrono::{DateTime, Utc};
use common::event;
use uuid::Uuid;
use domain::{Answer, Details, Event, Exception, Lock, Owner, Reading, When, busy, read, write};

fn utc(text: &str) -> DateTime<Utc> {
    format!("{text}:00Z").parse().unwrap()
}
fn at(start: &str, end: &str) -> When {
    When::timed(start, end, "Europe/Berlin").unwrap()
}
fn found(event: &Event) -> Vec<When> {
    busy(event, utc("2026-03-20T00:00"), utc("2026-04-10T00:00")).unwrap()
}

#[test]
fn a_series_becomes_single_times_that_keep_their_clock() {
    let mut series = event(at("2026-03-03T09:00", "2026-03-03T10:00"), None);
    series.rule = Some("FREQ=WEEKLY".into());
    let moved = Details { when: at("2026-04-01T15:00", "2026-04-01T16:00"), ..series.details.clone() };
    series.exceptions = vec![
        Exception { original: "2026-03-24T09:00".into(), details: None },
        Exception { original: "2026-03-31T09:00".into(), details: Some(moved) },
    ];
    // The clocks change on 29 March.
    assert_eq!(found(&series), [at("2026-04-07T09:00", "2026-04-07T10:00"), at("2026-04-01T15:00", "2026-04-01T16:00")]);
}

#[test]
fn only_what_takes_time_counts() {
    let mut one = event(at("2026-03-24T09:00", "2026-03-24T10:00"), None);
    assert_eq!(found(&one).len(), 1);
    for (answer, count) in [(Answer::Accepted, 1), (Answer::Tentative, 1), (Answer::Open, 0), (Answer::Declined, 0)] {
        one.details.answer = Some(answer);
        assert_eq!(found(&one).len(), count);
    }
    one.details.answer = None;
    one.details.free = true;
    assert!(found(&one).is_empty());
    one.details.free = false;
    one.locked = Some(Lock::Copy);
    assert!(found(&one).is_empty(), "copies are not copied");
    one.locked = Some(Lock::Foreign);
    assert!(found(&one).is_empty());
    assert!(found(&event(at("2026-03-24T09:00", "2026-03-24T09:00"), None)).is_empty());
    assert!(found(&event(at("2026-03-19T09:00", "2026-03-19T10:00"), None)).is_empty());
    let days = When::AllDay { start: "2026-03-18".parse().unwrap(), end: "2026-03-21".parse().unwrap() };
    assert_eq!(found(&event(days.clone(), None)), [days]);
}

#[test]
fn a_copy_is_marked_and_written_anew() {
    let mut copy = event(at("2026-03-24T09:00", "2026-03-24T10:00"), None);
    let owner = Owner { tz: "Europe/Berlin".into(), addresses: vec![], mark: "ich".into(), calendars: vec![copy.calendar_id] };
    copy.locked = Some(Lock::Copy);
    copy.details.private = true;
    copy.details.reminders = vec![];
    let now = utc("2026-03-20T00:00");
    let raw = write(&copy, None, Some("k1"), &owner, now).unwrap();
    assert!(raw.contains("X-JK-COPY:ich") && raw.contains("CLASS:PRIVATE") && !raw.contains("VALARM"));
    let Reading::Event(back) = read(&raw, copy.id, copy.calendar_id, &owner) else { panic!() };
    assert_eq!(*back, Event { version: 0, ..copy.clone() });
    let locked = |raw: &str| match read(raw, copy.id, copy.calendar_id, &owner) {
        Reading::Event(event) => event.locked,
        _ => panic!(),
    };
    assert_eq!(locked(&raw.replace("COPY:ich", "COPY:du")), Some(Lock::Foreign));
    assert_eq!(locked(&raw.replace("UID:k1", "UID:k2")), None, "someone duplicated it");
    let (gone, other) = (Uuid::new_v4(), Uuid::new_v4());
    let made_for = |calendar: Uuid| raw.replace(&copy.calendar_id.to_string(), &calendar.to_string()).replace("\r\n ", "");
    let raw_of = |calendar| match read(&made_for(calendar), copy.id, copy.calendar_id, &Owner { calendars: vec![copy.calendar_id, other], ..owner.clone() }) {
        Reading::Event(event) => event.locked,
        _ => panic!(),
    };
    assert_eq!(raw_of(gone), Some(Lock::Copy), "from before the account was connected anew");
    assert_eq!(raw_of(other), Some(Lock::Foreign), "the same calendar in another account");
    assert_eq!(locked(&raw.replace("CLASS:", "RRULE:FREQ=DAILY\r\nCLASS:")), None, "someone made a real event of it");
    assert_eq!(write(&copy, Some(&raw), None, &owner, now).unwrap(), raw);
    // Someone changed it by hand.
    let text = write(&copy, Some(&raw.replace("SUMMARY:Klettern", "SUMMARY:x\r\nATTENDEE:mailto:b@example.com")), None, &owner, now).unwrap();
    assert!(text.contains("SUMMARY:Klettern") && text.contains("UID:k1") && !text.contains("ATTENDEE"));
}
