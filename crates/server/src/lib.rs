//! HTTP API. Handlers translate between HTTP and `app::Service`, nothing else.

mod assistant;
mod billing;
mod booking;
mod brand;
mod ferriskey;
mod grant;
pub mod link;
mod mcp;
mod oidc;
pub mod post;
mod providers;
mod team;
mod web;

use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use app::mirror::Sources;
use app::sync::{Command, Connect, Provider};
use app::{ChangeSet, Error, Identity, Login, Service, Store, Subject};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, MatchedPath, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, delete, get, post};
use axum::{Extension, Json, Router};
use futures_util::{Stream, stream};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

pub use ferriskey::FerrisKey;
pub use oidc::OidcIdentity;
pub use providers::Providers;
pub use web::Web;

/// Fixed tokens for development and tests. Must never listen beyond this computer.
pub struct DevIdentity(HashMap<String, Subject>);

impl DevIdentity {
    pub fn new(tokens: impl IntoIterator<Item = (String, String)>) -> Self {
        let subject = |subject| Subject { issuer: "dev".into(), subject };
        Self(tokens.into_iter().map(|(token, user)| (token, subject(user))).collect())
    }
}
impl Identity for DevIdentity {
    async fn verify(&self, token: &str) -> Result<Login, Error> {
        let subject = self.0.get(token).cloned().ok_or(Error::Unauthenticated)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        // These tokens are never issued anew, so each use counts as a new sign-in.
        Ok(Login { subject, issued_at: now.as_secs() as i64 + 1 })
    }
    fn deletes(&self) -> bool {
        false
    }
    async fn delete(&self, _: &Subject) -> Result<(), Error> {
        Err(Error::Identity)
    }
}

/// Every route. The isolation test matches on this without a default, so a new one cannot be forgotten there.
#[derive(Debug, Clone, Copy)]
pub enum Endpoint {
    Session,
    Snapshot,
    Changes,
    Live,
    Account,
    Connections,
    Connection,
    Mirror,
    Booking,
    Preview,
    Plan,
    Billing,
    TeamBilling,
    Teams,
    Team,
    TeamBooking,
    TeamPreview,
    TeamTakers,
    Invitation,
    Brand,
    TeamBrand,
    Assistants,
    Assistant,
}

impl Endpoint {
    pub const ALL: [Self; 23] = [Self::Assistants, Self::Assistant, Self::Brand, Self::TeamBrand, Self::Session, Self::Snapshot, Self::Changes, Self::Live, Self::Account, Self::Connections, Self::Connection, Self::Mirror, Self::Booking, Self::Preview, Self::Plan, Self::Billing, Self::TeamBilling, Self::Teams, Self::Team, Self::TeamBooking, Self::TeamPreview, Self::TeamTakers, Self::Invitation];

    pub fn path(self) -> &'static str {
        match self {
            Self::Session => "/api/session",
            Self::Snapshot => "/api/workspaces/{workspace}/snapshot",
            Self::Changes => "/api/workspaces/{workspace}/changes",
            Self::Live => "/api/workspaces/{workspace}/live",
            Self::Account => "/api/workspaces/{workspace}/account",
            Self::Connections => "/api/workspaces/{workspace}/connections",
            Self::Connection => "/api/workspaces/{workspace}/connections/{connection}",
            Self::Mirror => "/api/workspaces/{workspace}/mirrors/{calendar}",
            Self::Booking => "/api/workspaces/{workspace}/booking",
            Self::Brand => "/api/workspaces/{workspace}/booking/brand",
            Self::TeamBrand => "/api/workspaces/{workspace}/teams/{team}/booking/brand",
            Self::Preview => "/api/workspaces/{workspace}/booking/preview",
            Self::Plan => "/api/workspaces/{workspace}/plan",
            Self::Billing => "/api/workspaces/{workspace}/billing",
            Self::TeamBilling => "/api/workspaces/{workspace}/teams/{team}/billing",
            Self::Teams => "/api/workspaces/{workspace}/teams",
            Self::Team => "/api/workspaces/{workspace}/teams/{team}",
            Self::TeamBooking => "/api/workspaces/{workspace}/teams/{team}/booking",
            Self::TeamPreview => "/api/workspaces/{workspace}/teams/{team}/booking/preview",
            Self::TeamTakers => "/api/workspaces/{workspace}/teams/{team}/booking/takers",
            Self::Invitation => "/api/workspaces/{workspace}/invitation",
            Self::Assistants => "/api/workspaces/{workspace}/assistants",
            Self::Assistant => "/api/workspaces/{workspace}/assistants/{assistant}",
        }
    }

    fn handler<I: Identity, S: Store, P: Provider>(self) -> MethodRouter<Arc<Service<I, S, P>>> {
        match self {
            Self::Session => get(session::<I, S, P>),
            Self::Snapshot => get(snapshot::<I, S, P>),
            Self::Changes => post(changes::<I, S, P>),
            Self::Live => get(live::<I, S, P>),
            Self::Account => delete(erase::<I, S, P>),
            Self::Connections => post(connect::<I, S, P>),
            Self::Connection => post(command::<I, S, P>).delete(disconnect::<I, S, P>),
            Self::Mirror => post(mirror::<I, S, P>),
            Self::Booking => get(booking::setup::<I, S, P>).post(booking::manage::<I, S, P>),
            Self::Brand => get(brand::show::<I, S, P>).post(brand::manage::<I, S, P>),
            Self::TeamBrand => get(brand::show_team::<I, S, P>).post(brand::manage_team::<I, S, P>),
            Self::Preview => post(booking::preview::<I, S, P>),
            Self::Plan => get(plan::<I, S, P>).post(choose::<I, S, P>),
            Self::Billing => get(billing::show::<I, S, P>).post(billing::manage::<I, S, P>),
            Self::TeamBilling => get(billing::show_team::<I, S, P>).post(billing::manage_team::<I, S, P>),
            Self::Teams => get(team::list::<I, S, P>).post(team::found::<I, S, P>),
            Self::Team => get(team::show::<I, S, P>).post(team::manage::<I, S, P>),
            Self::TeamBooking => get(team::setup::<I, S, P>).post(team::set_up::<I, S, P>),
            Self::TeamPreview => post(team::preview::<I, S, P>),
            Self::TeamTakers => post(team::takers::<I, S, P>),
            Self::Invitation => post(team::invitation::<I, S, P>),
            Self::Assistants => get(assistant::list::<I, S, P>).post(assistant::manage::<I, S, P>),
            Self::Assistant => delete(assistant::dismiss::<I, S, P>),
        }
    }
}

pub fn router<I: Identity, S: Store, P: Provider>(service: Arc<Service<I, S, P>>) -> Router {
    router_with(service, None)
}

/// With `web` people can also sign in with a browser.
pub fn router_with<I: Identity, S: Store, P: Provider>(service: Arc<Service<I, S, P>>, web: Option<Web>) -> Router {
    let site = web.as_ref().map_or(String::new(), |web| web.site.clone());
    let approvals = Approvals(web.as_ref().map(Web::approvals).unwrap_or_default());
    let sign_in = web.map_or(Router::new(), web::router);
    Endpoint::ALL
        .into_iter()
        .fold(Router::new(), |router, endpoint| router.route(endpoint.path(), endpoint.handler()))
        .route("/health", get(health::<I, S, P>))
        .merge(booking::router())
        .merge(brand::router())
        .merge(billing::router())
        .merge(assistant::router())
        .merge(mcp::router())
        .layer(Extension(booking::Site(site)))
        .layer(Extension(approvals))
        .merge(sign_in)
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .layer(middleware::from_fn(log))
        .with_state(service)
}

/// Logs the route pattern, never the address or a body.
async fn log(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().map_or("unknown", MatchedPath::as_str).to_owned();
    let (method, start) = (request.method().clone(), Instant::now());
    let response = next.run(request).await;
    tracing::info!(%method, route, status = response.status().as_u16(), ms = start.elapsed().as_millis() as u64);
    response
}

struct Failure(Error);

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(error)
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, name) = match self.0 {
            Error::Unauthenticated => (StatusCode::UNAUTHORIZED, "unauthenticated"),
            Error::Erased => (StatusCode::GONE, "erased"),
            Error::NotFound => (StatusCode::NOT_FOUND, "notFound"),
            Error::Stale => (StatusCode::CONFLICT, "stale"),
            Error::Invalid => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
            Error::Refused => (StatusCode::FORBIDDEN, "refused"),
            Error::Left => (StatusCode::LOCKED, "left"),
            Error::Plan => (StatusCode::PAYMENT_REQUIRED, "plan"),
            Error::TooMany => (StatusCode::TOO_MANY_REQUESTS, "tooMany"),
            Error::Provider => (StatusCode::BAD_GATEWAY, "provider"),
            Error::Identity => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            Error::Storage(what) => {
                tracing::error!(what, "storage failed");
                (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
            }
        };
        (status, Json(json!({ "error": name }))).into_response()
    }
}

type Reply<T> = Result<Json<T>, Failure>;

/// The token of an app, or the cookie of a browser.
fn token(headers: &HeaderMap) -> Result<String, Error> {
    if let Some(value) = headers.get(header::AUTHORIZATION) {
        let bearer = value.to_str().ok().and_then(|value| value.strip_prefix("Bearer "));
        return bearer.filter(|token| !app::is_reserved(token)).map(Into::into).ok_or(Error::Unauthenticated);
    }
    Ok(format!("{}{}", app::WEB, web::key(headers).ok_or(Error::Unauthenticated)?))
}

async fn plan<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap) -> Reply<app::plan::Included> {
    Ok(Json(service.included(&token(&headers)?, workspace).await?))
}

async fn choose<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>, Path(workspace): Path<Uuid>, headers: HeaderMap, Json(command): Json<app::plan::Command>) -> Reply<app::plan::Included> {
    Ok(Json(service.choose(&token(&headers)?, workspace, command).await?))
}

/// For the update script, and for whoever watches the server. Says nothing about anyone.
async fn health<I: Identity, S: Store, P: Provider>(State(service): State<Arc<Service<I, S, P>>>) -> Reply<serde_json::Value> {
    service.ready().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Known {
    workspace: Option<Uuid>,
    /// What the app shows its texts in.
    lang: Option<domain::Lang>,
    /// Whether the user just picked it.
    #[serde(default)]
    chosen: bool,
}

#[derive(Serialize)]
struct Opened<'a> {
    #[serde(flatten)]
    session: app::Session,
    /// Where the privacy policy is, by language.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    privacy: &'a BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    approvals: BTreeMap<&'static str, String>,
}

/// Where administrators let their organisation connect calendars, by provider.
#[derive(Clone)]
struct Approvals(BTreeMap<&'static str, String>);

async fn session<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Extension(Approvals(approvals)): Extension<Approvals>,
    Query(known): Query<Known>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let session = service.session(&token(&headers)?, known.workspace, known.lang.as_ref(), known.chosen).await?;
    Ok(Json(Opened { session, privacy: service.privacy(), approvals }).into_response())
}

async fn erase<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(workspace): Path<Uuid>,
    Query(leaving): Query<Leaving>,
    headers: HeaderMap,
) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    let left = complete(async move { service.erase(&token, workspace, leaving.anyway).await }).await?;
    Ok(Json(json!({ "signIn": left })))
}

async fn snapshot<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
) -> Reply<app::Snapshot> {
    Ok(Json(service.snapshot(&token(&headers)?, workspace).await?))
}

async fn changes<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
    body: Result<Json<ChangeSet>, JsonRejection>,
) -> Reply<app::Snapshot> {
    let token = token(&headers)?;
    // The rejection text can quote the body, so it is dropped here.
    let Json(changes) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(service.apply(&token, workspace, changes).await?))
}

async fn connect<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
    body: Result<Json<Connect>, JsonRejection>,
) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    // The rejection text can quote the password, so it is dropped here.
    let Json(request) = body.map_err(|_| Error::Invalid)?;
    Ok(Json(json!({ "id": service.connect(&token, workspace, request).await? })))
}

async fn command<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((workspace, connection)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: Result<Json<Command>, JsonRejection>,
) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    let Json(command) = body.map_err(|_| Error::Invalid)?;
    service.command(&token, workspace, connection, command).await?;
    Ok(Json(json!({})))
}

async fn disconnect<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((workspace, connection)): Path<(Uuid, Uuid)>,
    Query(leaving): Query<Leaving>,
    headers: HeaderMap,
) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    complete(async move { service.disconnect(&token, workspace, connection, leaving.anyway).await }).await?;
    Ok(Json(json!({})))
}

/// Goes on when the client hangs up. Otherwise an account could stay reserved for something that nobody does any more.
async fn complete<T: Send + 'static>(work: impl Future<Output = Result<T, app::Error>> + Send + 'static) -> Result<T, app::Error> {
    tokio::spawn(work).await.expect("the work does not panic")
}

#[derive(Deserialize)]
struct Leaving {
    /// Also when copies stay at the provider.
    #[serde(default)]
    anyway: bool,
}

async fn mirror<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path((workspace, calendar)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: Result<Json<Sources>, JsonRejection>,
) -> Reply<serde_json::Value> {
    let token = token(&headers)?;
    let Json(sources) = body.map_err(|_| Error::Invalid)?;
    service.mirror(&token, workspace, calendar, &sources).await?;
    Ok(Json(json!({})))
}

/// Then the client connects again, and whether it may is checked anew.
const LIVE: Duration = Duration::from_secs(15 * 60);
/// Clients take a connection as lost when these stop. A browser does not show comments to the page, so it is an event.
const PING: Duration = Duration::from_secs(20);

/// Sends the id of each change set, never what changed. Clients then load the new state.
async fn live<I: Identity, S: Store, P: Provider>(
    State(service): State<Arc<Service<I, S, P>>>,
    Path(workspace): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Failure> {
    let watch = service.watch(&token(&headers)?, workspace).await?;
    let end = tokio::time::Instant::now() + LIVE;
    let changes = stream::unfold(watch, move |mut watch| async move {
        let id = tokio::time::timeout_at(end, watch.next()).await.ok()??;
        Some((Ok(Event::default().data(id.to_string())), watch))
    });
    Ok(Sse::new(changes).keep_alive(KeepAlive::new().interval(PING).event(Event::default().event("ping").data("ping"))))
}
