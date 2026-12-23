use chrono::{DateTime, TimeZone, Utc};
use recur::expand;

fn starts(rule: &str, start: &str, tz: &str) -> Vec<String> {
    let from = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap().timestamp_millis();
    let to = Utc.with_ymd_and_hms(2031, 1, 1, 0, 0, 0).unwrap().timestamp_millis();
    expand(rule, start, tz, 60, from, to)
        .unwrap()
        .iter()
        .map(|o| DateTime::from_timestamp_millis(o.start_utc_ms).unwrap().format("%Y-%m-%dT%H:%MZ").to_string())
        .collect()
}

#[test]
fn weekly_keeps_local_time_across_spring_change() {
    assert_eq!(starts("FREQ=WEEKLY;COUNT=2", "2026-03-23T09:00", "Europe/Berlin"), ["2026-03-23T08:00Z", "2026-03-30T07:00Z"]);
}
#[test]
fn missing_local_time_uses_offset_before_the_gap() {
    assert_eq!(
        starts("FREQ=DAILY;COUNT=3", "2026-03-28T02:30", "Europe/Berlin"),
        ["2026-03-28T01:30Z", "2026-03-29T01:30Z", "2026-03-30T00:30Z"]
    );
}
#[test]
fn repeated_local_time_uses_the_first_one() {
    assert_eq!(starts("FREQ=DAILY;COUNT=2", "2026-10-24T02:30", "Europe/Berlin"), ["2026-10-24T00:30Z", "2026-10-25T00:30Z"]);
}
#[test]
fn last_weekday_of_month() {
    assert_eq!(
        starts("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3", "2026-01-30T09:00", "Europe/Berlin"),
        ["2026-01-30T08:00Z", "2026-02-27T08:00Z", "2026-03-31T07:00Z"]
    );
}
#[test]
fn leap_day_yearly() {
    assert_eq!(
        starts("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;COUNT=2", "2024-02-29T09:00", "Europe/Berlin"),
        ["2024-02-29T08:00Z", "2028-02-29T08:00Z"]
    );
}
#[test]
fn until_in_utc_is_inclusive() {
    assert_eq!(starts("FREQ=WEEKLY;UNTIL=20260330T070000Z", "2026-03-23T09:00", "Europe/Berlin").len(), 2);
}
#[test]
fn unknown_zone_is_an_error() {
    assert!(expand("FREQ=DAILY;COUNT=1", "2026-01-01T09:00", "Mars/Base", 60, 0, i64::MAX).is_err());
}
