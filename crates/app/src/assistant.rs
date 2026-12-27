//! Programs with an AI that people let into their Trinday. Each gets keys of its own that open the tools and nothing else.

use std::collections::HashSet;
use std::future::Future;

use chrono::{DateTime, Utc};
use domain::Text;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::sync::Provider;
use crate::{Access, Error, Identity, Login, Service, Store};

/// Marks a token as the key of such a program. Only `Service::assist` puts it there, after looking at the rights.
pub(crate) const AI: &str = "ai:";

/// What the user allows. Without `Read` there is no use in the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Right {
    /// See calendars and events.
    Read,
    /// Create, change and delete events, and answer invitations.
    Events,
    /// Set up calendars, copies and the booking page, and decide about bookings.
    Setup,
}
impl Right {
    pub const ALL: [Self; 3] = [Self::Read, Self::Events, Self::Setup];

    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Events => "events",
            Self::Setup => "setup",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|right| right.name() == name)
    }
}

/// What a program asked for and the user agreed to.
pub struct Entry {
    pub name: Text,
    pub client: String,
    pub redirect: String,
    /// The program shows later that it knows what this was made from.
    pub proof: String,
    pub rights: Vec<Right>,
}

/// What a program shows to get its keys.
pub struct Claim<'a> {
    pub code: &'a str,
    pub client: &'a str,
    pub redirect: &'a str,
    pub proof: &'a str,
}

/// New ones for each hour. Secrets, so only their hashes may be stored.
pub struct Keys {
    pub token: String,
    pub refresh: String,
}

/// As the user sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    pub id: Uuid,
    pub name: Text,
    #[serde(skip)]
    pub redirect: String,
    pub rights: Vec<Right>,
    pub created_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
}

/// Whom a key belongs to.
pub struct Holder {
    pub id: Uuid,
    pub login: Login,
    pub workspace_id: Uuid,
    pub rights: Vec<Right>,
}

pub trait AssistantStore: Send + Sync + 'static {
    /// The code is good for a few minutes. Fails with `TooMany` when the user has more than anyone needs.
    fn admit(&self, access: Access, entry: &Entry, code: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// Only those that fetched their keys.
    fn assistants(&self, access: Access) -> impl Future<Output = Result<Vec<Assistant>, Error>> + Send;
    fn dismiss(&self, access: Access, id: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    /// Works once per code. A wrong claim ends it too.
    fn redeem(&self, claim: &Claim<'_>, keys: &Keys) -> impl Future<Output = Result<Option<Vec<Right>>, Error>> + Send;
    /// Works once per key, and shortly after it gives the same answer again. Someone who comes with an older one stole it or was robbed,
    /// so nobody gets in with either any more.
    fn turn_keys(&self, refresh: &str, client: &str) -> impl Future<Output = Result<Option<(Keys, Vec<Right>)>, Error>> + Send;
    fn holder_of(&self, token: &str) -> impl Future<Output = Result<Option<Holder>, Error>> + Send;
    /// The events that guests booked, whatever became of the booking.
    fn booked(&self, access: Access) -> impl Future<Output = Result<HashSet<Uuid>, Error>> + Send;
    /// Forgets those that did not come back.
    fn forget_assistants(&self) -> impl Future<Output = Result<(), Error>> + Send;
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn admit(&self, token: &str, workspace_id: Uuid, entry: &Entry, code: &str) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        let name = entry.name.expose();
        let unique = entry.rights.iter().collect::<HashSet<_>>().len() == entry.rights.len();
        if !(1..=100).contains(&name.chars().count()) || name.contains(char::is_control) || !entry.rights.contains(&Right::Read) || !unique {
            return Err(Error::Invalid);
        }
        self.store.admit(access, entry, code).await
    }

    pub async fn assistants(&self, token: &str, workspace_id: Uuid) -> Result<Vec<Assistant>, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.assistants(access).await
    }

    pub async fn dismiss(&self, token: &str, workspace_id: Uuid, id: Uuid) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.dismiss(access, id).await
    }

    pub async fn redeem(&self, claim: &Claim<'_>, keys: &Keys) -> Result<Vec<Right>, Error> {
        self.store.redeem(claim, keys).await?.ok_or(Error::Unauthenticated)
    }

    pub async fn turn_keys(&self, refresh: &str, client: &str) -> Result<(Keys, Vec<Right>), Error> {
        self.store.turn_keys(refresh, client).await?.ok_or(Error::Unauthenticated)
    }

    pub(crate) async fn holder(&self, key: &str) -> Result<Holder, Error> {
        self.store.holder_of(key).await?.ok_or(Error::Unauthenticated)
    }

    /// What the holder of this key may do.
    pub async fn rights(&self, key: &str) -> Result<Vec<Right>, Error> {
        Ok(self.holder(key).await?.rights)
    }
}
