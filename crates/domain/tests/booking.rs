mod common;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use common::{all_day, timed};
use domain::{Choices, Companion, Offer, Place, PlaceKind, Question, QuestionKind, Schedule, Text, Visitor, slots, slots_among, taken};
use uuid::Uuid;

fn utc(text: &str) -> DateTime<Utc> {
    format!("{text}:00Z").parse().unwrap()
}
/// Monday to Friday from nine to twelve.
fn schedule() -> Schedule {
    let mut weekly: [Vec<[u16; 2]>; 7] = Default::default();
    weekly[..5].fill(vec![[540, 720]]);
    Schedule { id: Uuid::from_u128(1), name: "Arbeit".into(), tz: "Europe/Berlin".into(), home: "".into(), weekly, days: BTreeMap::new() }
}
fn offer() -> Offer {
    Offer {
        id: Uuid::from_u128(2), slug: "gespraech".into(), title: "Gespräch".into(), description: "".into(), places: vec![], lengths: vec![], first_day: None, last_day: None, per_week: None, per_guest: None,
        notes: Default::default(), questions: vec![], event_title: "".into(), thanks: "".into(), redirect: "".into(), reminders: vec![], reminder_text: "".into(), companions: 0,
        minutes: 60, step: 60, before: 0, after: 0, travel: None, notice: 0, ahead: 365, per_day: None, confirm: false, active: true,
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
fn hours_that_begin_at_another_minute_still_meet() {
    let mut late = schedule();
    late.weekly[4] = vec![[570, 690]];
    let range = (utc("2026-03-06T00:00"), utc("2026-03-07T00:00"));
    let asked = slots(&offer(), &schedule(), &[], &[], utc("2026-03-01T00:00"), range).unwrap();
    let among = |busy: &[_], booked: &[_], offer: &Offer| show(slots_among(offer, &late, busy, booked, utc("2026-03-01T00:00"), range, Some(&asked)).unwrap());
    // From half past nine to half past eleven.
    assert_eq!(among(&[], &[], &offer()), ["06T09:00"]);
    assert!(among(&[(utc("2026-03-06T09:30"), utc("2026-03-06T09:45"))], &[], &offer()).is_empty());
    assert!(among(&[], &[utc("2026-03-06T10:00")], &Offer { per_day: Some(1), ..offer() }).is_empty(), "limits count too");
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
    let visitor = |name: &str, email: &str| Visitor { name: name.into(), email: email.into(), notes: "".into(), tz: "Asia/Tokyo".into(), lang: Default::default(), companions: vec![] }.checked();
    let fine = visitor(" Ada ", " Ada@Example.com ").unwrap();
    assert_eq!((fine.name.expose(), fine.email.expose()), ("Ada", "ada@example.com"));
    for (name, email) in [("", "a@example.com"), ("Ada", "nichts"), ("A\nB", "a@example.com")] {
        assert!(visitor(name, email).is_err());
    }
}

#[test]
fn a_week_and_a_period_have_limits_too() {
    // Two on Wednesday the 4th fill the week until Sunday.
    let booked = [utc("2026-03-04T08:00"), utc("2026-03-04T09:00")];
    let find = |offer: &Offer| show(slots(offer, &schedule(), &[], &booked, utc("2026-03-04T00:00"), (utc("2026-03-05T00:00"), utc("2026-03-10T00:00"))).unwrap());
    let hours = |day: &str| ["08", "09", "10"].map(|hour| format!("{day}T{hour}:00")).to_vec();
    assert_eq!(find(&Offer { per_week: Some(2), ..offer() }), hours("09"));
    assert_eq!(find(&Offer { per_week: Some(3), ..offer() }).len(), 9);
    let day = |text: &str| Some(text.parse().unwrap());
    assert_eq!(find(&Offer { first_day: day("2026-03-06"), last_day: day("2026-03-06"), ..offer() }), hours("06"));
    assert!(Offer { first_day: day("2026-03-07"), last_day: day("2026-03-06"), ..offer() }.validate().is_err());
}

fn place(id: u128, kind: PlaceKind, text: &str) -> Place {
    Place { id: Uuid::from_u128(id), kind, text: text.into() }
}
fn question(id: u128, kind: QuestionKind, required: bool, options: &[&str]) -> Question {
    Question { id: Uuid::from_u128(id), label: format!("Frage {id}").as_str().into(), hint: "".into(), kind, required, options: options.iter().map(|text| (*text).into()).collect() }
}
fn answers(given: &[(u128, &[&str])]) -> BTreeMap<Uuid, Vec<Text>> {
    given.iter().map(|(id, texts)| (Uuid::from_u128(*id), texts.iter().map(|text| (*text).into()).collect())).collect()
}

#[test]
fn a_visitor_picks_only_what_is_offered() {
    let offer = Offer {
        lengths: vec![60, 90],
        places: vec![place(1, PlaceKind::Address, "Praxis"), place(2, PlaceKind::Guest, ""), place(3, PlaceKind::Phone, "")],
        ..offer()
    };
    offer.validate().unwrap();
    let pick = |minutes, place: Option<u128>, detail: &str| offer.agree(&Choices { minutes, place: place.map(Uuid::from_u128), detail: detail.into(), ..Default::default() });
    let agreed = pick(Some(90), Some(1), "ignored").unwrap();
    assert_eq!((agreed.minutes, agreed.location.expose(), agreed.by_guest), (90, "Praxis", false));
    let agreed = pick(None, Some(2), " Werk 2, Kiel ").unwrap();
    assert_eq!((agreed.minutes, agreed.location.expose(), agreed.by_guest), (60, "Werk 2, Kiel", true));
    assert_eq!(pick(None, Some(3), "+49 (431) 123-45").unwrap().location.expose(), "+49 (431) 123-45");
    for wrong in [pick(Some(30), Some(1), ""), pick(None, None, ""), pick(None, Some(9), ""), pick(None, Some(2), " "), pick(None, Some(2), "https://zoom.us/j/1"), pick(None, Some(3), "call me")] {
        assert!(wrong.is_err());
    }
}

#[test]
fn answers_have_to_fit_their_questions() {
    use QuestionKind::*;
    let offer = Offer { questions: vec![question(1, One, true, &["G 20", "G 37"]), question(2, Many, false, &["a", "b"]), question(3, Number, false, &[]), question(4, Check, false, &[]), question(5, Date, false, &[])], ..offer() };
    offer.validate().unwrap();
    let agree = |given: &[(u128, &[&str])]| offer.agree(&Choices { answers: answers(given), ..Default::default() }).map(|agreed| agreed.answers);
    let given = agree(&[(1, &["G 37"]), (2, &["a", "b"]), (3, &["12,5"]), (4, &["✓"]), (5, &[""])]).unwrap();
    assert_eq!(given.iter().map(|one| (one.question.expose(), one.answer.expose())).collect::<Vec<_>>(), [("Frage 1", "G 37"), ("Frage 2", "a, b"), ("Frage 3", "12,5"), ("Frage 4", "✓")]);
    for wrong in [&[][..], &[(1, &["G 1"][..])], &[(1, &["G 20", "G 37"])], &[(1, &["G 20"]), (2, &["a", "a"])], &[(1, &["G 20"]), (3, &["viel"])], &[(1, &["G 20"]), (9, &["x"])]] {
        assert!(agree(wrong).is_err());
    }
}

#[test]
fn a_visitor_brings_only_as_many_as_agreed() {
    let one = |name: &str, email: &str| Companion { name: name.into(), email: email.into() };
    let agree = |most, companions: Vec<Companion>| Offer { companions: most, ..offer() }.agree(&Choices { companions, ..Default::default() }).map(|agreed| agreed.companions);
    assert_eq!(agree(2, vec![one(" Kim ", "Kim@Example.com"), one("Bo", "bo@example.com")]).unwrap(), [one("Kim", "kim@example.com"), one("Bo", "bo@example.com")]);
    assert_eq!(agree(0, vec![]).unwrap(), []);
    for (most, wrong) in [(0, vec![one("Kim", "kim@example.com")]), (2, vec![one("Kim", "kim@example.com"), one("Bo", "KIM@example.com")]), (2, vec![one("", "kim@example.com")]), (2, vec![one("Kim", "kim")]), (2, vec![one("Kim\nBcc", "kim@example.com")])] {
        assert!(agree(most, wrong).is_err());
    }
    assert!(Offer { companions: 10, ..offer() }.validate().is_ok() && Offer { companions: 11, ..offer() }.validate().is_err());
    // Older versions know neither field.
    assert!(!serde_json::to_string(&offer()).unwrap().contains("companions"));
}

#[test]
fn an_offer_leads_only_to_safe_addresses() {
    for (link, fine) in [("", true), ("https://example.com/danke", true), ("http://example.com", false), ("javascript:alert(1)", false), ("https://", false), ("https:///x", false), ("https://a b", false)] {
        assert_eq!(Offer { redirect: link.into(), ..offer() }.validate().is_ok(), fine, "{link}");
    }
    for broken in [
        Offer { lengths: vec![30], ..offer() }, Offer { places: vec![place(1, PlaceKind::Address, " ")], ..offer() }, Offer { places: vec![place(1, PlaceKind::Guest, "x")], ..offer() },
        Offer { places: vec![place(1, PlaceKind::Guest, ""), place(1, PlaceKind::Phone, "")], ..offer() }, Offer { questions: vec![question(1, QuestionKind::One, true, &[])], ..offer() },
    ] {
        assert!(broken.validate().is_err());
    }
}
