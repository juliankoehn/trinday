#![allow(dead_code)]
use chrono::NaiveDate;
use domain::{Details, Event, When};
use uuid::Uuid;

pub fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}
pub fn event(when: When, rule: Option<&str>) -> Event {
    Event {
        id: Uuid::from_u128(1),
        calendar_id: Uuid::from_u128(9),
        details: Details { title: "Klettern".into(), location: "Halle".into(), notes: "".into(), reminders: vec![], color: None, free: false, private: false, guests: vec![], answer: None, when },
        rule: rule.map(Into::into),
        exceptions: vec![],
        task: None,
        locked: None,
        organizer: None,
        call: None,
        version: 3,
    }
}
pub fn timed(start: &str, end: &str, rule: Option<&str>) -> Event {
    event(When::timed(start, end, "Europe/Berlin").unwrap(), rule)
}
pub fn all_day(start: &str, end: &str, rule: Option<&str>) -> Event {
    event(When::AllDay { start: day(start), end: day(end) }, rule)
}
