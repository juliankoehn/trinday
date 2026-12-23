//! Use cases and the one permission check. Identity and storage are traits.

use std::fmt;
use std::future::Future;

use domain::{Event, Text};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::{self, error::RecvError};
use uuid::Uuid;

/// Never carries content or the text of a lower-level error, so it may be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unauthenticated,
    /// Nobody can tell right now who asks.
    Identity,
    /// Also the answer for data of others, so nobody learns that it exists.
    NotFound,
    /// Someone else changed the same thing first.
    Stale,
    Invalid,
    Storage(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthenticated => f.write_str("not signed in"),
            Self::Identity => f.write_str("the sign-in service could not be reached"),
            Self::NotFound => f.write_str("not found"),
            Self::Stale => f.write_str("changed by someone else"),
            Self::Invalid => f.write_str("invalid"),
            Self::Storage(what) => write!(f, "storage: {what}"),
        }
    }
}
impl std::error::Error for Error {}

/// Who someone is, as an OpenID Connect provider states it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Subject {
    pub issuer: String,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub user_id: Uuid,
    pub workspace_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calendar {
    pub id: Uuid,
    pub name: Text,
    pub color: String,
    pub visible: bool,
    /// For new events here. `None` leaves it to the settings of the app.
    #[serde(default)]
    pub reminders: Option<Vec<i32>>,
    #[serde(default)]
    pub all_day_reminders: Option<Vec<i32>>,
    /// Numbers from 1 to 9; the user shows all calendars of one number at once.
    #[serde(default)]
    pub sets: Vec<i16>,
    #[serde(default)]
    pub version: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Versioned {
    pub id: Uuid,
    pub version: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch<T> {
    #[serde(default = "Vec::new")]
    pub upsert: Vec<T>,
    #[serde(default)]
    pub delete: Vec<Versioned>,
}
impl<T> Default for Batch<T> {
    fn default() -> Self {
        Self { upsert: vec![], delete: vec![] }
    }
}

/// One user action. Applied completely or not at all, and only once per `id`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeSet {
    pub id: Uuid,
    #[serde(default)]
    pub calendars: Batch<Calendar>,
    #[serde(default)]
    pub events: Batch<Event>,
}

impl ChangeSet {
    fn validate(&self) -> Result<(), Error> {
        let calendars = self.calendars.upsert.iter().all(|c| {
            let name = c.name.expose().trim().chars().count();
            let reminders = [&c.reminders, &c.all_day_reminders].into_iter().flatten().all(|r| domain::valid_reminders(r));
            (1..=100).contains(&name) && domain::valid_color(&c.color) && reminders && c.sets.len() <= 9 && c.sets.iter().all(|set| (1..=9).contains(set))
        });
        if calendars && self.events.upsert.iter().all(|event| domain::validate(event).is_ok()) { Ok(()) } else { Err(Error::Invalid) }
    }
}

/// Proof that a user may use a workspace. Only `Service::authorize` can make one,
/// and the store asks for it, so no use case can skip the check.
#[derive(Debug, Clone, Copy)]
pub struct Access {
    user_id: Uuid,
    workspace_id: Uuid,
}
impl Access {
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
    pub fn workspace_id(&self) -> Uuid {
        self.workspace_id
    }
}

pub trait Identity: Send + Sync + 'static {
    fn verify(&self, token: &str) -> impl Future<Output = Result<Subject, Error>> + Send;
}

pub trait Store: Send + Sync + 'static {
    /// Creates the user with a personal workspace and a first calendar when the subject is new.
    fn open_session(&self, subject: &Subject) -> impl Future<Output = Result<Session, Error>> + Send;
    fn is_member(&self, user_id: Uuid, workspace_id: Uuid) -> impl Future<Output = Result<bool, Error>> + Send;
    fn snapshot(&self, access: Access) -> impl Future<Output = Result<Snapshot, Error>> + Send;
    fn apply(&self, access: Access, changes: ChangeSet) -> impl Future<Output = Result<Snapshot, Error>> + Send;
}

/// Tells about changes in one workspace, as they are saved.
pub struct Watch {
    workspace_id: Uuid,
    changes: broadcast::Receiver<(Uuid, Uuid)>,
}
impl Watch {
    /// The id of the next change set, or nil when some were missed. Ends with the service.
    pub async fn next(&mut self) -> Option<Uuid> {
        loop {
            match self.changes.recv().await {
                Ok((workspace, id)) if workspace == self.workspace_id => return Some(id),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => return Some(Uuid::nil()),
                Err(RecvError::Closed) => return None,
            }
        }
    }
}

pub struct Service<I, S> {
    identity: I,
    store: S,
    /// Workspace and id of each saved change set. Enough as long as one server does all the writing.
    changes: broadcast::Sender<(Uuid, Uuid)>,
}

impl<I: Identity, S: Store> Service<I, S> {
    pub fn new(identity: I, store: S) -> Self {
        Self { identity, store, changes: broadcast::Sender::new(256) }
    }

    pub async fn session(&self, token: &str) -> Result<Session, Error> {
        let subject = self.identity.verify(token).await?;
        self.store.open_session(&subject).await
    }

    pub async fn snapshot(&self, token: &str, workspace_id: Uuid) -> Result<Snapshot, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.snapshot(access).await
    }

    /// Returns what was written, with new versions.
    pub async fn apply(&self, token: &str, workspace_id: Uuid, changes: ChangeSet) -> Result<Snapshot, Error> {
        let access = self.authorize(token, workspace_id).await?;
        changes.validate()?;
        let id = changes.id;
        let saved = self.store.apply(access, changes).await?;
        // Fails only when nobody is watching.
        let _ = self.changes.send((access.workspace_id, id));
        Ok(saved)
    }

    /// Checked once, so the caller has to end it after a while and let the user ask again.
    pub async fn watch(&self, token: &str, workspace_id: Uuid) -> Result<Watch, Error> {
        let access = self.authorize(token, workspace_id).await?;
        Ok(Watch { workspace_id: access.workspace_id, changes: self.changes.subscribe() })
    }

    async fn authorize(&self, token: &str, workspace_id: Uuid) -> Result<Access, Error> {
        let user_id = self.session(token).await?.user_id;
        if self.store.is_member(user_id, workspace_id).await? { Ok(Access { user_id, workspace_id }) } else { Err(Error::NotFound) }
    }
}
