mod common;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use common::crew::Crew;
use common::host::{Host, text, wednesday};
use common::{User, api, api_with_plans, send};
use serde_json::{Value, json};
use tower::ServiceExt;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nlogo";

fn style(color: &str) -> Option<Value> {
    Some(json!({ "action": "style", "color": color, "plain": true }))
}
fn logo(image: Option<&[u8]>) -> Option<Value> {
    Some(json!({ "action": "picture", "picture": "logo", "image": image.map(|image| BASE64_STANDARD.encode(image)) }))
}
async fn picture(user: &User<'_>, handle: &str, name: &str) -> (StatusCode, String, Vec<u8>) {
    let response = user.api.clone().oneshot(Request::get(format!("/api/looks/{handle}/{name}")).body(Body::empty()).unwrap()).await.unwrap();
    let kind = response.headers().get("content-type").map(|kind| kind.to_str().unwrap().to_owned()).unwrap_or_default();
    (response.status(), kind, to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec())
}
async fn page(user: &User<'_>, handle: &str) -> Value {
    send(user.api, None, "GET", &format!("/api/pages/{handle}"), None).await.1
}

#[tokio::test]
async fn guests_see_the_look_everywhere() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let user = &host.user;
    assert_eq!(page(user, &host.handle).await["brand"], Value::Null);
    let (status, body) = user.at("POST", "booking/brand", style("#1c4480")).await;
    assert_eq!((status, &body["color"], &body["included"]), (200, &json!("#1c4480"), &json!(true)));
    let (_, body) = user.at("POST", "booking/brand", logo(Some(PNG))).await;
    assert_eq!(body["logo"], json!(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(PNG))));
    assert_eq!(body["color"], json!("#1c4480"), "a picture leaves the rest alone");

    let brand = page(user, &host.handle).await["brand"].clone();
    assert_eq!((&brand["color"], &brand["plain"], &brand["cover"]), (&json!("#1c4480"), &json!(true), &Value::Null));
    assert_eq!(brand["logo"].as_str().unwrap().len(), 16);
    let times = format!("/api/pages/{}/{}?from={}&to={}", host.handle, host.offer["slug"].as_str().unwrap(), text(wednesday("00:00")), text(wednesday("23:00")));
    assert_eq!(send(&api, None, "GET", &times, None).await.1["brand"], brand);
    let (status, booked) = host.book("10:00").await;
    assert_eq!((status, &booked["ticket"]["brand"]), (StatusCode::OK, &brand));

    assert_eq!(picture(user, &host.handle, "logo").await, (StatusCode::OK, "image/png".into(), PNG.to_vec()));
    assert_eq!(picture(user, &host.handle, "cover").await.0, 404);
    assert_eq!(picture(user, &host.handle, "other").await.0, 404);
    assert_eq!(user.at("POST", "booking/brand", logo(None)).await.1["logo"], Value::Null);
    assert_eq!(picture(user, &host.handle, "logo").await.0, 404);
}

#[tokio::test]
async fn only_images_and_colours_get_in() {
    let (api, a, _) = api().await;
    let user = User::open(&api, &a).await;
    for wrong in [style("red"), logo(Some(b"<svg onload='alert(1)'/>")), Some(json!({ "action": "picture", "picture": "logo", "image": "???" }))] {
        assert_eq!(user.at("POST", "booking/brand", wrong).await.0, 422);
    }
}

#[tokio::test]
async fn it_comes_and_goes_with_the_plan() {
    let (api, a) = api_with_plans().await;
    let host = Host::open(&api, &a).await;
    let user = &host.user;
    assert_eq!(user.at("POST", "booking/brand", style("#1c4480")).await, (402, json!({ "error": "plan" })));
    assert_eq!(user.at("POST", "booking/brand", logo(Some(PNG))).await.0, 402);
    let plan = async |plan: &str| user.force(&format!("update workspace set plan = '{plan}' where id = '{}'", user.workspace)).await;
    plan("pro").await;
    user.at("POST", "booking/brand", style("#1c4480")).await;
    user.at("POST", "booking/brand", logo(Some(PNG))).await;
    assert_eq!(page(user, &host.handle).await["brand"]["color"], json!("#1c4480"));
    plan("personal").await;
    assert_eq!(page(user, &host.handle).await["brand"], Value::Null);
    assert_eq!(picture(user, &host.handle, "logo").await.0, 404);
    let (_, kept) = user.at("GET", "booking/brand", None).await;
    assert_eq!((&kept["color"], &kept["included"]), (&json!("#1c4480"), &json!(false)), "it stays for later");
    assert_eq!(user.at("POST", "booking/brand", logo(None)).await.0, 200, "taking away is always possible");
    // Also piece by piece, and nothing else can come.
    assert_eq!(user.at("POST", "booking/brand", style("#2563c9")).await.0, 402);
    let (status, body) = user.at("POST", "booking/brand", Some(json!({ "action": "style", "color": null, "plain": true }))).await;
    assert_eq!((status, &body["color"], &body["plain"]), (200, &Value::Null, &json!(true)));
    assert_eq!(user.at("POST", "booking/brand", style("#1c4480")).await.0, 402);
}

#[tokio::test]
async fn a_team_has_its_own_look() {
    let (api, a, b) = api().await;
    let tokens = [a, b];
    let crew = Crew::open(&api, &tokens).await;
    let path = format!("teams/{}/booking/brand", crew.team);
    assert_eq!(crew.people[1].at("POST", &path, style("#1c4480")).await.0, 403);
    assert_eq!(crew.people[0].at("POST", &path, style("#1c4480")).await.0, 200);
    assert_eq!(crew.page().await["brand"]["color"], json!("#1c4480"));
    assert_eq!(crew.book("10:00").await.1["ticket"]["brand"]["color"], json!("#1c4480"));
    assert_eq!(crew.people[0].at("GET", "booking/brand", None).await.1["color"], Value::Null, "not the one of the founder");
}
