//! What people pay for, and the messages of the payment service.

use std::sync::Arc;

use app::billing::{Command, View};
use app::sync::Provider;
use app::{Error, Identity, Service, Store};
use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::json;
use uuid::Uuid;

use crate::{Reply, complete, token};

type Body = Result<Json<Command>, JsonRejection>;

pub(crate) async fn show<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<View> {
    Ok(Json(service.billing(&token(&headers)?, workspace, None).await?))
}

pub(crate) async fn show_team<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> Reply<View> {
    Ok(Json(service.billing(&token(&headers)?, workspace, Some(team)).await?))
}

pub(crate) async fn manage<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, body: Body) -> Reply<View> {
    run(service, workspace, None, headers, body).await
}

pub(crate) async fn manage_team<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap, body: Body) -> Reply<View> {
    run(service, workspace, Some(team), headers, body).await
}

async fn run<I: Identity, S: Store, P: Provider>(service: Arc<Service<I, S, P>>, workspace: Uuid, team: Option<Uuid>, headers: HeaderMap, body: Body) -> Reply<View> {
    let token = token(&headers)?;
    // The rejection text can quote the address, so it is dropped here.
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(complete(async move { service.manage_billing(&token, workspace, team, command).await }).await?))
}

pub(crate) fn router<I: Identity, S: Store, P: Provider>() -> Router<Arc<Service<I, S, P>>> {
    Router::new().route("/api/stripe", post(heard::<I, S, P>)).layer(DefaultBodyLimit::max(1024 * 1024))
}

/// Nobody is signed in here. Only the signature counts.
async fn heard<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, headers: HeaderMap, message: Bytes) -> Reply<serde_json::Value> {
    let signature = headers.get("stripe-signature").and_then(|value| value.to_str().ok()).ok_or(Error::Refused)?;
    service.heard_of_payment(&message, signature).await?;
    Ok(Json(json!({})))
}
