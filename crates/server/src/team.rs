//! Teams, below the own workspace of whoever asks.

use std::sync::Arc;

use app::sync::Provider;
use app::team::{Command, Founding, Team, View};
use app::booking::Free;
use app::turns::{self, Takers, TeamSetup, TeamSketch};
use app::{Error, Identity, Service, Store};
use axum::{Extension, Json};
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use domain::Text;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::booking::Site;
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
    Ok(Json(crate::complete(async move { service.manage_team(&token, workspace, team, command).await }).await?))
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

#[derive(serde::Serialize)]
pub(crate) struct Answer {
    site: String,
    #[serde(flatten)]
    setup: TeamSetup,
}

pub(crate) async fn setup<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Extension(Site(site)): Extension<Site>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> Reply<Answer> {
    Ok(Json(Answer { site, setup: service.team_setup(&token(&headers)?, workspace, team).await? }))
}

pub(crate) async fn set_up<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Extension(Site(site)): Extension<Site>,
    Path((workspace, team)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: Result<Json<turns::Command>, JsonRejection>,
) -> Reply<Answer> {
    let token = token(&headers)?;
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(Answer { site, setup: crate::complete(async move { service.manage_team_booking(&token, workspace, team, command).await }).await? }))
}

pub(crate) async fn preview<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap, body: Result<Json<TeamSketch>, JsonRejection>) -> Reply<Free> {
    let token = token(&headers)?;
    let Json(sketch) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.team_preview(&token, workspace, team, sketch).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Asked {
    of: Vec<Uuid>,
}

pub(crate) async fn takers<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap, body: Result<Json<Asked>, JsonRejection>) -> Reply<Vec<Takers>> {
    let token = token(&headers)?;
    let Json(Asked { of }) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.team_takers(&token, workspace, team, of).await?))
}
