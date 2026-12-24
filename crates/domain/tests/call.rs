mod common;

use chrono::DateTime;
use common::timed;
use domain::{Call, Details, Edit, Event, Owner, Reading, Scope, change, create, merge, read, same_content, validate, write};
use uuid::Uuid;

fn owner() -> Owner {
    Owner { tz: "Europe/Berlin".into(), addresses: vec!["kim@example.com".into()], mark: "m".into(), calendars: vec![] }
}
fn plain() -> Event {
    let event = timed("2027-01-15T10:00", "2027-01-15T11:00", None);
    Event { details: Details { location: "".into(), ..event.details.clone() }, ..event }
}
fn asking() -> Event {
    Event { call: Some(Call::Meet), ..plain() }
}
fn linked() -> Event {
    let event = plain();
    Event { details: Details { location: "https://meet.google.com/abc-defg-hij".into(), ..event.details.clone() }, ..event }
}
fn edit(event: &Event) -> Edit {
    Edit { details: event.details.clone(), rule: event.rule.clone(), calendar_id: event.calendar_id, task: None, call: event.call, own_zone: false }
}

#[test]
fn a_call_goes_into_the_text_and_back() {
    let now = DateTime::UNIX_EPOCH;
    let back = |raw: &str| match read(raw, asking().id, asking().calendar_id, &owner()) {
        Reading::Event(event) => *event,
        _ => panic!("no event"),
    };
    let new = write(&asking(), None, None, &owner(), now).unwrap();
    assert_eq!(back(&new).call, Some(Call::Meet));
    // Also for an event that is there already, and it goes again.
    let old = write(&plain(), None, None, &owner(), now).unwrap();
    let asks = write(&asking(), Some(&old), None, &owner(), now).unwrap();
    assert_eq!(back(&asks).call, Some(Call::Meet));
    assert_eq!(back(&write(&plain(), Some(&asks), None, &owner(), now).unwrap()).call, None);
    assert!(!same_content(&plain(), &asking()));
}

#[test]
fn the_link_takes_the_place_of_the_wish() {
    let merged = merge(Some(&asking()), Some(&asking()), Some(&linked()));
    assert_eq!((merged.event, merged.conflict), (Some(linked()), false));
    // Renamed while the provider made it.
    let mine = Event { details: Details { title: "Neu".into(), ..asking().details }, ..asking() };
    let merged = merge(Some(&asking()), Some(&mine), Some(&linked())).event.unwrap();
    assert_eq!((merged.call, merged.details.title.expose(), &merged.details.location), (None, "Neu", &linked().details.location));
    // Someone else named a place meanwhile.
    let merged = merge(Some(&plain()), Some(&asking()), Some(&linked())).event.unwrap();
    assert!(merged.call.is_none() && validate(&merged).is_ok());
}

#[test]
fn a_place_counts_more_than_a_wish() {
    assert!(validate(&Event { call: Some(Call::Teams), ..linked() }).is_err());
    let made = create(Edit { call: Some(Call::Teams), ..edit(&linked()) }, Uuid::from_u128(2)).unwrap();
    assert_eq!(made.upsert[0].call, None);
    let changed = change(&plain(), None, Scope::All, edit(&asking()), Uuid::from_u128(2)).unwrap();
    assert_eq!(changed.upsert[0].call, Some(Call::Meet));
}
