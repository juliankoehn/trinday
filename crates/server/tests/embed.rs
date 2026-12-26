//! Booking pages can be a part of other websites, and nothing else can.
mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode};
use common::api;
use common::host::Host;
use tower::ServiceExt;

async fn ask(api: &Router, method: Method, path: &str) -> Response<Body> {
    let request = Request::builder().method(method).uri(path).header("origin", "https://studio-nord.example").header("access-control-request-method", "POST").header("access-control-request-headers", "content-type");
    api.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap()
}
fn header<'a>(response: &'a Response<Body>, name: &str) -> Option<&'a str> {
    response.headers().get(name).map(|value| value.to_str().unwrap())
}

#[tokio::test]
async fn other_websites_reach_booking_pages_and_nothing_else() {
    let (api, a, _) = api().await;
    let host = Host::open(&api, &a).await;
    let page = format!("/api/pages/{}", host.handle);
    let offer = format!("{page}/{}", host.offer["slug"].as_str().unwrap());
    for path in [&page, &offer, &format!("{offer}/times"), "/api/booking"] {
        let response = ask(&api, Method::OPTIONS, path).await;
        assert_eq!((response.status(), header(&response, "access-control-allow-origin"), header(&response, "access-control-allow-headers")), (StatusCode::NO_CONTENT, Some("*"), Some("content-type")), "{path}");
        assert_eq!(header(&response, "access-control-allow-credentials"), None, "{path}");
    }
    // A website has to be able to read what went wrong, too.
    for (path, status) in [(page.as_str(), StatusCode::OK), ("/api/pages/nobody-has-this", StatusCode::NOT_FOUND)] {
        let response = ask(&api, Method::GET, path).await;
        assert_eq!((response.status(), header(&response, "access-control-allow-origin")), (status, Some("*")), "{path}");
    }
    for path in ["/api/session", "/api/stripe", "/health", &format!("/api/workspaces/{}/booking", uuid::Uuid::nil())] {
        for method in [Method::OPTIONS, Method::GET, Method::POST] {
            assert_eq!(header(&ask(&api, method, path).await, "access-control-allow-origin"), None, "{path}");
        }
    }
}
