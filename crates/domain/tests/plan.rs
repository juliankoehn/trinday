use domain::{Feature, Offer, Plan, Set};
use serde_json::{Value, json};

fn offer(more: Value) -> Offer {
    let mut all = json!({
        "id": "11111111-1111-4111-8111-111111111111", "slug": "talk", "title": "Talk", "minutes": 30, "step": 30,
        "before": 0, "after": 0, "notice": 0, "ahead": 30, "confirm": false, "active": true,
        "scheduleId": "22222222-2222-4222-8222-222222222222",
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
