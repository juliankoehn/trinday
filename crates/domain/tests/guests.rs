mod common;

use chrono::{TimeZone, Utc};
use common::timed;
use domain::{Answer, Details, Edit, Error, Event, Exception, Guest, Lock, Owner, Person, Reading, Scope, change, create, merge, only_answers, read, reminders, respond, settle, write};
use uuid::Uuid;

fn owner() -> Owner {
    Owner { tz: "Europe/Berlin".into(), addresses: vec!["ich@example.com".into(), "alias@example.com".into()] }
}
fn guest(email: &str, optional: bool, answer: Answer) -> Guest {
    Guest { email: email.into(), name: "".into(), optional, answer }
}
fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 8, 0, 0).unwrap()
}
fn text(more: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:u1\nDTSTART;TZID=Europe/Berlin:20261223T090000\nDTEND;TZID=Europe/Berlin:20261223T100000\nSUMMARY:Runde\nSEQUENCE:3\n{more}END:VEVENT\nEND:VCALENDAR\n")
}
fn open(text: &str) -> Event {
    let Reading::Event(event) = read(text, Uuid::from_u128(1), Uuid::from_u128(9), &owner()) else { panic!("not an event") };
    *event
}
fn unfold(text: &str) -> String {
    text.replace("\r\n ", "")
}
fn save(event: &Event, raw: &str) -> String {
    unfold(&write(event, Some(raw), None, &owner(), now()).unwrap())
}
fn edit(event: &Event, details: Details) -> Edit {
    Edit { details, rule: event.rule.clone(), calendar_id: event.calendar_id, task: None, own_zone: true }
}

const INVITED: &str = "ORGANIZER;CN=\"Kim; Chefin\":MAILTO:Kim@Example.com\nATTENDEE;PARTSTAT=ACCEPTED;ROLE=CHAIR:mailto:kim@example.com\nATTENDEE;CN=Ich;RSVP=TRUE;PARTSTAT=NEEDS-ACTION;X-KEEP=1:MAILTO:Alias@example.com\nATTENDEE;CN=Lou;ROLE=OPT-PARTICIPANT;PARTSTAT=DECLINED:mailto:lou@example.com\n";
const MINE: &str = "ORGANIZER:mailto:ich@example.com\nATTENDEE;PARTSTAT=ACCEPTED:mailto:ich@example.com\nATTENDEE;CN=Lou;PARTSTAT=TENTATIVE;X-KEEP=1:mailto:lou@example.com\n";

#[test]
fn reads_an_invitation() {
    let event = open(&text(INVITED));
    assert_eq!(event.locked, Some(Lock::Invitation));
    assert_eq!(event.organizer, Some(Person { email: "kim@example.com".into(), name: "Kim; Chefin".into() }));
    assert_eq!(event.details.answer, Some(Answer::Open));
    assert_eq!(event.details.guests, [Guest { name: "Lou".into(), ..guest("lou@example.com", true, Answer::Declined) }]);
}

#[test]
fn reads_an_own_event_with_guests() {
    let event = open(&text(MINE));
    assert_eq!((event.locked, event.organizer.is_none(), event.details.answer), (None, true, None));
    assert_eq!(event.details.guests, [Guest { name: "Lou".into(), ..guest("lou@example.com", false, Answer::Tentative) }]);
}

#[test]
fn only_looks_at_what_others_arranged() {
    for guests in ["ATTENDEE:mailto:lou@example.com\n", "ORGANIZER:mailto:kim@example.com\nATTENDEE:mailto:lou@example.com\n"] {
        assert_eq!(open(&text(guests)).locked, Some(Lock::Guests));
    }
    let nameless = open(&text(&format!("{MINE}ATTENDEE:urn:uuid:77\n")));
    assert_eq!(nameless.locked, Some(Lock::Format));
}

#[test]
fn an_answer_changes_nothing_else() {
    let raw = text(INVITED);
    let event = respond(&open(&raw), None, Answer::Accepted).unwrap();
    let saved = save(&event, &raw);
    let line = saved.lines().find(|line| line.to_lowercase().contains("alias@")).unwrap();
    assert!(line.contains("PARTSTAT=ACCEPTED") && line.contains("X-KEEP=1") && !line.contains("RSVP"), "{line}");
    assert!(saved.contains("SEQUENCE:3") && saved.contains("PARTSTAT=DECLINED:mailto:lou@example.com"));
    assert_eq!(open(&saved).details.answer, Some(Answer::Accepted));

    let mut other = event;
    other.details.title = "Anders".into();
    assert!(write(&other, Some(&raw), None, &owner(), now()).is_err());
}

#[test]
fn answers_one_date_of_a_series() {
    let raw = text(&format!("RRULE:FREQ=WEEKLY;COUNT=4\n{INVITED}"));
    let event = respond(&open(&raw), Some("2026-12-30T09:00"), Answer::Declined).unwrap();
    let again = open(&save(&event, &raw));
    assert_eq!(again.details.answer, Some(Answer::Open));
    let own: Vec<_> = again.exceptions.iter().map(|e| (e.original.as_str(), e.details.as_ref().and_then(|d| d.answer))).collect();
    assert_eq!(own, [("2026-12-30T09:00", Some(Answer::Declined))]);

    let all = respond(&again, None, Answer::Accepted).unwrap();
    let all = open(&save(&all, &save(&event, &raw)));
    assert_eq!((all.details.answer, all.exceptions[0].details.as_ref().unwrap().answer), (Some(Answer::Accepted), Some(Answer::Accepted)));
}

#[test]
fn answers_when_only_single_dates_are_known() {
    let raw = text(&format!("RECURRENCE-ID;TZID=Europe/Berlin:20261223T090000\n{INVITED}"));
    let event = open(&raw);
    assert_eq!(event.locked, Some(Lock::Invitation));
    let saved = save(&respond(&event, Some("2026-12-23T09:00"), Answer::Tentative).unwrap(), &raw);
    assert_eq!(saved.matches("BEGIN:VEVENT").count(), 1);
    assert!(saved.contains("PARTSTAT=TENTATIVE"));
}

#[test]
fn nobody_answers_without_an_invitation() {
    assert_eq!(respond(&open(&text(MINE)), None, Answer::Accepted), Err(Error::InvalidGuest));
}

#[test]
fn invites_and_uninvites() {
    let raw = text("");
    let mut event = open(&raw);
    event.details.guests = vec![Guest { name: "Lou; X:Y, Z".into(), ..guest("lou@example.com", true, Answer::Open) }, guest("kim@example.com", false, Answer::Open)];
    let saved = save(&event, &raw);
    assert!(saved.contains("ORGANIZER:mailto:ich@example.com"));
    assert!(saved.contains("ATTENDEE;ROLE=CHAIR;PARTSTAT=ACCEPTED:mailto:ich@example.com"));
    assert!(saved.contains("ATTENDEE;CN=\"Lou; X:Y, Z\";ROLE=OPT-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:lou@example.com"));
    let mut again = open(&saved);
    assert_eq!((again.locked, &again.details.guests), (None, &event.details.guests));

    again.details.guests.clear();
    let saved = save(&again, &saved);
    assert!(!saved.contains("ATTENDEE") && !saved.contains("ORGANIZER"));
}

#[test]
fn a_new_event_brings_its_guests() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    event.details.guests = vec![guest("lou@example.com", false, Answer::Open)];
    let again = open(&write(&event, None, None, &owner(), now()).unwrap());
    assert_eq!((again.locked, again.details.guests), (None, event.details.guests.clone()));
    // Nobody could answer.
    let nobody = Owner { addresses: vec![], ..owner() };
    assert_eq!(write(&event, None, None, &nobody, now()), Err(Error::InvalidGuest));
}

#[test]
fn keeps_what_it_does_not_know_about_guests() {
    let raw = text(MINE);
    let mut event = open(&raw);
    event.details.guests[0].optional = true;
    event.details.guests.push(guest("kim@example.com", false, Answer::Open));
    let saved = save(&event, &raw);
    let line = saved.lines().find(|line| line.contains("lou@")).unwrap();
    assert!(line.contains("X-KEEP=1") && line.contains("PARTSTAT=TENTATIVE") && line.contains("ROLE=OPT-PARTICIPANT"), "{line}");
}

#[test]
fn refuses_guests_that_would_break_the_file() {
    let bad = ["", "lou", "@x", "lou@", "a@b@c", "lou@example.com\nX:1", "lou @example.com", "Lou@example.com", "a;b@example.com"];
    for email in bad {
        let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
        event.details.guests = vec![guest(email, false, Answer::Open)];
        assert_eq!(domain::validate(&event), Err(Error::InvalidGuest), "{email:?}");
    }
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    event.details.guests = vec![Guest { name: "a\"b".into(), ..guest("a@example.com", false, Answer::Open) }];
    assert_eq!(domain::validate(&event), Err(Error::InvalidGuest));
    event.details.guests = vec![guest("a@example.com", false, Answer::Open), guest("a@example.com", true, Answer::Open)];
    assert_eq!(domain::validate(&event), Err(Error::InvalidGuest));
}

#[test]
fn guests_answer_again_after_a_new_time() {
    let event = open(&text(MINE));
    let mut details = event.details.clone();
    details.title = "Neu".into();
    let renamed = change(&event, None, Scope::All, edit(&event, details.clone()), Uuid::from_u128(2)).unwrap();
    assert_eq!(renamed.upsert[0].details.guests[0].answer, Answer::Tentative);
    details.when = domain::When::timed("2026-12-23T11:00", "2026-12-23T12:00", "Europe/Berlin").unwrap();
    let moved = change(&event, None, Scope::All, edit(&event, details), Uuid::from_u128(2)).unwrap();
    assert_eq!(moved.upsert[0].details.guests[0].answer, Answer::Open);
}

#[test]
fn a_new_guest_joins_every_date_and_leaves_the_others() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", Some("FREQ=WEEKLY;COUNT=4"));
    event.details.guests = vec![guest("lou@example.com", false, Answer::Accepted)];
    let mut own = event.details.clone();
    own.when = domain::When::timed("2026-12-30T09:00", "2026-12-30T10:00", "Europe/Berlin").unwrap();
    own.guests = vec![guest("max@example.com", false, Answer::Declined)];
    event.exceptions = vec![Exception { original: "2026-12-30T09:00".into(), details: Some(own) }];

    let mut details = event.details.clone();
    details.guests.push(guest("kim@example.com", true, Answer::Open));
    let all = change(&event, Some("2026-12-23T09:00"), Scope::All, edit(&event, details.clone()), Uuid::from_u128(2)).unwrap();
    let kept: Vec<_> = all.upsert[0].exceptions[0].details.as_ref().unwrap().guests.iter().map(|g| (g.email.expose().to_owned(), g.answer)).collect();
    assert_eq!(kept, [("max@example.com".to_owned(), Answer::Declined), ("kim@example.com".to_owned(), Answer::Open)]);
    assert_eq!(all.upsert[0].details.guests[0].answer, Answer::Accepted);

    // The new part is a new invitation.
    details.when = domain::When::timed("2027-01-06T09:00", "2027-01-06T10:00", "Europe/Berlin").unwrap();
    let split = change(&event, Some("2027-01-06T09:00"), Scope::Following, edit(&event, details), Uuid::from_u128(2)).unwrap();
    assert!(split.upsert[1].details.guests.iter().all(|g| g.answer == Answer::Open));
    assert_eq!(split.upsert[0].details.guests[0].answer, Answer::Accepted);
}

#[test]
fn a_new_event_has_no_answers() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    event.details.guests = vec![guest("lou@example.com", false, Answer::Accepted)];
    event.details.answer = Some(Answer::Accepted);
    let made = create(edit(&event, event.details.clone()), Uuid::from_u128(5)).unwrap();
    assert_eq!((made.upsert[0].details.answer, made.upsert[0].details.guests[0].answer), (None, Answer::Open));
}

#[test]
fn nobody_answers_for_others() {
    let old = open(&text(MINE));
    let mut new = old.clone();
    new.details.guests[0].answer = Answer::Accepted;
    new.details.guests.push(guest("kim@example.com", false, Answer::Accepted));
    new.organizer = Some(Person { email: "x@example.com".into(), name: "".into() });
    settle(Some(&old), &mut new);
    assert_eq!(new.details.guests.iter().map(|g| g.answer).collect::<Vec<_>>(), [Answer::Tentative, Answer::Open]);
    assert_eq!(new.organizer, None);
    // Asking again is fine.
    new.details.guests[0].answer = Answer::Open;
    settle(Some(&old), &mut new);
    assert_eq!(new.details.guests[0].answer, Answer::Open);
}

#[test]
fn an_invitation_takes_only_answers_and_colours() {
    let old = open(&text(&format!("RRULE:FREQ=WEEKLY;COUNT=4\n{INVITED}")));
    let mut new = respond(&old, Some("2026-12-30T09:00"), Answer::Accepted).unwrap();
    new.details.color = Some("red".into());
    assert!(only_answers(&old, &new));
    let moved = |change: fn(&mut Event)| {
        let mut other = new.clone();
        change(&mut other);
        only_answers(&old, &other)
    };
    assert!(!moved(|e| e.details.title = "x".into()));
    assert!(!moved(|e| e.exceptions[0].details = None));
    assert!(!moved(|e| e.exceptions[0].details.as_mut().unwrap().notes = "x".into()));
    assert!(!moved(|e| e.exceptions[0].details.as_mut().unwrap().when = e.details.when.clone()));
    assert!(!moved(|e| e.details.guests.clear()));
    assert!(!moved(|e| e.calendar_id = Uuid::from_u128(77)));
    assert!(!moved(|e| e.details.answer = None));
}

#[test]
fn both_sides_change_guests() {
    let base = open(&text(MINE));
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    mine.details.guests.push(guest("kim@example.com", false, Answer::Open));
    mine.details.guests[0].optional = true;
    theirs.details.guests[0].answer = Answer::Accepted;
    theirs.details.guests.push(guest("max@example.com", false, Answer::Open));
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    let guests: Vec<_> = merged.event.unwrap().details.guests.iter().map(|g| (g.email.expose().to_owned(), g.optional, g.answer)).collect();
    assert_eq!(guests, [("lou@example.com".to_owned(), true, Answer::Accepted), ("max@example.com".to_owned(), false, Answer::Open), ("kim@example.com".to_owned(), false, Answer::Open)]);
    assert!(!merged.conflict);

    mine.details.guests.clear();
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    assert_eq!(merged.event.unwrap().details.guests.len(), 1);
}

#[test]
fn an_answer_counts_only_for_the_time_it_was_given_for() {
    let base = open(&text(&format!("RRULE:FREQ=WEEKLY;COUNT=4\n{INVITED}")));
    let one = respond(&base, Some("2026-12-30T09:00"), Answer::Declined).unwrap();
    let mine = respond(&one, None, Answer::Accepted).unwrap();
    let mut theirs = base.clone();
    theirs.details.title = "Neuer Name".into();
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    let event = merged.event.unwrap();
    assert_eq!((event.details.title.expose(), event.details.answer, merged.conflict), ("Neuer Name", Some(Answer::Accepted), false));
    // A changed date still follows the new name.
    assert_eq!(event.exceptions[0].details.as_ref().unwrap().title.expose(), "Neuer Name");

    theirs.details.when = domain::When::timed("2026-12-23T15:00", "2026-12-23T16:00", "Europe/Berlin").unwrap();
    let event = merge(Some(&base), Some(&mine), Some(&theirs)).event.unwrap();
    assert_eq!((event.details.answer, event.exceptions.len()), (Some(Answer::Open), 0));

    // What the organizer called off is over.
    assert_eq!(merge(Some(&base), Some(&mine), None), domain::Merged { event: None, conflict: false });
}

#[test]
fn does_not_remind_of_what_was_declined() {
    let mut event = open(&text(INVITED));
    event.details.reminders = vec![10];
    let due = |event: &Event| reminders(event, now(), now() + chrono::TimeDelta::days(9), "Europe/Berlin").unwrap().len();
    assert_eq!(due(&event), 1);
    assert_eq!(due(&respond(&event, None, Answer::Declined).unwrap()), 0);
}
