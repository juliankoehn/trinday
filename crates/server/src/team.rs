//! Teams, below the own workspace of whoever asks.

use std::sync::Arc;

use app::sync::Provider;
use app::team::{Command, Founding, Team, View};
use app::{Error, Identity, Service, Store};
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use domain::Text;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{Reply, token};

pub(crate) async fn list<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<Vec<Team>> {
    Ok(Json(service.teams(&token(&headers)?, workspace).await?))
}

pub(crate) async fn found<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, body: Result<Json<Founding>, JsonRejection>) -> Reply<View> {
    let token = token(&headers)?;
    let Json(founding) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.found_team(&token, workspace, founding).await?))
}

pub(crate) async fn show<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> Reply<View> {
    Ok(Json(service.team(&token(&headers)?, workspace, team).await?))
}

pub(crate) async fn manage<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((workspace, team)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: Result<Json<Command>, JsonRejection>,
) -> Reply<Option<View>> {
    let token = token(&headers)?;
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.manage_team(&token, workspace, team, command).await?))
}

/// The secret comes in the body, because addresses end up in logs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Held {
    key: String,
    /// How the others will see them. Without it nobody joins, and only the name of the team comes back.
    name: Option<Text>,
}

pub(crate) async fn invitation<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, body: Result<Json<Held>, JsonRejection>) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    let Json(Held { key, name }) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(match name {
        None => json!({ "team": service.invitation(&token, workspace, &key).await? }),
        Some(name) => json!(service.join_team(&token, workspace, &key, name).await?),
    }))
}
