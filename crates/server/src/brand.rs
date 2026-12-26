//! The look of booking pages: setting it up, and the pictures for guests.

use std::sync::Arc;

use app::brand::{Change, Picture, Whole, kind_of};
use app::sync::Provider;
use app::{Error, Identity, Service, Store};
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::from;
use crate::{Failure, Reply, token};

pub(crate) fn router<I: Identity, S: Store, P: Provider>() -> Router<Arc<Service<I, S, P>>> {
    // Not below the pages, where booking types have names of their own.
    Router::new().route("/api/looks/{handle}/{picture}", get(picture::<I, S, P>))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Command {
    Style { color: Option<String>, plain: bool },
    Picture { picture: Picture, /** In base64. */ image: Option<String> },
}

/// With the pictures in it, because the desktop app loads none from elsewhere.
#[derive(Serialize)]
pub(crate) struct Answer {
    color: Option<String>,
    plain: bool,
    logo: Option<String>,
    cover: Option<String>,
    included: bool,
}
impl From<Whole> for Answer {
    fn from(Whole { brand, logo, cover, included }: Whole) -> Self {
        let inline = |image: Option<Vec<u8>>| image.and_then(|image| Some(format!("data:{};base64,{}", kind_of(&image)?, BASE64_STANDARD.encode(&image))));
        Self { color: brand.color, plain: brand.plain, logo: inline(logo), cover: inline(cover), included }
    }
}

fn change(body: Result<Json<Command>, JsonRejection>) -> Result<Change, Error> {
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    Ok(match command {
        Command::Style { color, plain } => Change::Style { color, plain },
        Command::Picture { picture, image } => Change::Picture { picture, image: image.map(|image| BASE64_STANDARD.decode(image)).transpose().map_err(|_| Error::Invalid)? },
    })
}

pub(crate) async fn show<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<Answer> {
    Ok(Json(service.brand(&token(&headers)?, workspace, None).await?.into()))
}

pub(crate) async fn manage<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, body: Result<Json<Command>, JsonRejection>) -> Reply<Answer> {
    Ok(Json(service.set_brand(&token(&headers)?, workspace, None, change(body)?).await?.into()))
}

pub(crate) async fn show_team<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap) -> Reply<Answer> {
    Ok(Json(service.brand(&token(&headers)?, workspace, Some(team)).await?.into()))
}

pub(crate) async fn manage_team<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((workspace, team)): Path<(Uuid, Uuid)>, headers: HeaderMap, body: Result<Json<Command>, JsonRejection>) -> Reply<Answer> {
    Ok(Json(service.set_brand(&token(&headers)?, workspace, Some(team), change(body)?).await?.into()))
}

async fn picture<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path((handle, name)): Path<(String, String)>, headers: HeaderMap) -> Result<impl IntoResponse, Failure> {
    let picture = match name.as_str() {
        "logo" => Picture::Logo,
        "cover" => Picture::Cover,
        _ => return Err(Error::NotFound.into()),
    };
    let image = service.shown_picture(&from(&headers), &handle, picture).await?;
    let kind = kind_of(&image).ok_or(Error::NotFound)?;
    // Each one has an address of its own. Not for ever, because the plan can end.
    Ok(([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "public, max-age=86400"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"), (header::CONTENT_SECURITY_POLICY, "default-src 'none'")], image))
}
