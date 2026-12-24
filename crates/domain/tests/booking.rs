mod common;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use common::{all_day, timed};
use domain::{Offer, Schedule, Visitor, slots, taken};
use uuid::Uuid;

fn utc(text: &str) -> DateTime<Utc> {
    format!("{text}:00Z").parse().unwrap()
}
/// Monday to Friday from nine to twelve.
fn schedule() -> Schedule {
    let mut weekly: [Vec<[u16; 2]>; 7] = Default::default();
    weekly[..5].fill(vec![[540, 720]]);
    Schedule { id: Uuid::from_u128(1), name: "Arbeit".into(), tz: "Europe/Berlin".into(), weekly, days: BTreeMap::new() }
}
fn offer() -> Offer {
    Offer {
        id: Uuid::from_u128(2), slug: "gespraech".into(), title: "Gespräch".into(), description: "".into(), location: "".into(),
        minutes: 60, step: 60, before: 0, after: 0, notice: 0, ahead: 365, per_day: None, confirm: false, active: true,
        schedule_id: Uuid::from_u128(1), calendar_id: Some(Uuid::from_u128(9)),
    }
}
/// The free starts between two moments, as seen long before.
fn free(offer: &Offer, schedule: &Schedule, busy: &[(DateTime<Utc>, DateTime<Utc>)], from: &str, to: &str) -> Vec<String> {
    show(slots(offer, schedule, busy, &[], utc("2026-03-01T00:00"), (utc(from), utc(to))).unwrap())
}
fn show(found: Vec<DateTime<Utc>>) -> Vec<String> {
    found.iter().map(|at| at.format("%dT%H:%M").to_string()).collect()
}

#[test]
fn offers_the_hours_of_the_week() {
    // Friday to Monday.
    assert_eq!(free(&offer(), &schedule(), &[], "2026-03-06T00:00", "2026-03-10T00:00"), ["06T08:00", "06T09:00", "06T10:00", "09T08:00", "09T09:00", "09T10:00"]);
    let half = Offer { step: 30, ..offer() };
    assert_eq!(free(&half, &schedule(), &[], "2026-03-06T00:00", "2026-03-07T00:00"), ["06T08:00", "06T08:30", "06T09:00", "06T09:30", "06T10:00"]);
    assert_eq!(free(&offer(), &schedule(), &[], "2026-03-06T08:30", "2026-03-06T10:00"), ["06T09:00"], "only starts inside the range");
}

#[test]
fn one_day_can_differ() {
    let mut plan = schedule();
    plan.days.insert("2026-03-06".parse().unwrap(), vec![]);
    plan.days.insert("2026-03-07".parse().unwrap(), vec![[600, 660], [1380, 1440]]);
    assert_eq!(free(&offer(), &plan, &[], "2026-03-06T00:00", "2026-03-08T00:00"), ["07T09:00", "07T22:00"]);
}

#[test]
fn keeps_the_clock_when_it_changes() {
    let mut plan = schedule();
    plan.weekly[6] = vec![[60, 300]];
    // On 29 March the hour from two to three does not exist, on 25 October it comes twice.
    assert_eq!(free(&offer(), &plan, &[], "2026-03-28T12:00", "2026-03-30T12:00"), ["29T00:00", "29T01:00", "29T02:00", "30T07:00", "30T08:00", "30T09:00"]);
    assert_eq!(free(&offer(), &plan, &[], "2026-10-24T12:00", "2026-10-25T12:00"), ["24T23:00", "25T00:00", "25T01:00", "25T02:00", "25T03:00"]);
}

#[test]
fn leaves_out_what_is_taken() {
    let day = ("2026-03-06T00:00", "2026-03-07T00:00");
    let busy = |event: &domain::Event| taken(event, "Europe/Berlin", utc(day.0), utc(day.1)).unwrap();
    let meeting = busy(&timed("2026-03-06T10:00", "2026-03-06T11:00", None));
    assert_eq!(free(&offer(), &schedule(), &meeting, day.0, day.1), ["06T08:00", "06T10:00"]);
    let padded = |before, after| free(&Offer { before, after, ..offer() }, &schedule(), &meeting, day.0, day.1);
    assert_eq!(padded(15, 0), ["06T08:00"]);
    assert_eq!(padded(0, 15), ["06T10:00"]);
    // The whole day in the zone of the schedule, although it begins on the day before in UTC.
    let holiday = busy(&all_day("2026-03-06", "2026-03-07", None));
    assert_eq!(holiday, [(utc("2026-03-05T23:00"), utc("2026-03-06T23:00"))]);
    assert!(free(&offer(), &schedule(), &holiday, day.0, day.1).is_empty());
    let mut away = timed("2026-03-06T10:00", "2026-03-06T11:00", None);
    away.details.free = true;
    assert!(busy(&away).is_empty());
}

#[test]
fn respects_notice_window_and_daily_limit() {
    let range = (utc("2026-03-05T00:00"), utc("2026-03-12T00:00"));
    let now = utc("2026-03-05T08:30");
    let find = |offer: &Offer, booked: &[DateTime<Utc>]| show(slots(offer, &schedule(), &[], booked, now, range).unwrap());
    assert_eq!(find(&Offer { ahead: 1, ..offer() }, &[]), ["05T09:00", "05T10:00", "06T08:00", "06T09:00", "06T10:00"]);
    assert_eq!(find(&Offer { ahead: 1, notice: 24 * 60, ..offer() }, &[]), ["06T09:00", "06T10:00"]);
    let limited = Offer { ahead: 1, per_day: Some(1), ..offer() };
    assert_eq!(find(&limited, &[utc("2026-03-06T08:00")]), ["05T09:00", "05T10:00"]);
    assert!(find(&Offer { active: false, ..offer() }, &[]).is_empty());
}

#[test]
fn refuses_what_makes_no_sense() {
    assert!(schedule().validate().is_ok() && offer().validate().is_ok());
    for hours in [vec![[600, 600]], vec![[600, 1441]], vec![[600, 700], [650, 800]], vec![[600, 700], [700, 800]]] {
        assert!(Schedule { weekly: [hours, vec![], vec![], vec![], vec![], vec![], vec![]], ..schedule() }.validate().is_err());
    }
    assert!(Schedule { tz: "Mond".into(), ..schedule() }.validate().is_err());
    for wrong in [
        Offer { minutes: 0, ..offer() }, Offer { step: 0, ..offer() }, Offer { ahead: 0, ..offer() }, Offer { per_day: Some(0), ..offer() },
        Offer { slug: "Mit Leer".into(), ..offer() }, Offer { slug: "-a".into(), ..offer() }, Offer { title: " ".into(), ..offer() }, Offer { before: 9999, ..offer() },
    ] {
        assert!(wrong.validate().is_err(), "{wrong:?}");
    }
    let visitor = |name: &str, email: &str| Visitor { name: name.into(), email: email.into(), notes: "".into(), tz: "Asia/Tokyo".into(), lang: Default::default() }.checked();
    let fine = visitor(" Ada ", " Ada@Example.com ").unwrap();
    assert_eq!((fine.name.expose(), fine.email.expose()), ("Ada", "ada@example.com"));
    for (name, email) in [("", "a@example.com"), ("Ada", "nichts"), ("A\nB", "a@example.com")] {
        assert!(visitor(name, email).is_err());
    }
}
