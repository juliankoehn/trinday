use domain::{Feature, Offer, Plan, Set};
use serde_json::{Value, json};
use uuid::Uuid;

fn offer(more: Value) -> Offer {
    let mut all = json!({
        "id": "11111111-1111-4111-8111-111111111111", "slug": "talk", "title": "Talk", "minutes": 30, "step": 30,
        "before": 0, "after": 0, "notice": 0, "ahead": 30, "confirm": false, "active": true,
        "scheduleId": "22222222-2222-4222-8222-222222222222", "calendarId": "33333333-3333-4333-8333-333333333333",
    });
    all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(all).unwrap()
}

#[test]
fn personal_has_the_limits_of_the_price_page() {
    let set = Plan::Personal.set();
    assert_eq!((set.synced_calendars, set.offers), (Some(2), Some(1)));
    for feature in [Feature::Buffers, Feature::Travel, Feature::Questions, Feature::Teams] {
        assert!(!set.has(feature), "{feature:?}");
    }
}

#[test]
fn only_a_team_plan_has_teams_and_neither_paid_plan_has_limits() {
    assert!(!Plan::Pro.set().teams);
    assert_eq!(Plan::Team.set(), Set::FULL);
    assert_eq!((Plan::Pro.set().synced_calendars, Plan::Pro.set().offers), (None, None));
}

#[test]
fn two_sets_give_the_best_of_both() {
    let personal = Plan::Personal.set();
    assert_eq!(personal.and(Plan::Pro.set()), Plan::Pro.set());
    assert_eq!(Plan::Team.set().and(personal), Set::FULL);
    let five = Set { offers: Some(5), travel: true, ..personal };
    let both = personal.and(five);
    assert_eq!((both.offers, both.travel, both.synced_calendars), (Some(5), true, Some(2)));
}

#[test]
fn an_offer_names_everything_that_is_not_included() {
    let personal = Plan::Personal.set();
    assert_eq!(personal.missing(&offer(json!({}))), []);
    let rich = offer(json!({ "after": 10, "travel": { "most": 60 } }));
    assert_eq!(personal.missing(&rich), [Feature::Buffers, Feature::Travel]);
    assert_eq!(personal.missing(&offer(json!({ "before": 5 }))), [Feature::Buffers]);
    assert_eq!(Plan::Pro.set().missing(&rich), []);
}

fn named(id: u128, more: Value) -> Offer {
    Offer { id: Uuid::from_u128(id), ..offer(more) }
}
fn open(set: Set, offers: &[Offer], chosen: Option<u128>) -> Vec<u128> {
    let open = set.open_offers(offers, chosen.map(Uuid::from_u128));
    offers.iter().map(|offer| offer.id).filter(|id| open.contains(id)).map(|id| id.as_u128()).collect()
}

#[test]
fn without_a_plan_one_offer_stays_open() {
    let personal = Plan::Personal.set();
    let all = [named(1, json!({ "active": false })), named(2, json!({ "after": 10 })), named(3, json!({})), named(4, json!({}))];
    assert_eq!(open(personal, &all, None), [3], "the first that is on and needs no plan");
    assert_eq!(open(personal, &all, Some(4)), [4]);
    for unfit in [1, 2, 9] {
        assert_eq!(open(personal, &all, Some(unfit)), [3], "a choice that cannot stay does not close everything");
    }
    assert_eq!(open(Plan::Pro.set(), &all, Some(4)), [2, 3, 4], "with a plan the choice means nothing");
    assert_eq!(open(personal, &all[..2], None), []);
}

#[test]
fn without_a_plan_two_calendars_stay_in_sync() {
    let [a, b, c, d] = [1, 2, 3, 4].map(Uuid::from_u128);
    let personal = Plan::Personal.set();
    // From the first to the second.
    let all = [(a, b), (c, b), (b, a), (c, d)];
    assert_eq!(personal.open_copies(&all, None), [(a, b), (b, a)].into(), "both ways are the same two");
    assert_eq!(personal.open_copies(&all, Some((c, d))), [(c, d)].into());
    assert_eq!(personal.open_copies(&all, Some((d, a))), [(a, b), (b, a)].into(), "it is gone");
    assert_eq!(Plan::Pro.set().open_copies(&all, Some((c, d))).len(), 4);
    assert!(personal.open_copies(&[], None).is_empty());
}
