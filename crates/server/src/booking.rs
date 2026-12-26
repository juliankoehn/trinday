//! Booking: the setup for the user, and the only routes that need no sign-in.

use std::net::IpAddr;
use std::sync::Arc;

use app::booking::{Command, Free, Range, Reply as Granted, Request, Setup, Sketch, Welcome, Wish};
use app::sync::Provider;
use app::{Error, Identity, Service, Store};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::extract::Request as Asked;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{Reply, token};

pub(crate) fn router<I: Identity, S: Store, P: Provider>() -> Router<Arc<Service<I, S, P>>> {
    Router::new()
        .route("/api/pages/{handle}", get(welcome::<I, S, P>))
        .route("/api/pages/{handle}/{offer}", get(free::<I, S, P>).post(book::<I, S, P>))
        .route("/api/pages/{handle}/{offer}/times", post(times::<I, S, P>))
        .route("/api/booking", post(wish::<I, S, P>))
        // Long answers in scripts that take several bytes a letter.
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(open))
}

/// Lets any website ask, because a booking page can be part of one. Nothing behind this looks at a cookie, so no website can act for someone who is signed in here.
pub(crate) async fn open(request: Asked, next: Next) -> Response {
    let asks = request.method() == Method::OPTIONS;
    let mut response = if asks { StatusCode::NO_CONTENT.into_response() } else { next.run(request).await };
    let headers = response.headers_mut();
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    if asks {
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST"));
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type"));
        headers.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("7200"));
    }
    response
}

/// Tells visitors apart. The proxy in front of us names their address last and drops what they claim themselves.
pub(crate) fn from(headers: &HeaderMap) -> String {
    let last = headers.get("x-forwarded-for").and_then(|value| value.to_str().ok()).and_then(|value| value.rsplit(',').next());
    match last.and_then(|address| address.trim().parse().ok()) {
        Some(IpAddr::V4(address)) => address.to_string(),
        // One household has a whole network of these.
        Some(IpAddr::V6(address)) => format!("{:x?}", &address.octets()[..7]),
        None => String::new(),
    }
}

/// The address of the interface, where the public pages are too. Empty during development.
#[derive(Clone)]
pub(crate) struct Site(pub String);

#[derive(Serialize)]
pub(crate) struct Answer {
    site: String,
    #[serde(flatten)]
    setup: Setup,
}

pub(crate) async fn setup<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Extension(Site(site)): Extension<Site>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<Answer> {
    Ok(Json(Answer { site, setup: service.booking_setup(&token(&headers)?, workspace).await? }))
}

pub(crate) async fn manage<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Extension(Site(site)): Extension<Site>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
    body: Result<Json<Command>, JsonRejection>,
) -> Reply<Answer> {
    let token = token(&headers)?;
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(Answer { site, setup: service.manage_booking(&token, workspace, command).await? }))
}

pub(crate) async fn preview<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, body: Result<Json<Sketch>, JsonRejection>) -> Reply<Free> {
    let token = token(&headers)?;
    let Json(sketch) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.preview(&token, workspace, sketch).await?))
}

async fn welcome<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(handle): Path<String>, headers: HeaderMap) -> Reply<Welcome> {
    Ok(Json(service.welcome(&from(&headers), &handle).await?))
}

async fn free<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((handle, offer)): Path<(String, String)>,
    range: Result<Query<Range>, QueryRejection>,
    headers: HeaderMap,
) -> Reply<Free> {
    let Query(range) = range.map_err(|_| Error::Invalid)?;
    Ok(Json(service.free(&from(&headers), &handle, &offer, range).await?))
}

/// With an address, which must not be part of ours, because those end up in logs.
async fn times<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((handle, offer)): Path<(String, String)>,
    headers: HeaderMap,
    range: Result<Json<Range>, JsonRejection>,
) -> Reply<Free> {
    let Json(range) = range.map_err(|_| Error::Invalid)?;
    Ok(Json(service.free(&from(&headers), &handle, &offer, range).await?))
}

async fn book<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((handle, offer)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Json<Request>, JsonRejection>,
) -> Reply<serde_json::Value> {
    let Json(request) = body.map_err(|_| Error::Invalid)?;
    let (from, key) = (from(&headers), request.key.clone());
    // Whoever hangs up must not leave half of it behind.
    let ticket = crate::complete(async move { service.book(&from, &handle, &offer, request).await }).await?;
    Ok(Json(json!({ "key": key, "ticket": ticket })))
}

/// The secret comes in the body, because addresses end up in logs.
#[derive(Deserialize)]
struct Held {
    key: String,
    wish: Wish,
}

async fn wish<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, headers: HeaderMap, body: Result<Json<Held>, JsonRejection>) -> Reply<Granted> {
    let Json(Held { key, wish }) = body.map_err(|_| Error::Invalid)?;
    let from = from(&headers);
    Ok(Json(crate::complete(async move { service.wish(&from, &key, wish).await }).await?))
}
