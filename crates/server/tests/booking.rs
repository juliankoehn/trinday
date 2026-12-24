mod common;

use axum::http::StatusCode;
use chrono::Duration;
use common::host::{Host, key, text, wednesday};
use common::{api, send};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn someone_books_moves_and_cancels() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    assert_eq!(host.ask(json!({ "action": "saveOffer", "offer": host.offer })).await["site"], "");
    assert_eq!(host.free().await.len(), 8);
    let (status, booked) = host.book("10:00").await;
    assert_eq!(status, 200, "{booked}");
    assert_eq!((&booked["ticket"]["status"], &booked["ticket"]["location"]), (&json!("accepted"), &json!("https://meet.jit.si/geheim")));
    let events = host.events().await;
    assert_eq!((events.len(), &events[0]["title"]), (1, &json!("Gespräch: Gast")));
    assert_eq!(events[0]["notes"], "Gast\ngast@example.com\nHallo");
    assert!(!host.free().await.contains(&"10:00".into()));
    assert_eq!(host.book("10:00").await.0, 409, "taken");
    assert_eq!(host.book("10:30").await.0, 409, "no start of a slot");

    let key = &booked["key"];
    let (_, own) = host.wish(key, json!({ "action": "slots", "from": text(wednesday("00:00")), "to": text(wednesday("23:00")) })).await;
    assert_eq!(own["slots"].as_array().unwrap().len(), 8, "its own time is free for it");
    let (status, moved) = host.wish(key, json!({ "action": "move", "start": text(wednesday("14:00")) })).await;
    assert_eq!((status, &moved["start"]), (StatusCode::OK, &json!(text(wednesday("14:00")))));
    assert_eq!(host.events().await[0]["when"]["start"], json!(&text(wednesday("14:00"))[..16]));
    assert!(host.free().await.contains(&"10:00".into()));

    let (status, gone) = host.wish(key, json!({ "action": "cancel", "reason": "Krank" })).await;
    assert_eq!((status, &gone["status"]), (StatusCode::OK, &json!("cancelled")));
    assert!(host.events().await.is_empty());
    assert_eq!(host.bookings().await[0]["reason"], "Krank");
    assert_eq!(host.wish(key, json!({ "action": "move", "start": text(wednesday("15:00")) })).await.0, 409);
    assert_eq!(host.wish(&json!("wrong"), json!({ "action": "show" })).await.0, 404);
}

#[tokio::test]
async fn two_at_once_get_one_time() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let all = futures_util::future::join_all((0..5).map(|_| host.book("10:00"))).await;
    assert_eq!(all.iter().filter(|(status, _)| *status == 200).count(), 1);
    assert_eq!(host.events().await.len(), 1);
}

#[tokio::test]
async fn visitors_learn_nothing_else() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.busy("09:30", "11:30").await;
    assert_eq!(host.free().await, ["12:00", "13:00", "14:00", "15:00", "16:00"]);
    let (_, page) = send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await;
    let (_, offer) = send(&api, None, "GET", &format!("/api/pages/{}/talk?from={}&to={}", host.handle, text(wednesday("00:00")), text(wednesday("23:00"))), None).await;
    for body in [&page, &offer] {
        let body = body.to_string();
        assert!(body.contains("Gespräch") && !body.contains("Arzt") && !body.contains("geheim") && !body.contains(&host.user.calendar) && !body.contains(&host.user.workspace), "{body}");
    }
    assert_eq!(page["offers"][0]["places"][0]["kind"], "online");
    host.save(json!({ "active": false })).await;
    let (_, page) = send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await;
    assert_eq!(page["offers"], json!([]));
    assert_eq!(host.book("12:00").await.0, 404);
    for path in ["/api/pages/nobody-here", "/api/pages/%27or", "/api/pages/a/b?from=x&to=y"] {
        assert_ne!(send(&api, None, "GET", path, None).await.0, 200);
    }
    let long = format!("/api/pages/{}/talk?from={}&to={}", host.handle, text(wednesday("00:00")), text(wednesday("00:00") + Duration::days(400)));
    assert_eq!(send(&api, None, "GET", &long, None).await.0, 422);
}

#[tokio::test]
async fn a_calendar_can_be_left_out() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    host.busy("09:00", "17:00").await;
    assert!(host.free().await.is_empty());
    host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada", "ignored": [host.user.calendar] }, "tz": "UTC", "hours": "Arbeitszeit" })).await;
    assert_eq!(host.free().await.len(), 8);
    assert_eq!(host.book("10:00").await.0, 200);
    assert_eq!(host.book("10:00").await.0, 409, "bookings always count");
}

#[tokio::test]
async fn the_user_can_have_the_last_word() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.save(json!({ "confirm": true, "after": 30 })).await;
    let (_, booked) = host.book("10:00").await;
    assert_eq!((&booked["ticket"]["status"], &booked["ticket"]["location"]), (&json!("pending"), &json!("")));
    assert!(host.events().await.is_empty());
    assert_eq!(host.user.snapshot().await["requests"], 1);
    let free = host.free().await;
    assert!(!free.contains(&"10:00".into()) && !free.contains(&"11:00".into()) && !free.contains(&"09:00".into()), "{free:?}");
    let id = host.bookings().await[0]["id"].clone();
    host.ask(json!({ "action": "accept", "id": id })).await;
    assert_eq!(host.events().await.len(), 1);
    assert_eq!(host.user.snapshot().await["requests"], 0);
    assert_eq!(host.try_ask(json!({ "action": "accept", "id": id })).await.0, 409);
    // Another time needs another yes.
    let (_, moved) = host.wish(&booked["key"], json!({ "action": "move", "start": text(wednesday("14:00")) })).await;
    assert_eq!(moved["status"], "pending");
    assert!(host.events().await.is_empty());
    host.ask(json!({ "action": "decline", "id": id, "reason": "Urlaub" })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!((&seen["status"], &seen["reason"]), (&json!("declined"), &json!("Urlaub")));
    assert!(host.free().await.contains(&"14:00".into()));
}

#[tokio::test]
async fn the_event_is_what_counts() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    let local = |time| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("15:00"), "end": local("16:00"), "tz": "UTC" });
    let (_, saved) = host.user.change(json!({ "events": { "upsert": [event] } })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!(seen["start"], json!(text(wednesday("15:00"))));
    let event = &saved["events"][0];
    host.user.change(json!({ "events": { "delete": [{ "id": event["id"], "version": event["version"] }] } })).await;
    let (_, seen) = host.wish(&booked["key"], json!({ "action": "show" })).await;
    assert_eq!(seen["status"], "cancelled");
    assert_eq!(host.free().await.len(), 8);
}

#[tokio::test]
async fn the_setup_belongs_to_one_user() {
    let (api, a, b) = api().await;
    let host = Host::open(&api, &a).await;
    host.book("10:00").await;
    let other = Host::open(&api, &b).await;
    assert!(other.bookings().await.is_empty());
    let id = host.bookings().await[0]["id"].clone();
    assert_eq!(other.try_ask(json!({ "action": "cancel", "id": id })).await.0, 404);
    let page = json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Eve" }, "tz": "UTC", "hours": "x" });
    assert_eq!(other.try_ask(page).await.0, 409, "the address is taken");
    // Ids of others lead nowhere.
    let mut stolen = host.offer.clone();
    stolen["slug"] = json!("mine");
    assert_eq!(other.try_ask(json!({ "action": "saveOffer", "offer": stolen })).await.0, 404);
    other.ask(json!({ "action": "deleteOffer", "id": host.offer["id"] })).await;
    other.ask(json!({ "action": "deleteSchedule", "id": host.schedule["id"] })).await;
    assert_eq!(host.free().await.len(), 7);
    assert_eq!(host.try_ask(json!({ "action": "deleteSchedule", "id": host.schedule["id"] })).await.0, 422, "in use");
}

#[tokio::test]
async fn a_deleted_calendar_closes_the_offer() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    let extra = Uuid::new_v4();
    let calendar = json!({ "id": extra, "name": "Extra", "color": "blue", "visible": true });
    host.user.change(json!({ "calendars": { "upsert": [calendar] } })).await;
    host.save(json!({ "calendarId": extra })).await;
    let (status, _) = host.user.change(json!({ "calendars": { "delete": [{ "id": extra, "version": 1 }] } })).await;
    assert_eq!(status, 200);
    assert_eq!(host.book("10:00").await.0, 404);
}

#[tokio::test]
async fn nobody_can_flood_a_page() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let mut last = StatusCode::OK;
    for _ in 0..16 {
        last = host.book("03:00").await.0;
    }
    assert_eq!(last, 429);
}

#[tokio::test]
async fn everything_goes_with_the_account() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let (status, _) = send(&api, Some(&a), "DELETE", &format!("/api/workspaces/{}/account", host.user.workspace), None).await;
    assert_eq!(status, 200);
    assert_eq!(host.wish(&booked["key"], json!({ "action": "show" })).await.0, 404);
    assert_eq!(send(&api, None, "GET", &format!("/api/pages/{}", host.handle), None).await.0, 404);
}

#[tokio::test]
async fn asking_again_gives_the_same_booking() {
    let (api, a, b) = api().await;
    let host = Host::open(&api, &a).await;
    let key = key();
    let (_, first) = host.book_with(&key, "10:00").await;
    let (status, again) = host.book_with(&key, "10:00").await;
    assert_eq!((status, &again["ticket"]["start"]), (StatusCode::OK, &first["ticket"]["start"]));
    assert_eq!(host.events().await.len(), 1);
    assert_eq!(host.book_with("short", "11:00").await.0, 422);
    let other = Host::open(&api, &b).await;
    assert_eq!(other.book_with(&key, "10:00").await.0, 409, "a key of someone else tells nothing");
}

#[tokio::test]
async fn far_away_years_cost_nothing() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let mut event = host.user.event("Täglich");
    event["when"] = json!({ "kind": "timed", "start": "2020-01-01T10:00", "end": "2020-01-01T11:00", "tz": "UTC" });
    event["rule"] = json!("FREQ=DAILY");
    assert_eq!(host.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    let begin = std::time::Instant::now();
    for (from, to) in [("9999-01-01T00:00:00Z", "9999-02-01T00:00:00Z"), ("-200000-01-02T00:00:00Z", "-200000-01-03T00:00:00Z"), ("%2B262000-01-02T00:00:00Z", "%2B262000-01-03T00:00:00Z")] {
        let (status, body) = send(&api, None, "GET", &format!("/api/pages/{}/talk?from={from}&to={to}", host.handle), None).await;
        assert!(status == 422 || body["slots"] == json!([]), "{status} {body}");
    }
    assert!(begin.elapsed().as_secs() < 2, "{:?}", begin.elapsed());
}

#[tokio::test]
async fn one_address_cannot_fill_the_calendar() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.save(json!({ "minutes": 15, "step": 15 })).await;
    let mut last = StatusCode::OK;
    for n in 0..11 {
        last = host.book(&format!("{:02}:{:02}", 9 + n / 4, n % 4 * 15)).await.0;
    }
    assert_eq!((last, host.events().await.len()), (StatusCode::FORBIDDEN, 10));
}

#[tokio::test]
async fn a_moved_booking_still_takes_its_time() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    host.ask(json!({ "action": "savePage", "page": { "handle": host.handle, "name": "Ada", "ignored": [host.user.calendar] }, "tz": "UTC", "hours": "x" })).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    let local = |time| text(wednesday(time))[..16].to_owned();
    event["when"] = json!({ "kind": "timed", "start": local("15:00"), "end": local("16:00"), "tz": "UTC" });
    host.user.change(json!({ "events": { "upsert": [event] } })).await;
    let free = host.free().await;
    assert!(free.contains(&"10:00".into()) && !free.contains(&"15:00".into()), "{free:?}");
    assert_eq!(host.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 200);
    assert!(host.events().await.is_empty());
}

#[tokio::test]
async fn a_series_is_not_cancelled_by_a_guest() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let (_, booked) = host.book("10:00").await;
    let mut event = host.events().await.remove(0);
    event["version"] = json!(1);
    event["rule"] = json!("FREQ=WEEKLY");
    assert_eq!(host.user.change(json!({ "events": { "upsert": [event] } })).await.0, 200);
    assert_eq!(host.wish(&booked["key"], json!({ "action": "cancel" })).await.0, 403);
    assert_eq!(host.events().await.len(), 1);
}

#[tokio::test]
async fn visitors_choose_and_answer() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    let (here, there, topic) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    host.save(json!({
        "lengths": [60, 120], "eventTitle": "ASA {name}", "thanks": "Bis bald", "redirect": "https://example.com/danke",
        "places": [{ "id": here, "kind": "address", "text": "Praxis" }, { "id": there, "kind": "guest" }],
        "questions": [{ "id": topic, "label": "Thema", "kind": "short", "required": true }],
    })).await;
    let answers = json!({ topic.to_string(): ["Lärm HTTPS://zoom.us/j/123456789"] });
    assert_eq!(host.choose("10:00", json!({ "place": here })).await.0, 422, "an answer is missing");
    assert_eq!(host.choose("10:00", json!({ "place": here, "minutes": 45, "answers": answers })).await.0, 422);
    assert_eq!(host.choose("16:00", json!({ "place": here, "minutes": 120, "answers": answers })).await.0, 409, "too long for the day");
    let (status, booked) = host.choose("10:00", json!({ "place": there, "detail": "Werk 2", "minutes": 120, "answers": answers })).await;
    assert_eq!(status, 200, "{booked}");
    let ticket = &booked["ticket"];
    assert_eq!((&ticket["end"], &ticket["location"]), (&json!(text(wednesday("12:00"))), &json!("Werk 2")));
    assert_eq!((&ticket["thanks"], &ticket["redirect"]), (&json!("Bis bald"), &json!("https://example.com/danke")));
    assert!(!booked.to_string().contains("Lärm"));
    let event = host.events().await.remove(0);
    assert_eq!((&event["title"], &event["location"]), (&json!("ASA Gast"), &json!("Werk 2")));
    assert_eq!(event["notes"], "Gast\ngast@example.com\nThema: Lärm zoom.us/j/123456789");
    assert_eq!(host.bookings().await[0]["answers"][0]["question"], "Thema");
    // It keeps its length and place, whatever the offer is now.
    host.save(json!({ "lengths": [], "places": [] })).await;
    let (_, moved) = host.wish(&booked["key"], json!({ "action": "move", "start": text(wednesday("13:00")) })).await;
    assert_eq!((&moved["end"], &moved["location"]), (&json!(text(wednesday("15:00"))), &json!("Werk 2")));
}

#[tokio::test]
async fn one_visitor_can_be_limited() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    host.save(json!({ "perGuest": 1 })).await;
    let (_, first) = host.choose("10:00", json!({})).await;
    assert_eq!(host.choose("11:00", json!({})).await.0, 403);
    host.wish(&first["key"], json!({ "action": "cancel" })).await;
    assert_eq!(host.choose("11:00", json!({})).await.0, 200);
}

#[tokio::test]
async fn a_preview_needs_no_saving() {
    let (api, a, b) = api().await;
    let host = Host::open(&api, &a).await;
    let other = Host::open(&api, &b).await;
    let mut draft = host.offer.clone();
    draft.as_object_mut().unwrap().extend(json!({ "title": "Entwurf", "active": false, "lengths": [60, 180] }).as_object().unwrap().clone());
    let path = format!("/api/workspaces/{}/booking/preview", host.user.workspace);
    let body = json!({ "offer": draft, "range": { "from": text(wednesday("00:00")), "to": text(wednesday("23:00")), "minutes": 180 } });
    let (status, seen) = send(&api, Some(&a), "POST", &path, Some(body.clone())).await;
    assert_eq!((status, &seen["offer"]["title"], seen["slots"].as_array().unwrap().len()), (StatusCode::OK, &json!("Entwurf"), 6), "{seen}");
    assert_eq!(host.bookings().await.len(), 0);
    assert_ne!(send(&api, Some(&b), "POST", &path, Some(body.clone())).await.0, 200);
    let own = format!("/api/workspaces/{}/booking/preview", other.user.workspace);
    assert_eq!(send(&api, Some(&b), "POST", &own, Some(body)).await.0, 404, "with a schedule of someone else");
}

#[tokio::test]
async fn an_offer_changed_elsewhere_is_not_overwritten() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let opened = host.offer.clone();
    let change = |words: &str| {
        let mut offer = opened.clone();
        offer["description"] = json!(words);
        offer
    };
    host.ask(json!({ "action": "saveOffer", "offer": change("one"), "was": opened })).await;
    let late = json!({ "action": "saveOffer", "offer": change("two"), "was": opened });
    assert_eq!(host.try_ask(late).await.0, 403);
    host.ask(json!({ "action": "saveOffer", "offer": change("two"), "was": change("one") })).await;
    // What would show a code for a call to strangers.
    let mut code = opened.clone();
    code["places"] = json!([{ "id": Uuid::new_v4(), "kind": "online", "text": "Zoom 123 456 789" }]);
    assert_eq!(host.try_ask(json!({ "action": "saveOffer", "offer": code })).await.0, 422);
}

#[tokio::test]
async fn the_way_there_has_to_fit() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    let (office, visit) = (Uuid::new_v4(), Uuid::new_v4());
    let places = json!([{ "id": office, "kind": "address", "text": "Kai 1, 24103 Kiel" }, { "id": visit, "kind": "guest" }]);
    let plain = host.offer.clone();
    let offer = |over: serde_json::Value| {
        let mut offer = plain.clone();
        offer.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        json!({ "action": "saveOffer", "offer": offer })
    };
    let travel = json!({ "places": places, "travel": { "most": 120 } });
    assert_eq!(host.try_ask(offer(travel.clone())).await.0, 422, "no place to set out from");
    let mut schedule = host.schedule.clone();
    schedule["home"] = json!("Ring 1, 20095 Hamburg");
    let setup = host.ask(json!({ "action": "saveSchedule", "schedule": schedule })).await;
    assert_eq!(setup["schedules"][0]["home"], "Ring 1, 20095 Hamburg");
    assert_eq!(host.try_ask(offer(json!({ "places": [{ "id": office, "kind": "address", "text": "Kiel" }], "travel": { "most": 120 } }))).await.0, 422, "nobody knows where that is");
    host.save(travel).await;
    schedule["home"] = json!("");
    assert_eq!(host.try_ask(json!({ "action": "saveSchedule", "schedule": schedule })).await.0, 422, "still needed");

    // From 9 to 10 in the calendar without a place, so from home.
    host.busy("09:00", "10:00").await;
    let times = async |place: Uuid, detail: &str| {
        let range = json!({ "from": text(wednesday("00:00")), "to": text(wednesday("23:00")), "place": place, "detail": detail });
        let (status, body) = send(&api, None, "POST", &format!("/api/pages/{}/talk/times", host.handle), Some(range)).await;
        assert_eq!(status, 200, "{body}");
        assert!(!body.to_string().contains("20095"), "where the user sets out from is nobody's business");
        (body["reach"].as_str().unwrap().to_owned(), body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..13].to_owned()).collect::<Vec<_>>())
    };
    let hours = |all: &[&str]| all.iter().map(|hour| (*hour).to_owned()).collect::<Vec<_>>();
    assert_eq!(times(office, "").await, ("fine".into(), hours(&["12", "13", "14", "15", "16"])));
    assert_eq!(times(visit, "Weg 3, 20095 Hamburg").await, ("fine".into(), hours(&["11", "12", "13", "14", "15", "16"])));
    assert_eq!(times(visit, "Weg 3, 80331 München").await, ("far".into(), vec![]));
    assert_eq!(times(visit, "Weg 3").await, ("unknown".into(), vec![]));
    assert_eq!(times(visit, "").await.0, "unasked");
    let gone = json!({ "from": text(wednesday("00:00")), "to": text(wednesday("23:00")), "place": Uuid::new_v4() });
    assert_eq!(send(&api, None, "POST", &format!("/api/pages/{}/talk/times", host.handle), Some(gone)).await.0, 422, "the place is gone");

    assert_eq!(host.choose("11:00", json!({ "place": office })).await.0, 409, "cannot be there yet");
    assert_eq!(host.choose("13:00", json!({ "place": visit, "detail": "Weg 3" })).await.0, 422);
    let (status, booked) = host.choose("13:00", json!({ "place": office })).await;
    assert_eq!(status, 200, "{booked}");
    // Already there, but not yet back.
    assert_eq!(times(office, "").await.1, hours(&["12", "14", "15", "16"]));
    assert_eq!(times(visit, "Weg 3, 20095 Hamburg").await.1, hours(&["16"]));
    let (_, own) = host.wish(&booked["key"], json!({ "action": "slots", "from": text(wednesday("00:00")), "to": text(wednesday("23:00")) })).await;
    assert_eq!(own["slots"].as_array().unwrap().len(), 5, "its own time and way are free for it");
    assert_eq!(host.wish(&booked["key"], json!({ "action": "move", "start": text(wednesday("11:00")) })).await.0, 409);

    // Another offer at the desk has to wait until the user is back.
    let desk = json!({ "id": Uuid::new_v4(), "slug": "desk", "places": [], "travel": null });
    host.ask(offer(desk)).await;
    let path = format!("/api/pages/{}/desk?from={}&to={}", host.handle, text(wednesday("00:00")), text(wednesday("23:00")));
    let (_, body) = send(&api, None, "GET", &path, None).await;
    let free: Vec<_> = body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..13].to_owned()).collect();
    assert_eq!(free, hours(&["10", "16"]));

    // The break after the visit comes on top of the way.
    host.save(json!({ "after": 60 })).await;
    let (_, body) = send(&api, None, "GET", &path, None).await;
    let free: Vec<_> = body["slots"].as_array().unwrap().iter().map(|slot| slot.as_str().unwrap()[11..13].to_owned()).collect();
    assert_eq!(free, hours(&["10"]));
}

#[tokio::test]
async fn a_moved_date_counts_where_it_takes_place() {
    let (api, a, _) = api().await;
    let mut host = Host::open(&api, &a).await;
    let mut schedule = host.schedule.clone();
    schedule["home"] = json!("Ring 1, 20095 Hamburg");
    host.ask(json!({ "action": "saveSchedule", "schedule": schedule })).await;
    let visit = Uuid::new_v4();
    host.save(json!({ "places": [{ "id": visit, "kind": "guest" }], "travel": { "most": 120 } })).await;
    let mut event = host.busy("09:00", "10:00").await;
    let first = async || {
        let range = json!({ "from": text(wednesday("00:00")), "to": text(wednesday("23:00")), "place": visit, "detail": "Weg 3, 24103 Kiel" });
        let (_, body) = send(&api, None, "POST", &format!("/api/pages/{}/talk/times", host.handle), Some(range)).await;
        body["slots"][0].as_str().unwrap()[11..13].to_owned()
    };
    assert_eq!(first().await, "12");
    // This Wednesday the weekly meeting is in Kiel.
    let mut changed = event.clone();
    let fields = ["title", "location", "notes", "reminders", "color", "free", "private", "guests", "answer", "when"];
    changed.as_object_mut().unwrap().retain(|name, _| fields.contains(&name.as_str()));
    changed["location"] = json!("Kai 1, 24103 Kiel");
    event["version"] = json!(1);
    event["rule"] = json!("FREQ=WEEKLY");
    event["exceptions"] = json!([{ "original": event["when"]["start"], "details": changed }]);
    let (status, body) = host.user.change(json!({ "events": { "upsert": [event] } })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(first().await, "11");
}
