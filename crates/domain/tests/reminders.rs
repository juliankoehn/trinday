mod common;
use chrono::{DateTime, Utc};
use common::*;
use domain::{Edit, Error, Event, Scope, change, merge, reminders, validate};
use uuid::Uuid;

fn utc(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}
fn with(mut event: Event, minutes: &[i32]) -> Event {
    event.details.reminders = minutes.to_vec();
    event
}
fn moments(event: &Event, from: &str, to: &str, tz: &str) -> Vec<String> {
    let found = reminders(event, utc(from), utc(to), tz).unwrap();
    found.iter().map(|r| r.at.format("%dT%H:%M").to_string()).collect()
}

#[test]
fn a_reminder_comes_before_the_start_and_the_end_of_the_range_is_exclusive() {
    let event = with(timed("2026-12-23T09:00", "2026-12-23T10:00", None), &[10, 60]);
    assert_eq!(moments(&event, "2026-12-23T00:00:00Z", "2026-12-24T00:00:00Z", "Europe/Berlin"), ["23T07:00", "23T07:50"]);
    assert_eq!(moments(&event, "2026-12-23T07:00:00Z", "2026-12-23T07:50:00Z", "Europe/Berlin"), ["23T07:00"]);
}
#[test]
fn a_reminder_days_ahead_is_found_although_the_event_is_outside_the_range() {
    let event = with(timed("2026-12-30T09:00", "2026-12-30T10:00", None), &[7 * 1440]);
    assert_eq!(moments(&event, "2026-12-23T00:00:00Z", "2026-12-24T00:00:00Z", "Europe/Berlin"), ["23T08:00"]);
}
#[test]
fn all_day_events_count_from_midnight_where_the_viewer_is() {
    let event = with(all_day("2026-12-24", "2026-12-25", None), &[-540, 900]);
    assert_eq!(moments(&event, "2026-12-22T00:00:00Z", "2026-12-26T00:00:00Z", "Europe/Berlin"), ["23T08:00", "24T08:00"]);
    assert_eq!(moments(&event, "2026-12-22T00:00:00Z", "2026-12-26T00:00:00Z", "America/New_York"), ["23T14:00", "24T14:00"]);
}
#[test]
fn a_series_reminds_for_each_date_except_cancelled_ones_and_across_clock_changes() {
    let mut event = with(timed("2027-03-27T09:00", "2027-03-27T10:00", Some("FREQ=DAILY;COUNT=4")), &[0]);
    event.exceptions.push(domain::Exception { original: "2027-03-29T09:00".into(), details: None });
    assert_eq!(moments(&event, "2027-03-20T00:00:00Z", "2027-04-20T00:00:00Z", "Europe/Berlin"), ["27T08:00", "28T07:00", "30T07:00"]);
}
#[test]
fn changing_the_reminder_of_one_date_leaves_the_others() {
    let event = with(timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;COUNT=3")), &[10]);
    let mut details = event.details.clone();
    details.when = domain::When::timed("2026-12-22T09:00", "2026-12-22T10:00", "Europe/Berlin").unwrap();
    details.reminders = vec![30];
    let edit = Edit { details, rule: event.rule.clone(), calendar_id: event.calendar_id, task: None, call: None, own_zone: false };
    let range = ("2026-12-20T00:00:00Z", "2026-12-28T00:00:00Z");
    let one = change(&event, Some("2026-12-22T09:00"), Scope::This, edit.clone(), Uuid::from_u128(2)).unwrap();
    assert_eq!(moments(&one.upsert[0], range.0, range.1, "Europe/Berlin"), ["21T07:50", "22T07:30", "23T07:50"]);
    let all = change(&event, Some("2026-12-22T09:00"), Scope::All, edit, Uuid::from_u128(2)).unwrap();
    assert_eq!(moments(&all.upsert[0], range.0, range.1, "Europe/Berlin"), ["21T07:30", "22T07:30", "23T07:30"]);
}
#[test]
fn reminders_merge_as_one_field() {
    let base = with(timed("2026-12-21T09:00", "2026-12-21T10:00", None), &[10]);
    let mine = with(base.clone(), &[30]);
    let mut theirs = base.clone();
    theirs.details.title = "theirs".into();
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    assert!(!merged.conflict);
    let event = merged.event.unwrap();
    assert_eq!((event.details.title.expose(), event.details.reminders), ("theirs", vec![30]));
    assert!(merge(Some(&base), Some(&mine), Some(&with(base.clone(), &[5]))).conflict);
}
#[test]
fn too_many_or_far_reminders_are_refused_and_old_data_has_none() {
    let event = || timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    assert!(validate(&with(event(), &[-1440, 40320])).is_ok());
    assert_eq!(validate(&with(event(), &[-1441])), Err(Error::InvalidReminder));
    assert_eq!(validate(&with(event(), &[40321])), Err(Error::InvalidReminder));
    assert_eq!(validate(&with(event(), &(0..11).collect::<Vec<_>>())), Err(Error::InvalidReminder));
    let mut old = serde_json::to_value(event()).unwrap();
    old.as_object_mut().unwrap().remove("reminders");
    assert!(serde_json::from_value::<Event>(old).unwrap().details.reminders.is_empty());
}
