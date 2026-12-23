mod common;
use common::*;
use domain::{Event, Exception, When, merge};

fn series() -> Event {
    timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;COUNT=5"))
}
fn with(event: &Event, change: impl Fn(&mut Event)) -> Event {
    let mut next = event.clone();
    change(&mut next);
    next
}
fn cancel(event: &Event, date: &str) -> Event {
    with(event, |e| e.exceptions.push(Exception { original: date.into(), details: None }))
}
fn moved(event: &Event, start: &str, end: &str) -> Event {
    with(event, |e| e.details.when = When::timed(start, end, "Europe/Berlin").unwrap())
}

#[test]
fn different_fields_both_stay() {
    let base = timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    let mine = with(&base, |e| e.details.notes = "bring slides".into());
    let theirs = with(&moved(&base, "2026-12-22T09:00", "2026-12-22T10:00"), |e| e.version = 9);
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    let event = merged.event.unwrap();
    assert!(!merged.conflict);
    assert_eq!((event.details.notes.expose(), &event.details.when, event.version), ("bring slides", &theirs.details.when, 9));
}
#[test]
fn the_same_field_is_a_conflict_unless_both_agree() {
    let base = timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    let mine = with(&base, |e| e.details.title = "mine".into());
    let theirs = with(&base, |e| e.details.title = "theirs".into());
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    assert!(merged.conflict);
    assert_eq!(merged.event.unwrap().details.title.expose(), "mine");
    let echo = with(&mine, |e| e.version = 9);
    let merged = merge(Some(&base), Some(&mine), Some(&echo));
    assert_eq!((merged.event, merged.conflict), (Some(echo), false));
}
#[test]
fn start_and_end_are_one_field() {
    let base = timed("2026-12-21T09:00", "2026-12-21T10:00", None);
    let mine = moved(&base, "2026-12-21T08:00", "2026-12-21T10:00");
    let theirs = moved(&base, "2026-12-21T09:00", "2026-12-21T12:00");
    assert!(merge(Some(&base), Some(&mine), Some(&theirs)).conflict);
}
#[test]
fn deleting_asks_only_when_the_other_side_changed_something() {
    let base = series();
    let edited = with(&base, |e| e.details.title = "new".into());
    let seen = with(&base, |e| e.version = 9);
    let check = |mine, theirs, event: Option<&Event>, conflict| {
        let merged = merge(Some(&base), mine, theirs);
        assert_eq!((merged.event.as_ref(), merged.conflict), (event, conflict));
    };
    check(None, Some(&seen), None, false);
    check(None, Some(&edited), None, true);
    check(Some(&edited), None, Some(&edited), true);
    check(Some(&seen), None, None, false);
    check(None, None, None, false);
    let new = merge(None, Some(&edited), None);
    assert_eq!((new.event, new.conflict), (Some(edited), false));
}
#[test]
fn changed_dates_of_a_series_merge_by_date() {
    let base = series();
    let merged = merge(Some(&base), Some(&cancel(&base, "2026-12-22T09:00")), Some(&cancel(&base, "2026-12-23T09:00")));
    assert!(!merged.conflict);
    assert_eq!(merged.event.unwrap().exceptions.len(), 2);

    let mut late = cancel(&base, "2026-12-22T09:00");
    late.exceptions[0].details = Some(moved(&base, "2026-12-22T15:00", "2026-12-22T16:00").details);
    assert!(merge(Some(&base), Some(&cancel(&base, "2026-12-22T09:00")), Some(&late)).conflict);
}
#[test]
fn a_cancelled_date_does_not_get_lost_when_the_series_moved() {
    let base = series();
    let theirs = moved(&base, "2026-12-21T11:00", "2026-12-21T12:00");
    let mine = cancel(&base, "2026-12-22T09:00");
    for merged in [merge(Some(&base), Some(&mine), Some(&theirs)), merge(Some(&base), Some(&theirs), Some(&mine))] {
        let event = merged.event.unwrap();
        assert_eq!((merged.conflict, &event.details.when), (false, &theirs.details.when));
        assert_eq!(event.exceptions, cancel(&base, "2026-12-22T11:00").exceptions);
    }
    // There is no such date any more.
    let weekly = with(&base, |e| e.rule = Some("FREQ=WEEKLY;COUNT=5".into()));
    assert!(merge(Some(&base), Some(&mine), Some(&weekly)).conflict);
    let renamed = with(&base, |e| e.details.title = "new".into());
    let merged = merge(Some(&base), Some(&renamed), Some(&theirs));
    assert!(!merged.conflict);
    assert_eq!(merged.event.unwrap().details.when, theirs.details.when);
}
