mod common;
use chrono::{DateTime, Utc};
use common::*;
use domain::{Details, Event, Exception, Task, When, ical};
use uuid::Uuid;

fn now() -> DateTime<Utc> {
    "2026-12-23T12:00:00Z".parse().unwrap()
}
/// Long lines put together again.
fn lines(event: &Event) -> Vec<String> {
    let file = ical("Privat", std::slice::from_ref(event), now());
    assert!(file.failed.is_empty());
    file.text.replace("\r\n ", "").split_terminator("\r\n").map(Into::into).collect()
}
fn has(lines: &[String], wanted: &[&str]) {
    for line in wanted {
        assert!(lines.iter().any(|found| found == line), "{line} is missing in {lines:#?}");
    }
}
fn count(lines: &[String], wanted: &str) -> usize {
    lines.iter().filter(|line| *line == wanted).count()
}

#[test]
fn an_event_keeps_its_time_and_zone() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:30", None);
    event.details.reminders = vec![10, 0, -60];
    let found = lines(&event);
    has(&found, &["BEGIN:VCALENDAR", "VERSION:2.0", "NAME:Privat", "UID:00000000-0000-0000-0000-000000000001", "DTSTAMP:20261223T120000Z"]);
    has(&found, &["DTSTART;TZID=Europe/Berlin:20261223T090000", "DTEND;TZID=Europe/Berlin:20261223T103000", "SUMMARY:Klettern", "LOCATION:Halle", "TRANSP:OPAQUE"]);
    has(&found, &["TRIGGER:-PT10M", "TRIGGER:PT0M", "TRIGGER:PT60M"]);
    assert_eq!(found.last().unwrap(), "END:VCALENDAR");
    assert!(!found.iter().any(|line| line.starts_with("DESCRIPTION:") && line.len() == 12 || line.starts_with("CLASS")));
}

#[test]
fn the_zone_is_explained_with_both_changes_of_the_clock() {
    let found = lines(&timed("2026-06-23T09:00", "2026-06-23T10:00", None));
    has(&found, &["TZID:Europe/Berlin", "DTSTART:20260329T020000", "DTSTART:20261025T030000", "TZOFFSETFROM:+0100", "TZOFFSETTO:+0200", "TZNAME:CEST"]);
    let old = lines(&timed("1900-06-23T09:00", "1900-06-23T10:00", None));
    has(&old, &["TZOFFSETTO:+0100"]);
}

#[test]
fn utc_needs_no_zone_and_all_day_events_are_dates() {
    let utc = lines(&event(When::timed("2026-12-23T09:00", "2026-12-23T09:00", "UTC").unwrap(), None));
    has(&utc, &["DTSTART:20261223T090000Z"]);
    assert!(!utc.iter().any(|line| line.starts_with("DTEND") || line.contains("VTIMEZONE")), "an end at the start is not allowed");
    let days = lines(&all_day("2026-12-24", "2026-12-27", None));
    has(&days, &["DTSTART;VALUE=DATE:20261224", "DTEND;VALUE=DATE:20261227"]);
}

#[test]
fn a_series_names_cancelled_and_changed_dates() {
    let mut series = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;UNTIL=20261231"));
    let moved = Details { title: "Später".into(), when: When::timed("2026-12-23T18:00", "2026-12-23T19:00", "Europe/London").unwrap(), ..series.details.clone() };
    series.exceptions = vec![Exception { original: "2026-12-22T09:00".into(), details: None }, Exception { original: "2026-12-23T09:00".into(), details: Some(moved) }];
    let found = lines(&series);
    has(&found, &["RRULE:FREQ=DAILY;UNTIL=20261231T225959Z", "EXDATE;TZID=Europe/Berlin:20261222T090000"]);
    has(&found, &["RECURRENCE-ID;TZID=Europe/Berlin:20261223T090000", "DTSTART;TZID=Europe/London:20261223T180000", "SUMMARY:Später", "TZID:Europe/London"]);
    assert_eq!(count(&found, "UID:00000000-0000-0000-0000-000000000001"), 2);
    let mut days = all_day("2026-12-21", "2026-12-22", Some("FREQ=DAILY;UNTIL=20261231"));
    days.exceptions = vec![Exception { original: "2026-12-22".into(), details: None }];
    has(&lines(&days), &["RRULE:FREQ=DAILY;UNTIL=20261231", "EXDATE;VALUE=DATE:20261222"]);
}

#[test]
fn a_series_starts_on_its_first_real_date() {
    // The 23rd is a Wednesday.
    let found = lines(&timed("2026-12-23T09:00", "2026-12-23T10:00", Some("FREQ=WEEKLY;BYDAY=FR;COUNT=3")));
    has(&found, &["DTSTART;TZID=Europe/Berlin:20261225T090000", "DTEND;TZID=Europe/Berlin:20261225T100000"]);
}

#[test]
fn a_task_is_a_todo_and_an_event_once_it_is_planned() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T09:30", None);
    event.task = Some(Task { done: true, planned: false, due: Some(day("2026-12-24")), minutes: 30 });
    let found = lines(&event);
    has(&found, &["BEGIN:VTODO", "DUE;VALUE=DATE:20261224", "STATUS:COMPLETED", "SUMMARY:Klettern"]);
    assert_eq!(count(&found, "BEGIN:VEVENT"), 0);
    event.task.as_mut().unwrap().planned = true;
    event.details.reminders = vec![10];
    let found = lines(&event);
    assert_eq!(count(&found, "BEGIN:VALARM"), 0, "it is done");
    assert_eq!((count(&found, "BEGIN:VTODO"), count(&found, "BEGIN:VEVENT")), (1, 1));
}

#[test]
fn text_cannot_break_out_of_its_line() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    event.details.title = "a\r\nEND:VCALENDAR\u{7}\rx".into();
    event.details.notes = format!("1, 2; 3\\4\n{}", "ü😀".repeat(100)).as_str().into();
    (event.details.free, event.details.private) = (true, true);
    let file = ical("x\ny", &[event.clone()], now()).text;
    assert!(file.split("\r\n").all(|line| line.len() <= 75 && !line.contains(['\r', '\n'])));
    assert_eq!(file.matches("\r\nEND:VCALENDAR").count(), 1);
    let found = lines(&event);
    has(&found, &["SUMMARY:a\\nEND:VCALENDAR\\nx", "TRANSP:TRANSPARENT", "CLASS:PRIVATE"]);
    has(&found, &[&format!("DESCRIPTION:1\\, 2\\; 3\\\\4\\n{}", "ü😀".repeat(100))]);
}

#[test]
fn an_unreadable_event_is_reported_and_the_others_stay() {
    let broken = Event { id: Uuid::from_u128(2), ..event(When::timed("2026-12-23T09:00", "2026-12-23T10:00", "Nowhere/City").unwrap(), None) };
    let file = ical("x", &[broken, all_day("2026-12-24", "2026-12-25", None)], now());
    assert_eq!(file.failed, [Uuid::from_u128(2)]);
    assert_eq!(file.text.matches("BEGIN:VEVENT").count(), 1);
}
