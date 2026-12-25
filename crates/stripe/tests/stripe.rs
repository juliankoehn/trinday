//! Against a server on this computer that answers like Stripe.
use std::sync::{Arc, Mutex};

use app::Error;
use app::billing::{Address, Cashier, State};
use aws_lc_rs::hmac;
use axum::body::Bytes;
use axum::extract::State as Shared;
use axum::http::{Method, StatusCode, Uri};
use axum::{Json, Router};
use chrono::Utc;
use domain::{Interval, Plan};
use serde_json::{Value, json};
use stripe::{Keys, Stripe};

#[derive(Default)]
struct There {
    asked: Vec<String>,
    /// What this server made there, by path.
    made: Vec<(String, Value)>,
    status: String,
    gone: bool,
    down: bool,
}
type Fake = Arc<Mutex<There>>;

fn subscription(status: &str, body: &str) -> Value {
    json!({
        "id": "sub_1", "status": status, "cancel_at_period_end": body.contains("cancel_at_period_end=true"), "cancel_at": null,
        "items": { "data": [{ "id": "si_1", "quantity": if body.contains("quantity%5D=4") { 4 } else { 3 }, "current_period_start": 1_800_000_000, "current_period_end": 1_802_592_000, "price": { "recurring": { "interval": "month" } } }] }
    })
}

async fn answer(Shared(fake): Shared<Fake>, method: Method, uri: Uri, body: Bytes) -> (StatusCode, Json<Value>) {
    let mut there = fake.lock().unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    there.asked.push(format!("{method} {uri} {body}"));
    if there.down {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": { "type": "api_error" } })));
    }
    let path = uri.path().trim_start_matches("/v1/").to_owned();
    if there.gone && (path.contains("cus_1") || uri.query().is_some_and(|query| query.contains("cus_1"))) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": { "code": "resource_missing", "type": "invalid_request_error" } })));
    }
    let made = |there: &There| there.made.iter().filter(|(at, _)| *at == path).map(|(_, one)| one.clone()).collect::<Vec<_>>();
    let reply = match (method.as_str(), path.as_str()) {
        ("GET", "checkout/sessions") => json!({ "data": [{ "id": "cs_old" }] }),
        ("GET", "subscriptions") if there.status.is_empty() => json!({ "data": [] }),
        ("GET", "subscriptions") => json!({ "data": [subscription("canceled", ""), subscription(&there.status, "")] }),
        ("GET", _) => json!({ "data": made(&there) }),
        ("POST", "checkout/sessions" | "billing_portal/sessions") => json!({ "url": "https://pay.example.com/1" }),
        ("POST", "tax_rates" | "prices" | "billing_portal/configurations") => {
            let one = json!({ "id": format!("made_{}", there.made.len()), "metadata": { "made_by": "trinday-1" } });
            there.made.push((path.clone(), one.clone()));
            one
        }
        ("POST", "customers") => json!({ "id": "cus_2" }),
        ("POST", "subscriptions/sub_1") => subscription("active", &body),
        _ => json!({ "id": "cus_1" }),
    };
    (StatusCode::OK, Json(reply))
}

async fn open() -> (Stripe, Fake) {
    let fake = Fake::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(answer).with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (again(&base), fake)
}
fn again(base: &str) -> Stripe {
    Stripe::new(Keys::new("rk_test_a".into(), Some("whsec_a".into()), false).unwrap()).unwrap().moved_to(base).unwrap()
}
fn asked(fake: &Fake, what: &str) -> Vec<String> {
    fake.lock().unwrap().asked.iter().filter(|one| one.starts_with(what)).cloned().collect()
}
fn address() -> Address {
    Address { company: "Studio Nord".into(), street: "Hafenweg 1".into(), postcode: "20457".into(), city: "Hamburg".into(), email: "ada@example.com".into() }
}

#[test]
fn real_money_needs_a_second_switch() {
    let with = |key: &str, live| Keys::new(key.into(), None, live).is_ok();
    assert!(with("sk_test_a", false) && with("rk_test_a", false) && with("rk_live_a", true));
    assert!(!with("rk_live_a", false) && !with("sk_live_a", false) && !with("pk_test_a", false) && !with("", true));
    let stripe = Stripe::new(Keys::new("rk_test_a".into(), None, false).unwrap()).unwrap();
    assert!(stripe.moved_to("https://example.com").is_none(), "the key goes nowhere else");
}

#[tokio::test]
async fn paying_makes_prices_and_vat_only_once() {
    let (stripe, fake) = open().await;
    for _ in 0..2 {
        assert_eq!(stripe.checkout("cus_1", Plan::Team, Interval::Year, 3, "https://app.example.com/settings/plan?paid").await.unwrap(), "https://pay.example.com/1");
    }
    let prices = asked(&fake, "POST /v1/prices");
    assert_eq!(prices.len(), 1);
    for part in ["unit_amount=12000", "currency=eur", "recurring%5Binterval%5D=year", "tax_behavior=exclusive", "lookup_key=trinday_team_year_12000"] {
        assert!(prices[0].contains(part), "{part}");
    }
    let taxes = asked(&fake, "POST /v1/tax_rates");
    assert_eq!(taxes.len(), 1);
    assert!(taxes[0].contains("percentage=19") && taxes[0].contains("inclusive=false"));
    let pages = asked(&fake, "POST /v1/checkout/sessions ");
    assert!(pages[1].contains("quantity%5D=3") && pages[1].contains("default_tax_rates"));
    assert!(pages[1].contains("managed_payments%5Benabled%5D=false"), "Stripe is not the seller");
    assert_eq!(asked(&fake, "POST /v1/checkout/sessions/cs_old/expire").len(), 2, "nobody pays twice");
}

#[tokio::test]
async fn customers_are_changed_and_made_anew_when_they_are_gone() {
    let (stripe, fake) = open().await;
    assert_eq!(stripe.customer(Some("cus_1"), &address()).await.unwrap(), "cus_1");
    fake.lock().unwrap().gone = true;
    assert_eq!(stripe.customer(Some("cus_1"), &address()).await.unwrap(), "cus_2");
    assert_eq!(stripe.subscription("cus_1").await.unwrap(), None);
    assert_eq!(stripe.forget("cus_1").await, Ok(()));
    fake.lock().unwrap().down = true;
    assert_eq!(stripe.forget("cus_1").await, Err(Error::Provider), "it has to be tried again");
    assert_eq!(stripe.subscription("cus_1").await, Err(Error::Provider), "which is not the same as none");
}

#[tokio::test]
async fn reads_and_changes_what_someone_pays_for() {
    let (stripe, fake) = open().await;
    assert_eq!(stripe.subscription("cus_1").await.unwrap(), None);
    for (status, state) in [("active", Some(State::Paid)), ("past_due", Some(State::Late)), ("unpaid", Some(State::Unpaid)), ("incomplete", None), ("incomplete_expired", None)] {
        fake.lock().unwrap().status = status.into();
        assert_eq!(stripe.subscription("cus_1").await.unwrap().map(|one| one.state), state, "{status}");
    }
    fake.lock().unwrap().status = "active".into();
    let live = stripe.subscription("cus_1").await.unwrap().unwrap();
    assert_eq!((live.seats, live.interval, live.ending), (3, Interval::Month, false));
    assert_eq!(stripe.set_seats(&live, 4).await.unwrap().seats, 4);
    assert!(asked(&fake, "POST /v1/subscriptions")[0].contains("proration_behavior=none"));
    assert!(stripe.set_ending(&live, true).await.unwrap().ending);
}

#[test]
fn believes_only_messages_that_stripe_signed() {
    let stripe = again("http://127.0.0.1:9");
    let message = br#"{"type":"invoice.paid","data":{"object":{"customer":"cus_1"}}}"#;
    let sign = |secret: &str, at: i64| {
        let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()), &[at.to_string().as_bytes(), b".", message].concat());
        format!("t={at},v1={},v0=00", tag.as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    let now = Utc::now().timestamp();
    assert_eq!(stripe.heard(message, &sign("whsec_a", now)), Ok(Some("cus_1".into())));
    assert_eq!(stripe.heard(message, &sign("whsec_b", now)), Err(Error::Refused));
    assert_eq!(stripe.heard(message, &sign("whsec_a", now - 600)), Err(Error::Refused));
    assert_eq!(stripe.heard(&message.to_ascii_uppercase(), &sign("whsec_a", now)), Err(Error::Refused));
    for wrong in ["", "t=1", "v1=00", "t=x,v1=ää"] {
        assert_eq!(stripe.heard(message, wrong), Err(Error::Refused), "{wrong}");
    }
    let deaf = Stripe::new(Keys::new("rk_test_a".into(), None, false).unwrap()).unwrap();
    assert_eq!(deaf.heard(message, &sign("", now)), Err(Error::Refused));
}
