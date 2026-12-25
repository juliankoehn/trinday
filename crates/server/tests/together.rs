//! Appointments that several people of a team have together.
mod common;

use common::crew::Crew;
use common::host::{key, text, wednesday};
use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

impl Crew<'_> {
    /// Those in `always` are there every time, those in `turns` one after the other.
    async fn together(&mut self, offer: Value, always: &[usize], turns: &[usize]) {
        let hosts: Vec<Value> = always.iter().map(|who| json!({ "id": self.ids[*who], "always": true })).chain(turns.iter().map(|who| json!({ "id": self.ids[*who] }))).collect();
        self.save(offer, json!({ "everyone": false, "hosts": hosts })).await;
    }
    /// How many events each of them has.
    async fn events(&self) -> Vec<usize> {
        let mut all = vec![];
        for person in &self.people {
            all.push(person.titles().await.len());
        }
        all
    }
    /// The names a guest sees now.
    async fn seen(&self, booked: &Value) -> Value {
        self.wish(&booked["key"], json!({ "action": "show" })).await.1["with"].clone()
    }
    async fn team(&self, who: usize, command: Value) -> (u16, Value) {
        self.people[who].at("POST", &format!("teams/{}", self.team), Some(command)).await
    }
    /// The booking someone has for the first appointment they see.
    async fn own(&self, who: usize) -> Value {
        self.setup(who).await["bookings"][0].clone()
    }
}

#[tokio::test]
async fn all_of_them_are_there() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[0, 1, 2], &[]).await;
    crew.people[0].busy("09:00", "10:00").await;
    crew.people[1].busy("16:00", "17:00").await;
    assert_eq!(crew.free().await, ["10:00", "11:00", "12:00", "13:00", "14:00", "15:00"]);
    let (status, booked) = crew.book("10:00").await;
    assert_eq!((status, &booked["ticket"]["with"]), (200, &json!("Ada, Ben, Cleo")), "{booked}");
    assert_eq!(crew.events().await, [2, 2, 1]);
    assert_eq!(crew.free().await, ["11:00", "12:00", "13:00", "14:00", "15:00"]);

    // Administrators see it once, everyone else what is theirs.
    let list = crew.setup(0).await["bookings"].clone();
    let mates: Vec<&str> = list[0]["mates"].as_array().unwrap().iter().map(|mate| mate["host"].as_str().unwrap()).collect();
    assert_eq!((list.as_array().unwrap().len(), &list[0]["host"], mates), (1, &json!("Ada"), vec!["Ben", "Cleo"]));
    let own = crew.setup(2).await["bookings"].clone();
    assert_eq!((own.as_array().unwrap().len(), &own[0]["host"], &own[0]["mates"][0]["host"]), (1, &json!("Cleo"), &json!("Ada")));

    let (status, ticket) = crew.to(&booked["key"], "11:00").await;
    assert_eq!((status, &ticket["with"]), (200, &json!("Ada, Ben, Cleo")), "{ticket}");
    for who in 0..3 {
        assert_eq!(crew.own(who).await["start"], text(wednesday("11:00")));
    }
    assert_eq!(crew.to(&booked["key"], "16:00").await.0, 409, "Ben cannot");
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 200);
    assert_eq!(crew.events().await, [1, 1, 0]);
}

#[tokio::test]
async fn one_comes_along_by_turns() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[0], &[1, 2]).await;
    crew.people[1].busy("09:00", "10:00").await;
    crew.people[2].busy("09:00", "10:00").await;
    crew.people[2].busy("16:00", "17:00").await;
    assert!(!crew.free().await.contains(&"09:00".into()), "nobody could come along");
    assert_eq!([crew.with("10:00").await, crew.with("11:00").await], ["Ada, Ben", "Ada, Cleo"]);
    assert_eq!(crew.book("10:00").await.0, 409, "Ada has only one of them");
    let (_, booked) = crew.book("12:00").await;
    assert_eq!(booked["ticket"]["with"], "Ada, Ben");
    // Ben still can, so it stays with Ben.
    assert_eq!(crew.to(&booked["key"], "16:00").await.1["with"], "Ada, Ben");
    crew.people[1].busy("13:00", "14:00").await;
    let (status, ticket) = crew.to(&booked["key"], "13:00").await;
    assert_eq!((status, &ticket["with"]), (200, &json!("Ada, Cleo")), "{ticket}");
    assert_eq!(crew.events().await, [3, 3, 4]);
}

#[tokio::test]
async fn hours_may_begin_at_different_minutes() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let hours = json!({ "id": Uuid::new_v4(), "name": "Spät", "tz": "UTC", "weekly": [[], [], [[555, 735]], [], [], [], []] });
    assert_eq!(crew.people[1].at("POST", "booking", Some(json!({ "action": "saveSchedule", "schedule": hours }))).await.0, 200);
    let sit = json!({ "action": "sit", "scheduleId": hours["id"], "calendarId": crew.people[1].calendar });
    assert_eq!(crew.command(1, sit).await.0, 200);
    crew.together(json!({}), &[0, 1], &[]).await;
    // From a quarter past nine to a quarter past twelve.
    assert_eq!(crew.free().await, ["10:00", "11:00"]);
}

#[tokio::test]
async fn without_someone_who_has_to_be_there_nobody_can_book() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[0, 1], &[2]).await;
    let stand = json!({ "action": "sit", "scheduleId": null, "calendarId": null });
    assert_eq!(crew.command(1, stand).await.0, 200);
    let page = crew.page().await;
    assert_eq!((&page["slots"], &page["nobody"]), (&json!([]), &json!(true)));
    assert_eq!(crew.book("10:00").await.0, 409);
    // Who left the team is no longer meant.
    assert_eq!(crew.team(0, json!({ "action": "remove", "id": crew.ids[1] })).await.0, 200);
    assert_eq!(crew.with("10:00").await, "Ada, Cleo");
}

#[tokio::test]
async fn the_same_hour_goes_to_one_guest() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[0, 1], &[]).await;
    let ben = &crew.people[1];
    let handle = format!("h-{}", &Uuid::new_v4().simple().to_string()[..20]);
    let (_, setup) = ben.at("POST", "booking", Some(json!({ "action": "savePage", "page": { "handle": handle, "name": "Ben" }, "tz": "UTC", "hours": "x" }))).await;
    let mut offer = crew.shared["offer"].clone();
    (offer["id"], offer["scheduleId"], offer["calendarId"]) = (json!(Uuid::new_v4()), setup["schedules"][0]["id"].clone(), json!(ben.calendar));
    assert_eq!(ben.at("POST", "booking", Some(json!({ "action": "saveOffer", "offer": offer }))).await.0, 200);
    for time in ["09:00", "11:00", "13:00", "15:00"] {
        let body = json!({ "key": key(), "start": text(wednesday(time)), "visitor": { "name": "Gast", "email": "g@example.com", "tz": "UTC" } });
        let path = format!("/api/pages/{handle}/talk");
        let (own, a, b) = futures_util::join!(send(&api, None, "POST", &path, Some(body)), crew.book(time), crew.book(time));
        assert_eq!([own.0.as_u16(), a.0, b.0].iter().filter(|status| **status == 200).count(), 1, "{time}");
    }
    assert_eq!(crew.people[1].titles().await.len(), 4);
}

#[tokio::test]
async fn whoever_leads_answers_for_all() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({ "confirm": true }), &[1, 0], &[]).await;
    let (_, booked) = crew.book("09:00").await;
    assert_eq!(booked["ticket"]["with"], "Ada, Ben", "in the order they joined the team");
    assert_eq!(crew.events().await, [0, 0]);
    assert!(!crew.free().await.contains(&"09:00".into()), "a request keeps the time of everyone");
    let follows = crew.people[1].at("GET", "booking", None).await.1["bookings"][0]["id"].clone();
    let accept = |id: &Value| json!({ "action": "accept", "id": id });
    assert_eq!(crew.people[1].at("POST", "booking", Some(accept(&follows))).await.0, 403, "it is not theirs to answer");
    assert_eq!(crew.command(0, accept(&booked["ticket"]["id"])).await.0, 200);
    assert_eq!(crew.events().await, [1, 1]);
    assert_eq!(crew.own(1).await["status"], "accepted");
    let decline = json!({ "action": "cancel", "id": booked["ticket"]["id"], "reason": "" });
    assert_eq!(crew.command(0, decline).await.0, 200);
    assert_eq!(crew.events().await, [0, 0]);
}

#[tokio::test]
async fn someone_else_takes_their_place() {
    let (api, tokens) = api_for(4).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[0, 1], &[]).await;
    let (_, booked) = crew.book("09:00").await;
    let (lead, beside) = (booked["ticket"]["id"].clone(), crew.own(1).await["id"].clone());
    let hand = |id: &Value, to: usize| json!({ "action": "handOver", "id": id, "to": crew.ids[to] });
    assert_eq!(crew.command(0, hand(&lead, 1)).await.0, 409, "is there already");
    assert_eq!(crew.command(0, hand(&beside, 0)).await.0, 409, "is there already");
    assert_eq!(crew.command(0, hand(&beside, 2)).await.0, 200);
    assert_eq!((crew.seen(&booked).await, crew.events().await), (json!("Ada, Cleo"), vec![1, 0, 1, 0]));
    assert_eq!(crew.command(0, hand(&lead, 3)).await.0, 200);
    assert_eq!((crew.seen(&booked).await, crew.events().await), (json!("Dan, Cleo"), vec![0, 0, 1, 1]));
    // It is still one appointment.
    assert_eq!(crew.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 200);
    assert_eq!(crew.events().await, [0, 0, 0, 0]);
}

#[tokio::test]
async fn they_go_on_without_someone_who_leaves() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[1, 2], &[0]).await;
    let (_, booked) = crew.book("09:00").await;
    let id = booked["ticket"]["id"].clone();
    let (_, takers) = crew.people[0].at("POST", &format!("teams/{}/booking/takers", crew.team), Some(json!({ "of": [id] }))).await;
    assert_eq!((&takers[0]["people"], &takers[0]["goesOn"]), (&json!([]), &json!(true)));
    // Ben leads, and Cleo is the next one.
    let remove = |who: usize, open: Value| json!({ "action": "remove", "id": crew.ids[who], "open": open });
    assert_eq!(crew.team(0, remove(1, json!([]))).await.0, 409);
    assert_eq!(crew.team(0, remove(1, json!([{ "action": "goOn", "id": id }]))).await.0, 200);
    assert_eq!((crew.seen(&booked).await, crew.events().await), (json!("Cleo, Ada"), vec![1, 0, 1]));
    // Now Ada only follows.
    let own = crew.people[0].at("GET", "booking", None).await.1["bookings"][0]["id"].clone();
    assert_eq!(crew.command(0, json!({ "action": "handOver", "id": own, "to": crew.ids[2] })).await.0, 409);
    let own = crew.own(2).await["id"].clone();
    assert_eq!(own, id, "the guest still has the same one");
    assert_eq!(crew.team(2, json!({ "action": "leave", "open": [{ "action": "goOn", "id": id }] })).await.0, 200);
    assert_eq!((crew.seen(&booked).await, crew.events().await), (json!("Ada"), vec![1, 0, 0]));
}

#[tokio::test]
async fn an_account_goes_and_the_others_keep_the_appointment() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.together(json!({}), &[1, 2], &[0]).await;
    let (_, booked) = crew.book("09:00").await;
    assert_eq!(crew.people[1].at("DELETE", "account", None).await.0, 200);
    assert_eq!(crew.seen(&booked).await, "Cleo, Ada");
    assert_eq!(crew.people[0].at("DELETE", "account", None).await.0, 200);
    assert_eq!(crew.seen(&booked).await, "Cleo");
    assert_eq!(crew.people[2].titles().await.len(), 1);
}
