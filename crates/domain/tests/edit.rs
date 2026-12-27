mod common;
use common::*;
use domain::{Changes, Edit, Event, Exception, Scope, When, change, date_of, expand, remove, validate};
use uuid::Uuid;

const NEW: Uuid = Uuid::from_u128(2);

fn daily(count: u32) -> Event {
    timed("2026-12-21T09:00", "2026-12-21T10:00", Some(&format!("FREQ=DAILY;COUNT={count}")))
}
fn at(event: &Event, start: &str, end: &str) -> Edit {
    let mut details = event.details.clone();
    details.when = When::timed(start, end, "Europe/Berlin").unwrap();
    Edit { details, rule: event.rule.clone(), calendar_id: event.calendar_id, task: None, call: None, own_zone: false }
}
fn starts(changes: &Changes) -> Vec<String> {
    let mut all: Vec<String> = changes.upsert.iter()
        .flat_map(|e| expand(e, day("2026-12-01"), day("2027-02-01"), "Europe/Berlin").unwrap())
        .map(|o| o.start).collect();
    all.sort();
    all
}

#[test]
fn single_event_is_replaced() {
    let event = timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    let changes = change(&event, None, Scope::All, at(&event, "2026-12-22T11:00", "2026-12-22T12:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-22T11:00"]);
    assert_eq!((changes.upsert[0].id, changes.upsert[0].version), (event.id, 3));
}
#[test]
fn this_moves_one_date() {
    let event = daily(3);
    let changes = change(&event, Some("2026-12-22T09:00"), Scope::This, at(&event, "2026-12-22T15:00", "2026-12-22T16:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T09:00", "2026-12-22T15:00", "2026-12-23T09:00"]);
}
#[test]
fn this_twice_keeps_one_exception() {
    let event = daily(3);
    let once = change(&event, Some("2026-12-22T09:00"), Scope::This, at(&event, "2026-12-22T15:00", "2026-12-22T16:00"), NEW).unwrap();
    let twice = change(&once.upsert[0], Some("2026-12-22T09:00"), Scope::This, at(&event, "2026-12-22T18:00", "2026-12-22T19:00"), NEW).unwrap();
    assert_eq!(twice.upsert[0].exceptions.len(), 1);
    assert_eq!(starts(&twice)[1], "2026-12-22T18:00");
}
#[test]
fn all_shifts_the_series_and_its_exceptions() {
    let mut event = daily(4);
    event.exceptions = vec![Exception { original: "2026-12-22T09:00".into(), details: None }];
    let changes = change(&event, Some("2026-12-23T09:00"), Scope::All, at(&event, "2026-12-23T11:30", "2026-12-23T12:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T11:30", "2026-12-23T11:30", "2026-12-24T11:30"]);
}
#[test]
fn all_from_a_moved_date_changes_only_what_was_edited() {
    let mut event = daily(3);
    let moved = at(&event, "2026-12-22T15:00", "2026-12-22T16:00");
    event.exceptions = vec![Exception { original: "2026-12-22T09:00".into(), details: Some(moved.details.clone()) }];
    let mut edit = moved;
    edit.details.title = "Bouldern".into();
    let changes = change(&event, Some("2026-12-22T09:00"), Scope::All, edit, NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T09:00", "2026-12-22T15:00", "2026-12-23T09:00"]);
    assert!(expand(&changes.upsert[0], day("2026-12-21"), day("2026-12-24"), "Europe/Berlin").unwrap().iter().all(|o| o.title.expose() == "Bouldern"));
}
#[test]
fn all_with_fixed_weekdays_replaces_the_day_that_was_moved() {
    let event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3"));
    let changes = change(&event, Some("2026-12-23T09:00"), Scope::All, at(&event, "2026-12-24T14:00", "2026-12-24T15:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T14:00", "2026-12-24T14:00", "2026-12-28T14:00"]);
}
#[test]
fn following_splits_and_keeps_the_count() {
    let event = daily(5);
    let changes = change(&event, Some("2026-12-23T09:00"), Scope::Following, at(&event, "2026-12-23T18:00", "2026-12-23T19:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T09:00", "2026-12-22T09:00", "2026-12-23T18:00", "2026-12-24T18:00", "2026-12-25T18:00"]);
    assert_eq!((changes.upsert[1].id, changes.upsert[1].version), (NEW, 0));
}
#[test]
fn following_takes_later_exceptions_along() {
    let mut event = daily(5);
    event.exceptions = vec![
        Exception { original: "2026-12-21T09:00".into(), details: None },
        Exception { original: "2026-12-24T09:00".into(), details: None },
    ];
    let changes = change(&event, Some("2026-12-23T09:00"), Scope::Following, at(&event, "2026-12-23T18:00", "2026-12-23T19:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-22T09:00", "2026-12-23T18:00", "2026-12-25T18:00"]);
}
#[test]
fn following_from_the_first_date_is_all() {
    let event = daily(3);
    let changes = change(&event, Some("2026-12-21T09:00"), Scope::Following, at(&event, "2026-12-21T18:00", "2026-12-21T19:00"), NEW).unwrap();
    assert_eq!(changes.upsert.len(), 1);
    assert_eq!(changes.upsert[0].id, event.id);
}
#[test]
fn all_day_series_can_be_split() {
    let event = all_day("2026-12-21", "2026-12-22", Some("FREQ=DAILY"));
    let changes = remove(&event, Some("2026-12-23"), Scope::Following).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21", "2026-12-22"]);
}
#[test]
fn a_series_can_become_all_day() {
    let event = daily(2);
    let mut edit = at(&event, "2026-12-21T09:00", "2026-12-21T10:00");
    edit.details.when = When::AllDay { start: day("2026-12-21"), end: day("2026-12-22") };
    let changes = change(&event, Some("2026-12-21T09:00"), Scope::All, edit, NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21", "2026-12-22"]);
}
#[test]
fn remove_covers_each_scope() {
    let event = daily(4);
    assert_eq!(starts(&remove(&event, Some("2026-12-22T09:00"), Scope::This).unwrap()), ["2026-12-21T09:00", "2026-12-23T09:00", "2026-12-24T09:00"]);
    assert_eq!(starts(&remove(&event, Some("2026-12-23T09:00"), Scope::Following).unwrap()), ["2026-12-21T09:00", "2026-12-22T09:00"]);
    assert_eq!(remove(&event, Some("2026-12-23T09:00"), Scope::All).unwrap().delete, [event.id]);
    assert_eq!(remove(&event, Some("2026-12-21T09:00"), Scope::Following).unwrap().delete, [event.id]);
}
#[test]
fn bad_events_are_refused() {
    assert!(validate(&daily(3)).is_ok());
    assert!(validate(&timed("2026-12-21T09:00", "2026-12-21T08:00", None)).is_err());
    assert!(validate(&all_day("2026-12-21", "2026-12-21", None)).is_err());
    assert!(validate(&timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=SOMETIMES"))).is_err());
    assert!(validate(&timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=SECONDLY"))).is_err());
    let mut event = daily(3);
    event.details.title = "x".repeat(2000).as_str().into();
    assert!(validate(&event).is_err());
    event = daily(3);
    event.details.when = When::Timed { start: "2026-12-21T09:00:00".parse().unwrap(), end: "2026-12-21T10:00:00".parse().unwrap(), tz: "Mars/Base".into() };
    assert!(validate(&event).is_err());
}
#[test]
fn debug_never_shows_content() {
    let text = format!("{:?}", daily(3));
    assert!(!text.contains("Klettern") && !text.contains("Halle"), "content is visible");
}
#[test]
fn json_is_stable() {
    let json = serde_json::to_value(daily(3)).unwrap();
    assert_eq!(json["when"], serde_json::json!({ "kind": "timed", "start": "2026-12-21T09:00", "end": "2026-12-21T10:00", "tz": "Europe/Berlin" }));
    assert_eq!(json["calendarId"], "00000000-0000-0000-0000-000000000009");
    assert_eq!(serde_json::from_value::<Event>(json).unwrap(), daily(3));
}
#[test]
fn an_edit_from_another_zone_keeps_the_zone_of_the_series() {
    let event = daily(3);
    let mut edit = at(&event, "2026-12-22T09:00", "2026-12-22T10:00");
    edit.details.when = When::timed("2026-12-22T05:00", "2026-12-22T06:00", "America/New_York").unwrap();
    let changes = change(&event, Some("2026-12-22T09:00"), Scope::All, edit, NEW).unwrap();
    assert_eq!(changes.upsert[0].details.when, When::timed("2026-12-21T11:00", "2026-12-21T12:00", "Europe/Berlin").unwrap());
}
#[test]
fn moving_a_series_moves_its_end_date() {
    let event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;UNTIL=20261223"));
    let changes = change(&event, Some("2026-12-21T09:00"), Scope::All, at(&event, "2026-12-22T09:00", "2026-12-22T10:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-22T09:00", "2026-12-23T09:00", "2026-12-24T09:00"]);
}
#[test]
fn one_date_moved_to_another_calendar_becomes_its_own_event() {
    let event = daily(3);
    let mut edit = at(&event, "2026-12-22T09:00", "2026-12-22T10:00");
    edit.calendar_id = Uuid::from_u128(8);
    let changes = change(&event, Some("2026-12-22T09:00"), Scope::This, edit, NEW).unwrap();
    assert_eq!(starts(&changes).len(), 3);
    assert_eq!((changes.upsert[1].calendar_id, changes.upsert[1].rule.as_ref()), (Uuid::from_u128(8), None));
}
#[test]
fn a_new_rule_starts_on_its_first_date() {
    let event = timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    let mut edit = at(&event, "2026-12-21T09:00", "2026-12-21T10:00");
    edit.rule = Some("FREQ=WEEKLY;BYDAY=TU,TH;COUNT=2".into());
    let changes = domain::create(edit, NEW).unwrap();
    assert_eq!(changes.upsert[0].details.when, When::timed("2026-12-22T09:00", "2026-12-22T10:00", "Europe/Berlin").unwrap());
    assert_eq!(starts(&changes), ["2026-12-22T09:00", "2026-12-24T09:00"]);
}
#[test]
fn removing_the_last_date_removes_the_series() {
    let once = remove(&daily(2), Some("2026-12-21T09:00"), Scope::This).unwrap();
    assert_eq!(remove(&once.upsert[0], Some("2026-12-22T09:00"), Scope::This).unwrap().delete.len(), 1);
}
#[test]
fn a_rule_without_any_date_ends_quickly() {
    assert!(validate(&timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30"))).is_err());
}
#[test]
fn a_monthly_series_follows_the_day_it_was_dropped_on() {
    let mut event = timed("2026-03-01T09:00", "2026-03-01T10:00", Some("FREQ=MONTHLY;COUNT=6"));
    event.exceptions = vec![
        Exception { original: "2026-05-01T09:00".into(), details: None },
        Exception { original: "2026-06-01T09:00".into(), details: None },
    ];
    let changes = change(&event, Some("2026-04-01T09:00"), Scope::All, at(&event, "2026-03-31T09:00", "2026-03-31T10:00"), NEW).unwrap();
    let next = &changes.upsert[0];
    let starts: Vec<_> = expand(next, day("2026-01-01"), day("2027-12-31"), "Europe/Berlin").unwrap().into_iter().map(|o| o.start).collect();
    assert_eq!(starts, ["2026-03-31T09:00", "2026-07-31T09:00", "2026-08-31T09:00", "2026-10-31T09:00", "2026-12-31T09:00"]);
    assert_eq!(next.exceptions.len(), 1);
}
#[test]
fn a_new_time_keeps_the_last_day_of_a_series() {
    let late = timed("2026-12-28T21:00", "2026-12-28T22:00", Some("FREQ=DAILY;UNTIL=20261231"));
    let changes = change(&late, Some("2026-12-29T21:00"), Scope::All, at(&late, "2026-12-29T08:00", "2026-12-29T09:00"), NEW).unwrap();
    assert_eq!(starts(&changes).last().unwrap(), "2026-12-31T08:00");
    let early = timed("2026-12-28T09:00", "2026-12-28T10:00", Some("FREQ=DAILY;UNTIL=20261231"));
    let changes = change(&early, Some("2026-12-29T09:00"), Scope::All, at(&early, "2026-12-29T23:00", "2026-12-29T23:30"), NEW).unwrap();
    assert_eq!(starts(&changes).last().unwrap(), "2026-12-31T23:00");
}
#[test]
fn a_new_title_does_not_move_a_series_in_the_spring_gap() {
    let event = timed("2026-03-27T02:30", "2026-03-27T03:00", Some("FREQ=DAILY;COUNT=5"));
    let mut edit = at(&event, "2026-03-29T03:30", "2026-03-29T04:00");
    edit.details.title = "Backup".into();
    let changes = change(&event, Some("2026-03-29T02:30"), Scope::All, edit, NEW).unwrap();
    assert_eq!(changes.upsert[0].details.when, event.details.when);
}

/// Moves the date `from` of a series on 9:00 to `to` and returns the days it then has.
fn moved_days(first: &str, rule: &str, from: &str, to: &str) -> (Event, Vec<String>) {
    let time = |day: &str, hour| format!("{day}T{hour}:00");
    let event = timed(&time(first, "09"), &time(first, "10"), Some(rule));
    let changes = change(&event, Some(&time(from, "09")), Scope::All, at(&event, &time(to, "09"), &time(to, "10")), NEW).unwrap();
    (changes.upsert[0].clone(), starts(&changes).iter().map(|start| start[5..10].to_owned()).collect())
}
#[test]
fn moving_a_weekday_moves_it_in_every_week() {
    let (event, days) = moved_days("2026-12-21", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=4", "2027-01-06", "2027-01-08");
    assert_eq!((event.rule.as_deref(), days), (Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;COUNT=4"), vec!["12-21".into(), "12-25".into(), "01-04".into(), "01-08".into()]));
    // The first date can become the later one of its week.
    assert_eq!(moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3", "2026-12-21", "2026-12-24").1, ["12-23", "12-24", "12-31"]);
}
#[test]
fn moving_a_weekday_onto_another_one_of_the_series_joins_them() {
    let (event, days) = moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=6", "2026-12-23", "2026-12-24");
    assert_eq!((event.rule.as_deref(), days), (Some("FREQ=WEEKLY;BYDAY=MO,TU,TH,FR;COUNT=5"), ["12-21", "12-22", "12-24", "12-25", "12-28"].map(String::from).into()));
    assert_eq!(moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20261231", "2026-12-21", "2026-12-23").1, ["12-23", "12-30"]);
}
#[test]
fn what_was_changed_on_a_joined_day_does_not_hide_the_other_one() {
    let mut event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4"));
    event.exceptions = vec![Exception { original: "2026-12-28T09:00".into(), details: None }];
    let changes = change(&event, Some("2026-12-21T09:00"), Scope::All, at(&event, "2026-12-23T09:00", "2026-12-23T10:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-23T09:00", "2026-12-30T09:00"]);
}
#[test]
fn joining_from_here_on_leaves_no_double_date() {
    let event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6"));
    let onto = |from: &str, to: &str| {
        let edit = at(&event, &format!("{to}T11:00"), &format!("{to}T12:00"));
        change(&event, Some(&format!("{from}T09:00")), Scope::Following, edit, NEW).unwrap()
    };
    assert_eq!(starts(&onto("2026-12-30", "2026-12-28")), ["2026-12-21T09:00", "2026-12-23T09:00", "2026-12-28T11:00", "2027-01-04T11:00"]);
    let whole = onto("2026-12-23", "2026-12-21");
    assert_eq!(starts(&whole), ["2026-12-21T11:00", "2026-12-28T11:00", "2027-01-04T11:00"]);
    assert_eq!((whole.upsert.len(), whole.upsert[0].id, whole.upsert[0].version), (1, event.id, event.version));
}
#[test]
fn moving_from_here_on_leaves_the_dates_in_between_alone() {
    let from_friday = |rule: &str, to: &str| {
        let event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some(rule));
        let changes = change(&event, Some("2026-12-25T09:00"), Scope::Following, at(&event, &format!("{to}T11:00"), &format!("{to}T12:00")), NEW).unwrap();
        starts(&changes).iter().map(|start| start[5..13].to_owned()).collect::<Vec<_>>()
    };
    let workdays = "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=10";
    assert_eq!(from_friday(workdays, "2026-12-23"), ["12-21T09", "12-22T09", "12-23T11", "12-24T09", "12-28T11", "12-29T11", "12-30T11", "12-31T11"]);
    assert_eq!(from_friday("FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=5", "2026-12-22"), ["12-21T09", "12-22T11", "12-23T09", "12-28T11", "12-30T11"]);
    // Without an end it goes on like that.
    let endless = from_friday("FREQ=WEEKLY;BYDAY=MO,WE,FR", "2026-12-21");
    assert_eq!(endless[..4], ["12-21T11", "12-23T09", "12-28T11", "12-30T11"]);
}
#[test]
fn a_date_dropped_onto_a_cancelled_one_is_there() {
    let mut event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4"));
    event.exceptions = ["2026-12-23T09:00", "2026-12-30T09:00"].map(|original| Exception { original: original.into(), details: None }).into();
    let changes = change(&event, Some("2026-12-21T09:00"), Scope::All, at(&event, "2026-12-23T11:00", "2026-12-23T12:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-23T11:00"]);
}
#[test]
fn a_new_time_across_the_midnight_of_another_zone_keeps_every_weekday() {
    let when = When::timed("2026-12-14T20:00", "2026-12-14T21:00", "America/New_York").unwrap();
    let days = |rule: &str, from: &str, to: &str| {
        let event = event(when.clone(), Some(rule));
        let changes = change(&event, Some(&format!("{from}T20:00")), Scope::All, at(&event, &format!("{to}T08:00"), &format!("{to}T09:00")), NEW).unwrap();
        starts(&changes).iter().map(|start| start[5..13].to_owned()).collect::<Vec<_>>()
    };
    // Seen from Berlin, Tuesday to Saturday at 2:00 becomes Tuesday to Saturday at 8:00.
    let workdays = "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=6";
    assert_eq!(days(workdays, "2026-12-15", "2026-12-16"), ["12-15T08", "12-16T08", "12-17T08", "12-18T08", "12-19T08", "12-22T08"]);
    // Wednesday joins Thursday.
    assert_eq!(days(workdays, "2026-12-15", "2026-12-17"), ["12-15T08", "12-17T08", "12-18T08", "12-19T08", "12-22T08"]);
    // Sunday evening there is Monday here, two weeks apart from the next.
    assert_eq!(days("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU;COUNT=4", "2026-12-14", "2026-12-15"), ["12-15T08", "12-21T08", "12-29T08", "01-04T08"]);
}
#[test]
fn moving_the_last_weekday_forward_keeps_the_others_of_the_last_week() {
    assert_eq!(moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,WE,FR;UNTIL=20261225T080000Z", "2026-12-25", "2026-12-22").1, ["12-21", "12-22", "12-23"]);
}
#[test]
fn a_series_of_another_zone_follows_across_its_midnight() {
    let new_york = |start: &str, end: &str| When::timed(start, end, "America/New_York").unwrap();
    let moved = |rule: &str| {
        let event = event(new_york("2026-12-15T20:00", "2026-12-15T21:00"), Some(rule));
        // From 2:00 to 8:00 on the same day in Berlin is from the 15th to the 16th in New York.
        change(&event, Some("2026-12-15T20:00"), Scope::All, at(&event, "2026-12-16T08:00", "2026-12-16T09:00"), NEW)
    };
    for (rule, next) in [
        ("FREQ=MONTHLY;BYMONTHDAY=15;COUNT=2", "2027-01-16T08:00"),
        ("FREQ=WEEKLY;BYDAY=TU;COUNT=2", "2026-12-23T08:00"),
        ("FREQ=DAILY;UNTIL=20261216", "2026-12-17T08:00"),
    ] {
        assert_eq!(starts(&moved(rule).unwrap()), ["2026-12-16T08:00", next], "{rule}");
    }
    let yearly = moved("FREQ=YEARLY;BYMONTH=12;BYMONTHDAY=15").unwrap();
    assert_eq!(yearly.upsert[0].details.when, new_york("2026-12-16T02:00", "2026-12-16T03:00"));
}
#[test]
fn a_rule_with_fixed_days_takes_a_new_time_but_no_other_day() {
    let event = timed("2026-12-15T09:00", "2026-12-15T10:00", Some("FREQ=MONTHLY;BYMONTHDAY=1,15;COUNT=2"));
    let to = |start: &str, end: &str| change(&event, Some("2026-12-15T09:00"), Scope::All, at(&event, start, end), NEW);
    assert_eq!(starts(&to("2026-12-15T11:00", "2026-12-15T12:00").unwrap()), ["2026-12-15T11:00", "2027-01-01T11:00"]);
    assert_eq!(to("2026-12-16T11:00", "2026-12-16T12:00"), Err(domain::Error::FixedDays));
}
#[test]
fn moving_a_weekday_to_the_next_week_takes_the_series_along() {
    assert_eq!(moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3", "2026-12-23", "2026-12-29").1, ["12-28", "12-29", "01-04"]);
}
#[test]
fn moving_a_weekday_keeps_the_last_date() {
    assert_eq!(moved_days("2026-12-21", "FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20261230", "2026-12-23", "2026-12-24").1, ["12-21", "12-24", "12-28", "12-31"]);
}
#[test]
fn moving_the_fourth_wednesday_of_the_month_keeps_the_pattern() {
    let (event, days) = moved_days("2026-12-23", "FREQ=MONTHLY;BYDAY=4WE;COUNT=2", "2027-01-27", "2027-01-19");
    assert_eq!((event.rule.as_deref(), days), (Some("FREQ=MONTHLY;BYDAY=3TU;COUNT=2"), vec!["12-15".into(), "01-19".into()]));
    let (event, days) = moved_days("2026-12-25", "FREQ=MONTHLY;BYDAY=-1FR;COUNT=2", "2026-12-25", "2026-12-28");
    assert_eq!((event.rule.as_deref(), days), (Some("FREQ=MONTHLY;BYDAY=-1MO;COUNT=2"), vec!["12-28".into(), "01-25".into()]));
}
#[test]
fn cancelled_dates_follow_their_weekday() {
    let mut event = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4"));
    event.exceptions = ["2026-12-28T09:00", "2026-12-30T09:00"].map(|original| Exception { original: original.into(), details: None }).into();
    let changes = change(&event, Some("2026-12-23T09:00"), Scope::All, at(&event, "2026-12-24T09:00", "2026-12-24T10:00"), NEW).unwrap();
    assert_eq!(starts(&changes), ["2026-12-21T09:00", "2026-12-24T09:00"]);
}

/// Gives a series on 9:00 a new rule while its date `from` is open and returns the days it then has.
fn days_with_rule(first: &str, old: &str, from: &str, new: &str) -> Vec<String> {
    let time = |day: &str, hour| format!("{day}T{hour}:00");
    let event = timed(&time(first, "09"), &time(first, "10"), Some(old));
    let edit = Edit { rule: Some(new.into()), ..at(&event, &time(from, "09"), &time(from, "10")) };
    let changes = change(&event, Some(&time(from, "09")), Scope::All, edit, NEW).unwrap();
    starts(&changes).iter().map(|start| start[5..10].to_owned()).collect()
}
#[test]
fn a_new_rule_for_all_dates_means_the_date_that_was_open() {
    assert_eq!(days_with_rule("2026-12-23", "FREQ=WEEKLY;BYDAY=MO,WE", "2026-12-28", "FREQ=WEEKLY;COUNT=2"), ["12-28", "01-04"]);
    assert_eq!(days_with_rule("2026-12-01", "FREQ=DAILY", "2026-12-23", "FREQ=MONTHLY;COUNT=2"), ["12-23", "01-23"]);
}
#[test]
fn a_new_rule_with_an_interval_keeps_the_date_that_was_open() {
    assert_eq!(days_with_rule("2026-12-21", "FREQ=DAILY", "2026-12-29", "FREQ=WEEKLY;INTERVAL=2;COUNT=2"), ["12-29", "01-12"]);
    assert_eq!(days_with_rule("2026-12-21", "FREQ=DAILY", "2026-12-28", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=2"), ["12-28", "12-30"]);
    assert_eq!(days_with_rule("2026-12-21", "FREQ=DAILY", "2026-12-24", "FREQ=DAILY;INTERVAL=2;COUNT=2"), ["12-22", "12-24"]);
}
#[test]
fn a_new_rule_without_an_interval_is_refused() {
    let event = daily(3);
    let edit = Edit { rule: Some("FREQ=WEEKLY;INTERVAL=0".into()), ..at(&event, "2026-12-22T09:00", "2026-12-22T10:00") };
    assert!(change(&event, Some("2026-12-22T09:00"), Scope::All, edit, NEW).is_err());
}

#[test]
fn a_series_is_seen_as_its_first_date() {
    let mut event = daily(3);
    event.details.title = "Weekly".into();
    let changed = |title: &str, start: &str| {
        let mut details = at(&event, start, &start.replace("T09", "T10")).details;
        (details.title, details.private) = (title.into(), title == "Retro");
        Some(details)
    };
    event.exceptions = vec![
        Exception { original: "2026-12-21T09:00".into(), details: changed("Kickoff", "2026-12-21T09:00") },
        Exception { original: "2026-12-22T09:00".into(), details: changed("Retro", "2026-12-22T09:00") },
    ];
    let mut details = date_of(&event, None).unwrap();
    details.reminders = vec![5];
    let edit = Edit { details, rule: event.rule.clone(), calendar_id: event.calendar_id, task: None, call: None, own_zone: false };
    let next = change(&event, None, Scope::All, edit, NEW).unwrap().upsert.remove(0);
    let seen: Vec<_> = next.exceptions.iter().map(|one| one.details.as_ref().unwrap()).map(|one| (one.title.expose(), one.private, one.reminders.clone())).collect();
    assert_eq!(seen, [("Kickoff", false, vec![5]), ("Retro", true, vec![5])]);
    assert_eq!((next.details.title.expose(), next.details.reminders.clone()), ("Weekly", vec![5]));
    // However the date is written.
    assert!(date_of(&event, Some("2026-12-22T9:00")).map_or(true, |one| one.private));
    event.exceptions[0].details = None;
    assert_eq!(date_of(&event, None).unwrap().title.expose(), "Weekly");
    assert!(date_of(&event, Some("2026-12-21T09:00")).is_err());
}
