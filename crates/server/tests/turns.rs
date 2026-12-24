//! What a team offers together: who gets a booking, and what nobody gets to see.
mod common;

use common::crew::{Crew, hours, times};
use common::host::{key, text, wednesday};
use common::*;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn they_take_turns() {
    let (api, tokens) = api_for(3).await;
    let crew = Crew::open(&api, &tokens).await;
    assert_eq!(crew.free().await.len(), 8);
    let mut got = vec![];
    for time in ["09:00", "10:00", "11:00"] {
        got.push(crew.with(time).await);
    }
    assert_eq!(got, ["Ada", "Ben", "Cleo"]);
    for person in &crew.people {
        assert_eq!(person.titles().await, ["Beratung: Gast"]);
    }
    // All three can have the same hour.
    let mut same = vec![crew.with("14:00").await, crew.with("14:00").await, crew.with("14:00").await];
    same.sort();
    assert_eq!(same, ["Ada", "Ben", "Cleo"]);
    assert_eq!(crew.book("14:00").await.0, 409);
    assert!(!crew.free().await.contains(&"14:00".into()));
}

#[tokio::test]
async fn guests_learn_when_and_not_why_or_who() {
    let (api, tokens) = api_for(2).await;
    let crew = Crew::open(&api, &tokens).await;
    crew.people[0].busy("09:00", "13:00").await;
    crew.people[1].busy("12:00", "17:00").await;
    let page = crew.page().await;
    assert_eq!(times(&page), ["09:00", "10:00", "11:00", "13:00", "14:00", "15:00", "16:00"]);
    let (_, welcome) = send(&api, None, "GET", &format!("/api/pages/{}", crew.handle), None).await;
    assert_eq!(welcome["name"], "Studio Nord");
    for body in [&page, &welcome] {
        let body = body.to_string();
        assert!(!["Arzt", "Ada", "Ben", "everyone", &crew.ids[0], &crew.people[0].workspace, &crew.people[0].calendar].iter().any(|secret| body.contains(secret)), "{body}");
    }
    let (_, booked) = crew.book("09:00").await;
    let ticket = &booked["ticket"];
    assert_eq!((&ticket["host"], &ticket["with"], &ticket["handle"]), (&json!("Studio Nord"), &json!("Ben"), &json!(crew.handle)));
    assert!(!ticket.to_string().contains(&crew.people[1].workspace));
}

#[tokio::test]
async fn a_team_never_sees_the_calendars() {
    let (api, tokens) = api_for(3).await;
    let crew = Crew::open(&api, &tokens).await;
    crew.people[1].busy("09:00", "17:00").await;
    crew.people[0].busy("09:00", "10:00").await;
    crew.with("09:00").await;
    let admin = crew.setup(0).await;
    assert_eq!((admin["bookings"].as_array().unwrap().len(), &admin["bookings"][0]["host"], &admin["bookings"][0]["visitor"]["name"]), (1, &json!("Cleo"), &json!("Gast")));
    // A member sees what is theirs, and who has it knows it from their own workspace too.
    assert_eq!(crew.setup(1).await["bookings"], json!([]));
    assert_eq!(crew.setup(2).await["bookings"].as_array().unwrap().len(), 1);
    assert_eq!(crew.people[2].at("GET", "booking", None).await.1["bookings"].as_array().unwrap().len(), 1);
    for seen in [admin, crew.setup(1).await] {
        let seen = seen.to_string();
        assert!(!seen.contains("Arzt") && !seen.contains(&crew.people[2].workspace) && !seen.contains(&crew.people[2].calendar), "{seen}");
    }
}

#[tokio::test]
async fn only_administrators_set_it_up() {
    let (api, tokens) = api_for(3).await;
    let (crew_tokens, eve) = tokens.split_at(2);
    let crew = Crew::open(&api, crew_tokens).await;
    let eve = User::open(&api, &eve[0]).await;
    let id = crew.book("09:00").await.1["ticket"]["id"].clone();
    for command in [
        json!({ "action": "savePage", "page": { "handle": "irgendwas" } }),
        json!({ "action": "saveSchedule", "schedule": hours("x") }),
        json!({ "action": "saveOffer", "shared": crew.shared }),
        json!({ "action": "deleteOffer", "id": crew.shared["offer"]["id"] }),
        json!({ "action": "cancel", "id": id }),
    ] {
        assert_eq!(crew.command(1, command.clone()).await.0, 403, "{command}");
        assert_eq!(eve.at("POST", &format!("teams/{}/booking", crew.team), Some(command)).await.0, 404);
    }
    assert_eq!(eve.at("GET", &format!("teams/{}/booking", crew.team), None).await.0, 404);
    let sketch = json!({ "shared": crew.shared, "range": { "from": text(wednesday("00:00")), "to": text(wednesday("23:00")) } });
    let preview = format!("teams/{}/booking/preview", crew.team);
    assert_eq!(crew.people[1].at("POST", &preview, Some(sketch.clone())).await.0, 403);
    assert_eq!(times(&crew.people[0].at("POST", &preview, Some(sketch)).await.1).len(), 8);
    // Nobody can sit down with the calendar or the hours of someone else.
    let foreign = json!({ "action": "sit", "scheduleId": null, "calendarId": crew.people[0].calendar });
    assert_eq!(crew.command(1, foreign).await.0, 404);
    // And nobody can be put in who does not belong to it.
    let mut shared = crew.shared.clone();
    shared["who"] = json!({ "hosts": [{ "id": Uuid::new_v4() }] });
    assert_eq!(crew.command(0, json!({ "action": "saveOffer", "shared": shared })).await.0, 422);
}

#[tokio::test]
async fn the_last_time_goes_to_one_guest() {
    let (api, tokens) = api_for(1).await;
    let crew = Crew::open(&api, &tokens).await;
    let ada = &crew.people[0];
    let handle = format!("h-{}", &Uuid::new_v4().simple().to_string()[..20]);
    let (_, setup) = ada.at("POST", "booking", Some(json!({ "action": "savePage", "page": { "handle": handle, "name": "Ada" }, "tz": "UTC", "hours": "x" }))).await;
    let mut offer = crew.shared["offer"].clone();
    offer["id"] = json!(Uuid::new_v4());
    offer["scheduleId"] = setup["schedules"][0]["id"].clone();
    offer["calendarId"] = json!(ada.calendar);
    assert_eq!(ada.at("POST", "booking", Some(json!({ "action": "saveOffer", "offer": offer }))).await.0, 200);
    let own = |time: &str| {
        let body = json!({ "key": key(), "start": text(wednesday(time)), "visitor": { "name": "Gast", "email": "g@example.com", "tz": "UTC" } });
        let path = format!("/api/pages/{handle}/talk");
        let api = api.clone();
        async move { send(&api, None, "POST", &path, Some(body)).await.0.as_u16() }
    };
    for time in ["09:00", "11:00", "13:00", "15:00"] {
        let (a, b, c) = futures_util::join!(own(time), crew.book(time), crew.book(time));
        assert_eq!([a, b.0, c.0].iter().filter(|status| **status == 200).count(), 1, "{time}");
    }
    assert_eq!(ada.titles().await.len(), 4);
}

#[tokio::test]
async fn whoever_is_removed_gets_nothing() {
    let (api, tokens) = api_for(2).await;
    let crew = Crew::open(&api, &tokens).await;
    crew.people[0].busy("09:00", "12:00").await;
    assert!(crew.free().await.contains(&"09:00".into()));
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(json!({ "action": "remove", "id": crew.ids[1] }))).await.0, 200);
    assert_eq!(crew.book("09:00").await.0, 409, "the page was still open");
    assert!(!crew.free().await.contains(&"09:00".into()));
    assert_eq!(crew.with("13:00").await, "Ada");
    assert_eq!(crew.people[1].at("GET", &format!("teams/{}/booking", crew.team), None).await.0, 404);
}

#[tokio::test]
async fn the_rules_can_be_set() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let [ada, ben, cleo] = [0, 1, 2].map(|i| crew.ids[i].clone());
    // First whoever comes before the others, then the rest.
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": ada, "priority": "low" }, { "id": ben }, { "id": cleo, "priority": "high" }] })).await;
    assert_eq!([crew.with("09:00").await, crew.with("09:00").await, crew.with("09:00").await], ["Cleo", "Ben", "Ada"]);
    // Only those who take part.
    crew.save(json!({}), json!({ "hosts": [{ "id": ben }] })).await;
    assert_eq!(crew.with("10:00").await, "Ben");
    assert_eq!(crew.book("10:00").await.0, 409);
    // The most for each of them.
    crew.save(json!({ "perDay": 2 }), json!({ "hosts": [{ "id": ben }, { "id": cleo }] })).await;
    assert_eq!(crew.with("11:00").await, "Cleo");
    assert!(crew.free().await.is_empty(), "both had two");
    // Hours of the team replace those of each person.
    let common = hours("Sprechstunde");
    let mut common = common.clone();
    common["weekly"][2] = json!([[1080, 1200]]);
    crew.ask(json!({ "action": "saveSchedule", "schedule": common })).await;
    crew.save(json!({ "perDay": null }), json!({ "scheduleId": common["id"] })).await;
    assert_eq!(crew.free().await, ["18:00", "19:00"]);
    assert_eq!(crew.command(0, json!({ "action": "deleteSchedule", "id": common["id"] })).await.0, 422, "in use");
}

#[tokio::test]
async fn shares_and_what_counts() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let [ada, ben] = [0, 1].map(|i| crew.ids[i].clone());
    crew.save(json!({}), json!({ "hosts": [{ "id": ada, "share": 200 }, { "id": ben }] })).await;
    let mut got = vec![];
    for time in ["09:00", "10:00", "11:00", "12:00", "13:00", "14:00"] {
        got.push(crew.with(time).await);
    }
    assert_eq!(got.iter().filter(|name| *name == "Ada").count(), 4, "{got:?}");
    // Another offer starts anew, unless all of the team counts.
    crew.shared["offer"]["id"] = json!(Uuid::new_v4());
    let old = crew.setup(0).await["offers"][0].clone();
    crew.ask(json!({ "action": "deleteOffer", "id": old["offer"]["id"] })).await;
    crew.save(json!({}), json!({ "hosts": [], "counted": "team" })).await;
    assert_eq!(crew.with("15:00").await, "Ben");
    crew.save(json!({}), json!({ "counted": "offer" })).await;
    assert_eq!(crew.with("16:00").await, "Ada");
}

#[tokio::test]
async fn a_booking_moves_as_the_team_wants() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.people[0].busy("15:00", "17:00").await;
    let (_, booked) = crew.book("09:00").await;
    let key = &booked["key"];
    assert_eq!(booked["ticket"]["with"], "Ada");
    // The same person while they can.
    assert_eq!(crew.to(key, "10:00").await.1["with"], "Ada");
    let (_, slots) = crew.wish(key, json!({ "action": "slots", "from": text(wednesday("00:00")), "to": text(wednesday("23:00")) })).await;
    assert!(times(&slots).contains(&"15:00".into()) && times(&slots).contains(&"10:00".into()));
    // Then someone else, with the same link.
    let (status, moved) = crew.to(key, "15:00").await;
    assert_eq!((status, &moved["with"], &moved["id"]), (200, &json!("Ben"), &booked["ticket"]["id"]), "{moved}");
    assert_eq!((crew.people[0].titles().await, crew.people[1].titles().await), (vec!["Geheimer Arzttermin".to_owned()], vec!["Beratung: Gast".to_owned()]));
    assert_eq!(crew.wish(key, json!({ "action": "show" })).await.1["with"], "Ben");
    let note = &crew.people[0].at("GET", "booking", None).await.1["bookings"][0];
    assert_eq!((&note["status"], &note["passedTo"]), (&json!("cancelled"), &json!("Ben")));
    assert_eq!(crew.setup(0).await["bookings"].as_array().unwrap().len(), 1, "the note is not the team's");
    // Never someone else.
    crew.save(json!({}), json!({ "moving": "always" })).await;
    crew.people[1].busy("11:00", "12:00").await;
    assert_eq!(crew.to(key, "11:00").await.0, 409);
    assert_eq!(crew.to(key, "12:00").await.1["with"], "Ben");
    // Whose turn it is. Ada has none, so it is hers.
    crew.save(json!({}), json!({ "moving": "anew" })).await;
    assert_eq!(crew.to(key, "13:00").await.1["with"], "Ada");
    let (status, gone) = crew.wish(key, json!({ "action": "cancel" })).await;
    assert_eq!((status, &gone["status"]), (200, &json!("cancelled")));
    assert_eq!(crew.people[0].titles().await, ["Geheimer Arzttermin"]);
}

#[tokio::test]
async fn nobody_there() {
    let (api, tokens) = api_for(1).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.ask(json!({ "action": "sit", "scheduleId": null, "calendarId": crew.people[0].calendar })).await;
    let page = crew.page().await;
    assert_eq!((&page["nobody"], &page["slots"]), (&json!(true), &json!([])));
    assert_eq!(crew.setup(0).await["people"][0]["problems"], json!(["hours"]));
    assert_eq!(crew.book("09:00").await.0, 409);
    // Nor can a calendar of ours make the link.
    crew.people[0].sit(&crew.team).await;
    assert_eq!(crew.page().await["nobody"], false);
    crew.save(json!({ "places": [{ "id": Uuid::new_v4(), "kind": "meet" }] }), json!({})).await;
    assert_eq!(crew.page().await["nobody"], true);
}

#[tokio::test]
async fn an_account_that_is_signed_out_keeps_them_out() {
    let (api, tokens) = api_for(2).await;
    let crew = Crew::open(&api, &tokens).await;
    let (account, calendar) = (Uuid::new_v4(), Uuid::new_v4());
    let ben = &crew.people[1];
    ben.force(&format!("insert into connection (workspace_id, id, user_id, provider, account, tz, state) values ('{}', '{account}', '{}', 'icloud', 'x', 'UTC', 'signIn')", ben.workspace, crew.ids[1])).await;
    ben.force(&format!("insert into calendar (workspace_id, id, version, name, color, visible, connection_id) values ('{}', '{calendar}', 1, 'x', 'blue', true, '{account}')", ben.workspace)).await;
    assert_eq!([crew.with("09:00").await, crew.with("10:00").await], ["Ada", "Ada"]);
    assert_eq!(crew.setup(0).await["people"][1]["problems"], json!(["signIn"]));
    assert_eq!(crew.setup(1).await["people"][1]["problems"], json!(["signIn"]));
}

#[tokio::test]
async fn people_and_teams_share_the_names() {
    let (api, tokens) = api_for(2).await;
    let crew = Crew::open(&api, &tokens).await;
    let ben = &crew.people[1];
    let page = |handle: &str| json!({ "action": "savePage", "page": { "handle": handle, "name": "Ben" }, "tz": "UTC", "hours": "x" });
    assert_eq!(ben.at("POST", "booking", Some(page(&crew.handle))).await.0, 409);
    let own = format!("b-{}", &Uuid::new_v4().simple().to_string()[..20]);
    assert_eq!(ben.at("POST", "booking", Some(page(&own))).await.0, 200);
    assert_eq!(crew.command(0, json!({ "action": "savePage", "page": { "handle": own } })).await.0, 409);
}

#[tokio::test]
async fn administrators_answer_for_everyone() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.save(json!({ "confirm": true }), json!({ "hosts": [{ "id": crew.ids[0], "priority": "low" }] })).await;
    let booked = crew.book("09:00").await.1;
    let id = &booked["ticket"]["id"];
    assert_eq!((&booked["ticket"]["status"], &booked["ticket"]["with"]), (&json!("pending"), &json!("Ben")));
    assert!(crew.people[1].titles().await.is_empty());
    let setup = crew.ask(json!({ "action": "accept", "id": id })).await;
    assert_eq!(setup["bookings"][0]["status"], "accepted");
    assert_eq!(crew.people[1].titles().await, ["Beratung: Gast"]);
    // Whoever has it can call it off too.
    assert_eq!(crew.people[1].at("POST", "booking", Some(json!({ "action": "cancel", "id": id, "reason": "Krank" }))).await.0, 200);
    assert_eq!(crew.setup(0).await["bookings"][0]["reason"], "Krank");
    assert_eq!(crew.command(0, json!({ "action": "cancel", "id": Uuid::new_v4() })).await.0, 404);
}

#[tokio::test]
async fn asking_again_and_asking_too_often() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let key = key();
    let first = crew.book_as("09:00", &key, "same@example.com").await;
    assert_eq!(first.1["ticket"], crew.book_as("09:00", &key, "same@example.com").await.1["ticket"]);
    assert_eq!(crew.people[1].titles().await.len(), 0);
    // Counts for the whole team, whoever had the first one.
    crew.save(json!({ "perGuest": 1 }), json!({})).await;
    assert_eq!(crew.book_as("10:00", &common::host::key(), "same@example.com").await.0, 403);
}

#[tokio::test]
async fn whoever_joins_later_does_not_get_everything() {
    let (api, tokens) = api_for(3).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let [ada, ben, cleo] = [0, 1, 2].map(|i| crew.ids[i].clone());
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": ada }, { "id": ben }] })).await;
    for time in ["09:00", "10:00", "11:00", "12:00"] {
        crew.with(time).await;
    }
    crew.save(json!({}), json!({ "hosts": [{ "id": ada }, { "id": ben }, { "id": cleo }] })).await;
    let mut got = vec![];
    for time in ["13:00", "14:00", "15:00"] {
        got.push(crew.with(time).await);
    }
    got.sort();
    assert_eq!(got, ["Ada", "Ben", "Cleo"]);
}

#[tokio::test]
async fn whoever_was_away_neither_catches_up_nor_waits() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let [ada, ben] = [0, 1].map(|i| crew.ids[i].clone());
    let both = json!({ "everyone": false, "hosts": [{ "id": ada }, { "id": ben }] });
    crew.save(json!({}), both.clone()).await;
    for time in ["09:00", "10:00", "11:00", "12:00"] {
        crew.with(time).await;
    }
    crew.save(json!({}), json!({ "hosts": [{ "id": ada }] })).await;
    crew.save(json!({}), both).await;
    let mut got = [crew.with("13:00").await, crew.with("14:00").await, crew.with("15:00").await, crew.with("16:00").await];
    got.sort();
    assert_eq!(got, ["Ada", "Ada", "Ben", "Ben"]);
}

#[tokio::test]
async fn whoever_sits_down_late_does_not_get_everything() {
    let (api, tokens) = api_for(2).await;
    let crew = Crew::open(&api, &tokens).await;
    let ben = &crew.people[1];
    assert_eq!(crew.command(1, json!({ "action": "sit", "scheduleId": null, "calendarId": null })).await.0, 200);
    for time in ["09:00", "10:00", "11:00", "12:00"] {
        assert_eq!(crew.with(time).await, "Ada");
    }
    ben.sit(&crew.team).await;
    let mut got = [crew.with("13:00").await, crew.with("14:00").await];
    got.sort();
    assert_eq!(got, ["Ada", "Ben"]);
}

#[tokio::test]
async fn members_answer_only_for_themselves() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    crew.save(json!({ "confirm": true }), json!({ "hosts": [{ "id": crew.ids[0], "priority": "low" }] })).await;
    let bens = crew.book("09:00").await.1["ticket"].clone();
    let adas = crew.book("09:00").await.1["ticket"].clone();
    assert_eq!([&bens["with"], &adas["with"]], ["Ben", "Ada"]);
    for id in [adas["id"].clone(), json!(Uuid::new_v4())] {
        assert_eq!(crew.command(1, json!({ "action": "accept", "id": id })).await.0, 403);
    }
    assert_eq!(crew.command(1, json!({ "action": "accept", "id": bens["id"] })).await.0, 200);
    assert_eq!(crew.people[1].titles().await, ["Beratung: Gast"]);
    assert_eq!(crew.command(1, json!({ "action": "cancel", "id": bens["id"] })).await.0, 200);
    assert!(crew.people[1].titles().await.is_empty() && crew.people[0].titles().await.is_empty());
}

#[tokio::test]
async fn the_preview_does_not_tell_where_the_others_are() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let common = json!({ "home": "Kai 1, 24103 Kiel" }).as_object().unwrap().clone();
    let mut at_home = hours("Kiel");
    at_home.as_object_mut().unwrap().extend(common);
    crew.ask(json!({ "action": "saveSchedule", "schedule": at_home })).await;
    let visit = Uuid::new_v4();
    let offer = json!({ "places": [{ "id": visit, "kind": "guest" }], "travel": { "most": 120 } });
    crew.save(offer, json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }], "scheduleId": at_home["id"] })).await;
    let range = json!({ "from": text(wednesday("00:00")), "to": text(wednesday("23:00")), "place": visit, "detail": "Marienplatz 1, 80331 München" });
    let preview = format!("teams/{}/booking/preview", crew.team);
    let ask = |shared: serde_json::Value| crew.people[0].at("POST", &preview, Some(json!({ "shared": shared, "range": range })));
    // Too far for Ben, but only his guests learn that.
    let (status, seen) = ask(crew.shared.clone()).await;
    assert_eq!((status, times(&seen).len()), (200, 8), "{seen}");
    let mut own = crew.shared.clone();
    own["who"]["hosts"] = json!([{ "id": crew.ids[0] }]);
    assert_eq!(times(&ask(own).await.1).len(), 0);
}

#[tokio::test]
async fn places_nobody_can_find_are_refused() {
    let (api, tokens) = api_for(1).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let mut common = hours("Kiel");
    common["home"] = json!("Kai 1, 24103 Kiel");
    crew.ask(json!({ "action": "saveSchedule", "schedule": common })).await;
    let mut shared = crew.shared.clone();
    shared["offer"]["travel"] = json!({ "most": 120 });
    let place = |text: &str| json!([{ "id": Uuid::new_v4(), "kind": "address", "text": text }]);
    for hours in [json!(null), common["id"].clone()] {
        shared["who"]["scheduleId"] = hours;
        for (address, status) in [("Kiel", 422), ("Kai 1, 24103 Kiel", 200)] {
            shared["offer"]["places"] = place(address);
            assert_eq!(crew.command(0, json!({ "action": "saveOffer", "shared": shared })).await.0, status, "{address}");
        }
    }
    common["home"] = json!("");
    assert_eq!(crew.command(0, json!({ "action": "saveSchedule", "schedule": common })).await.0, 422, "an offer needs it");
    // A code of four digits is Austrian or Swiss.
    shared["who"]["scheduleId"] = json!(null);
    shared["offer"]["places"] = place("Stephansplatz 1, 1010 Wien");
    assert_eq!(crew.command(0, json!({ "action": "saveOffer", "shared": shared })).await.0, 200);
    crew.shared = shared;
}

#[tokio::test]
async fn whoever_takes_no_new_ones_keeps_theirs() {
    let (api, tokens) = api_for(2).await;
    let mut crew = Crew::open(&api, &tokens).await;
    let (_, booked) = crew.book("09:00").await;
    assert_eq!(booked["ticket"]["with"], "Ada");
    crew.save(json!({}), json!({ "everyone": false, "hosts": [{ "id": crew.ids[1] }], "moving": "always" })).await;
    let (status, moved) = crew.to(&booked["key"], "10:00").await;
    assert_eq!((status, &moved["with"]), (200, &json!("Ada")), "{moved}");
}

#[tokio::test]
async fn guests_of_a_team_never_see_the_page_of_a_person() {
    let (api, tokens) = api_for(1).await;
    let crew = Crew::open(&api, &tokens).await;
    let handle = format!("p-{}", &Uuid::new_v4().simple().to_string()[..20]);
    let page = json!({ "action": "savePage", "page": { "handle": handle, "name": "Ada privat" }, "tz": "UTC", "hours": "x" });
    assert_eq!(crew.people[0].at("POST", "booking", Some(page)).await.0, 200);
    let (_, booked) = crew.book("09:00").await;
    assert_eq!(crew.people[0].at("POST", &format!("teams/{}", crew.team), Some(json!({ "action": "delete" }))).await.0, 200);
    let (status, seen) = crew.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!((status, &seen["host"], &seen["handle"]), (200, &json!("Ada"), &json!("")), "{seen}");
}
