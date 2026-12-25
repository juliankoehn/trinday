//! Bookings of a team that go to someone else, by hand or because someone leaves.
mod common;

use common::crew::*;
use common::host::key;
use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

impl Crew<'_> {
    /// Books with one of them only.
    async fn give(&mut self, who: usize, time: &str) -> Value {
        self.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": self.ids[who] }] })).await;
        let (status, body) = self.book(time).await;
        assert_eq!(status, 200, "{body}");
        self.save(json!({}), json!({ "everyone": true, "hosts": [] })).await;
        body
    }
    async fn hand(&self, who: usize, id: &Value, to: usize) -> u16 {
        self.command(who, json!({ "action": "handOver", "id": id, "to": self.ids[to] })).await.0
    }
    async fn takers(&self, who: usize, of: &[&Value]) -> (u16, Value) {
        self.people[who].at("POST", &format!("teams/{}/booking/takers", self.team), Some(json!({ "of": of }))).await
    }
    async fn team(&self, who: usize, command: Value) -> (u16, Value) {
        self.people[who].at("POST", &format!("teams/{}", self.team), Some(command)).await
    }
    /// Who has what, as an administrator sees it.
    async fn list(&self, who: usize) -> Vec<(String, String)> {
        let of = |one: &Value, name: &str| one[name].as_str().unwrap().to_owned();
        self.setup(who).await["bookings"].as_array().unwrap().iter().map(|one| (of(one, "host"), of(one, "status"))).collect()
    }
}
fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(host, status)| ((*host).into(), (*status).into())).collect()
}

#[tokio::test]
async fn an_administrator_hands_a_booking_over() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let booked = crew.give(0, "09:00").await;
    let id = &booked["ticket"]["id"];
    crew.people[1].busy("08:30", "09:30").await;

    let (status, takers) = crew.takers(0, &[id]).await;
    assert_eq!((status, &takers), (200, &json!([{ "id": id, "people": [{ "id": crew.ids[2], "name": "Cleo" }], "someone": true, "fixed": false, "goesOn": false }])));
    assert_eq!(crew.hand(1, id, 2).await, 403, "members do not decide that");
    assert_eq!(crew.hand(0, id, 1).await, 409, "not free");
    assert_eq!(crew.hand(0, id, 0).await, 409, "has it already");
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": id, "to": Uuid::new_v4() })).await.0, 409);
    assert_eq!(crew.people[0].titles().await.len(), 1);

    assert_eq!(crew.hand(0, id, 2).await, 200);
    assert!(crew.people[0].titles().await.is_empty());
    assert_eq!(crew.people[2].titles().await, ["Beratung: Gast"]);
    assert_eq!(crew.list(0).await, pairs(&[("Cleo", "accepted")]));
    // The guest still gets in with the same link, at the same time.
    let ticket = crew.wish(&booked["key"], json!({ "action": "show" })).await.1;
    assert_eq!((&ticket["with"], &ticket["start"]), (&json!("Cleo"), &booked["ticket"]["start"]));
    // Again, now with the secret that was sealed anew.
    assert_eq!(crew.hand(0, id, 0).await, 200);
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 200);
    assert_eq!(crew.hand(0, id, 2).await, 409, "it is off");
}

#[tokio::test]
async fn the_place_someone_entered_goes_along() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let booked = crew.give(0, "09:00").await;
    crew.people[0].force("update event set location = 'Raum 5'").await;
    assert_eq!(crew.hand(0, &booked["ticket"]["id"], 1).await, 200);
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "show" })).await.1["location"], "Raum 5");
}

#[tokio::test]
async fn the_rules_for_guests_do_not_bind_the_team() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.save(json!({ "confirm": true }), json!({})).await;
    let request = crew.give(0, "09:00").await["ticket"]["id"].clone();
    // No longer offered, only on a grid that would not fit, and far too soon.
    crew.save(json!({ "active": false, "step": 45, "notice": 40000, "perDay": 1 }), json!({ "everyone": false, "hosts": [{ "id": crew.ids[0] }] })).await;
    let takers = crew.takers(0, &[&request]).await.1;
    assert_eq!((&takers[0]["people"][0]["name"], &takers[0]["someone"]), (&json!("Ben"), &json!(false)));
    assert_eq!(crew.hand(0, &request, 1).await, 200);
    assert_eq!(crew.list(0).await, pairs(&[("Ben", "pending")]), "still a request");
    assert!(crew.people[1].titles().await.is_empty());
}

#[tokio::test]
async fn an_event_changed_by_hand_stays() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let id = crew.give(1, "09:00").await["ticket"]["id"].clone();
    crew.people[1].force("update event set locked = 'guests'").await;
    let takers = crew.takers(0, &[&id]).await.1;
    assert_eq!((&takers[0]["fixed"], &takers[0]["people"]), (&json!(true), &json!([])));
    assert_eq!(crew.hand(0, &id, 0).await, 403);
    // It must not keep them in the team.
    assert_eq!(crew.team(0, json!({ "action": "remove", "id": crew.ids[1] })).await.0, 200);
    assert_eq!(crew.people[1].titles().await.len(), 1);
}

#[tokio::test]
async fn nobody_is_removed_with_bookings_ahead() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let first = crew.give(1, "09:00").await["ticket"]["id"].clone();
    let second = crew.give(1, "10:00").await["ticket"]["id"].clone();
    let other = crew.give(0, "11:00").await["ticket"]["id"].clone();
    let remove = |open: Value| json!({ "action": "remove", "id": crew.ids[1], "open": open });
    assert_eq!(crew.team(0, remove(json!([]))).await.0, 409);
    assert_eq!(crew.team(0, remove(json!([{ "action": "cancel", "id": first }]))).await.0, 409, "one is left");
    assert_eq!(crew.list(0).await, pairs(&[("Ben", "accepted"), ("Ben", "accepted"), ("Ada", "accepted")]), "nothing is called off for that");
    // What belongs to someone else does no harm.
    let open = json!([{ "action": "cancel", "id": first }, { "action": "cancel", "id": other }, { "action": "handOver", "id": second, "to": crew.ids[2] }]);
    let (status, view) = crew.team(0, remove(open)).await;
    assert_eq!((status, view["members"].as_array().map(Vec::len)), (200, Some(2)));
    assert_eq!(crew.list(0).await, pairs(&[("Ben", "cancelled"), ("Cleo", "accepted"), ("Ada", "accepted")]));
    assert!(crew.people[1].titles().await.is_empty());
}

#[tokio::test]
async fn members_leave_without_learning_who_is_free() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let own = crew.give(1, "09:00").await["ticket"]["id"].clone();
    let other = crew.give(0, "10:00").await["ticket"]["id"].clone();
    assert_eq!(crew.takers(1, &[&own]).await, (200, json!([{ "id": own, "people": [], "someone": true, "fixed": false, "goesOn": false }])));
    assert_eq!(crew.takers(1, &[&other]).await.0, 403);
    let leave = |open: Value| json!({ "action": "leave", "open": open });
    assert_eq!(crew.team(1, json!({ "action": "leave" })).await.0, 409);
    assert_eq!(crew.team(1, leave(json!([{ "action": "handOver", "id": own, "to": crew.ids[2] }]))).await.0, 403, "they name nobody");
    // Whose turn it is: Ada has one already.
    assert_eq!(crew.team(1, leave(json!([{ "action": "handOver", "id": own }]))).await, (200, Value::Null));
    assert_eq!(crew.list(0).await, pairs(&[("Cleo", "accepted"), ("Ada", "accepted")]));
    assert_eq!(crew.people[1].at("GET", &format!("teams/{}/booking", crew.team), None).await.0, 404);
}

#[tokio::test]
async fn the_last_administrator_gives_nothing_away() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let id = crew.give(0, "09:00").await["ticket"]["id"].clone();
    assert_eq!(crew.team(0, json!({ "action": "leave", "open": [{ "action": "cancel", "id": id }] })).await.0, 422);
    assert_eq!(crew.list(0).await, pairs(&[("Ada", "accepted")]));
}

#[tokio::test]
async fn an_account_goes_and_its_bookings_stay_with_the_team() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let taken = crew.give(0, "09:00").await;
    crew.give(0, "10:00").await;
    crew.people[0].force("update event set locked = 'guests'").await;
    for person in &crew.people[1..] {
        person.busy("10:00", "11:00").await;
    }
    assert_eq!(crew.people[0].at("DELETE", "account", None).await.0, 200);
    // Who joined first looks after the team now, and keeps what nobody could take.
    let setup = crew.setup(1).await;
    assert_eq!(setup["team"]["role"], "admin");
    assert_eq!(crew.list(1).await, pairs(&[("Ben", "accepted"), ("Ben", "cancelled")]));
    assert_eq!(crew.wish(&taken["key"], json!({ "action": "show" })).await.1["with"], "Ben");
}

#[tokio::test]
async fn an_account_goes_when_nobody_else_ever_sat_down() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let booked = crew.give(0, "09:00").await;
    crew.people[1].force("delete from team_seat").await;
    assert_eq!(crew.people[0].at("DELETE", "account", None).await.0, 200);
    assert_eq!(crew.list(1).await, pairs(&[("Ben", "cancelled")]));
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "show" })).await.1["status"], "cancelled");
}

#[tokio::test]
async fn a_booking_and_a_goodbye_at_the_same_moment() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }] })).await;
    let (guest, secret) = (format!("{}@example.com", Uuid::new_v4()), key());
    let (booked, gone) = tokio::join!(crew.book_as("09:00", &secret, &guest), crew.team(0, json!({ "action": "remove", "id": crew.ids[1] })));
    // Either they are gone and got nothing, or they have it and are still in.
    assert!(matches!((booked.0, gone.0), (200, 409) | (409, 200)), "{} {}", booked.0, gone.0);
}
