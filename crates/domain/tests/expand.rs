mod common;
use common::*;
use domain::{Exception, When, expand};

fn starts(event: &domain::Event, from: &str, to: &str) -> Vec<String> {
    expand(event, day(from), day(to), "Europe/Berlin").unwrap().iter().map(|o| o.start.clone()).collect()
}

#[test]
fn single_event_appears_on_its_day_only() {
    let event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    assert_eq!(starts(&event, "2026-12-21", "2026-12-28"), ["2026-12-23T09:00"]);
    assert!(starts(&event, "2026-12-24", "2026-12-28").is_empty());
}
#[test]
fn event_past_midnight_appears_on_the_second_day_too() {
    let event = timed("2026-12-23T22:00", "2026-12-24T02:00", None);
    assert_eq!(starts(&event, "2026-12-24", "2026-12-25").len(), 1);
}
#[test]
fn event_ending_at_midnight_does_not_reach_the_next_day() {
    let event = timed("2026-12-23T22:00", "2026-12-24T00:00", None);
    assert!(starts(&event, "2026-12-24", "2026-12-25").is_empty());
}
#[test]
fn weekly_keeps_wall_clock_time_across_both_changes() {
    let event = timed("2026-03-23T09:00", "2026-03-23T10:00", Some("FREQ=WEEKLY"));
    assert_eq!(starts(&event, "2026-03-23", "2026-04-06"), ["2026-03-23T09:00", "2026-03-30T09:00"]);
    assert_eq!(starts(&event, "2026-10-19", "2026-11-02"), ["2026-10-19T09:00", "2026-10-26T09:00"]);
}
#[test]
fn a_time_that_does_not_exist_moves_past_the_gap() {
    let event = timed("2026-03-28T02:30", "2026-03-28T03:30", Some("FREQ=DAILY;COUNT=3"));
    assert_eq!(starts(&event, "2026-03-28", "2026-03-31"), ["2026-03-28T02:30", "2026-03-29T03:30", "2026-03-30T02:30"]);
}
#[test]
fn viewer_in_another_zone_sees_local_time() {
    let event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    let found = expand(&event, day("2026-12-23"), day("2026-12-24"), "America/New_York").unwrap();
    assert_eq!((found[0].start.as_str(), found[0].end.as_str()), ("2026-12-23T03:00", "2026-12-23T04:00"));
}
#[test]
fn all_day_events_have_no_zone() {
    let event = all_day("2026-12-24", "2026-12-27", None);
    let found = expand(&event, day("2026-12-26"), day("2026-12-27"), "Asia/Tokyo").unwrap();
    assert_eq!((found[0].start.as_str(), found[0].end.as_str(), found[0].all_day), ("2026-12-24", "2026-12-27", true));
}
#[test]
fn leap_day_repeats_in_leap_years() {
    let event = all_day("2024-02-29", "2024-03-01", Some("FREQ=YEARLY"));
    assert_eq!(starts(&event, "2025-01-01", "2033-01-01"), ["2028-02-29", "2032-02-29"]);
}
#[test]
fn last_weekday_of_the_month() {
    let event = timed("2026-01-30T09:00", "2026-01-30T10:00", Some("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1"));
    assert_eq!(starts(&event, "2026-02-01", "2026-04-01"), ["2026-02-27T09:00", "2026-03-31T09:00"]);
}
#[test]
fn until_includes_the_last_date() {
    let event = timed("2026-03-23T09:00", "2026-03-23T10:00", Some("FREQ=WEEKLY;UNTIL=20260330T070000Z"));
    assert_eq!(starts(&event, "2026-03-01", "2026-05-01").len(), 2);
    let event = all_day("2026-03-23", "2026-03-24", Some("FREQ=DAILY;UNTIL=20260325"));
    assert_eq!(starts(&event, "2026-03-01", "2026-05-01").len(), 3);
}
#[test]
fn exceptions_cancel_or_replace_a_date() {
    let mut event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;COUNT=4"));
    let mut moved = event.details.clone();
    moved.when = When::timed("2026-12-30T15:00", "2026-12-30T16:00", "Europe/Berlin").unwrap();
    event.exceptions = vec![
        Exception { original: "2026-12-22T09:00".into(), details: None },
        Exception { original: "2026-12-23T09:00".into(), details: Some(moved) },
    ];
    assert_eq!(starts(&event, "2026-12-21", "2026-12-28"), ["2026-12-21T09:00", "2026-12-24T09:00"]);
    let later = expand(&event, day("2026-12-28"), day("2027-01-04"), "Europe/Berlin").unwrap();
    assert_eq!((later[0].start.as_str(), later[0].original.as_deref()), ("2026-12-30T15:00", Some("2026-12-23T09:00")));
}
