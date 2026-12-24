//! Copies of events as "Belegt" in other calendars, so others see that the time is taken and nothing else.
//!
//! A copy says nothing but when. So nobody has to remember what it stands for: the times that should be there are
//! compared with those that are.

use std::collections::HashSet;
use std::future::Future;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Details, Event, Lock, When, busy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Access, Error, Identity, Service, Store, Versioned, sync::Provider};

const TITLE: &str = "Belegt";
/// How far ahead the dates of a series are copied.
const AHEAD: TimeDelta = TimeDelta::days(183);
const MOST_SOURCES: usize = 50;

/// The events of `sources` show up in `target`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mirror {
    pub target: Uuid,
    pub sources: Vec<Uuid>,
    /// How many copies the provider did not accept.
    pub refused: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sources {
    pub sources: Vec<Uuid>,
}

/// What there is to compare for one target.
pub struct Reflection {
    pub target: Uuid,
    /// Nothing is copied there any more.
    pub ended: bool,
    pub events: Vec<Event>,
    pub copies: Vec<Event>,
}

pub trait MirrorStore: Send + Sync + 'static {
    /// Without sources nothing is copied to the target any more.
    fn mirror(&self, access: Access, target: Uuid, sources: &[Uuid]) -> impl Future<Output = Result<(), Error>> + Send;
    /// Copies nothing more to any calendar of the account.
    fn unmirror(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    fn reflections(&self, access: Access) -> impl Future<Output = Result<Vec<Reflection>, Error>> + Send;
    /// Completely or not at all.
    fn write_copies(&self, access: Access, upsert: Vec<Event>, delete: Vec<Versioned>) -> impl Future<Output = Result<(), Error>> + Send;
    /// How many copies are still at the provider, or on their way there.
    fn leaving(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<i64, Error>> + Send;
    /// Copies the provider refused to delete are tried again.
    fn insist(&self, access: Access) -> impl Future<Output = Result<(), Error>> + Send;
    /// Lets `unreflected` return the workspace again.
    fn postpone(&self, access: Access) -> impl Future<Output = Result<(), Error>> + Send;
    /// Users and workspaces with copies that nobody looked at today. Each is returned once a day.
    fn unreflected(&self) -> impl Future<Output = Result<Vec<(Uuid, Uuid)>, Error>> + Send;
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn mirror(&self, token: &str, workspace_id: Uuid, target: Uuid, sources: &[Uuid]) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        if sources.len() > MOST_SOURCES || sources.contains(&target) || sources.iter().collect::<HashSet<_>>().len() != sources.len() {
            return Err(Error::Invalid);
        }
        self.store.mirror(access, target, sources).await?;
        self.reflect(access).await?;
        self.tell(workspace_id);
        Ok(())
    }

    /// Brings all copies of a workspace up to date.
    pub(crate) async fn reflect(&self, access: Access) -> Result<(), Error> {
        // One after the other, so the last one sees everything that was saved before.
        let _turn = self.copying.lock().await;
        for _ in 0..5 {
            let (mut upsert, mut delete) = (vec![], vec![]);
            for reflection in self.store.reflections(access).await? {
                compare(reflection, Utc::now(), &mut upsert, &mut delete);
            }
            if upsert.is_empty() && delete.is_empty() {
                return Ok(());
            }
            match self.store.write_copies(access, upsert, delete).await {
                // A sync touched one of them at this moment.
                Err(Error::Stale) => {}
                done => {
                    self.wake.notify_one();
                    return done;
                }
            }
        }
        Err(Error::Stale)
    }

    /// For changes that are saved, whatever becomes of their copies. What fails is done soon after.
    pub(crate) async fn renew(&self, access: Access) {
        if let Err(error) = self.reflect(access).await {
            tracing::warn!(%error, "copies could not be renewed");
            if let Err(error) = self.store.postpone(access).await {
                tracing::warn!(%error, "copies are only renewed tomorrow");
            }
        }
    }

    /// Series go on, so their copies have to follow every day.
    pub async fn reflect_due(&self) -> Result<(), Error> {
        for (user_id, workspace_id) in self.store.unreflected().await? {
            if self.store.is_member(user_id, workspace_id).await? {
                let access = Access { user_id, workspace_id };
                // One workspace that does not work must not stop the others.
                if let Err(error) = self.store.insist(access).await {
                    tracing::warn!(%error, "refused copies are not tried again today");
                }
                self.renew(access).await;
            }
        }
        Ok(())
    }
}

fn compare(Reflection { target, ended, events, copies }: Reflection, now: DateTime<Utc>, upsert: &mut Vec<Event>, delete: &mut Vec<Versioned>) {
    // Whole days, or a copy would be missing or too much depending on the time of day.
    let until = (now + AHEAD).date_naive().and_time(chrono::NaiveTime::MIN).and_utc();
    // An event nobody can read is not shown either.
    let mut wanted: HashSet<When> = if ended { HashSet::new() } else { events.iter().flat_map(|event| busy(event, now, until).unwrap_or_default()).collect() };
    let mut spare = vec![];
    for copy in copies {
        // What is over stays as it was.
        let over = !ended && copy.details.when.ended(now);
        if !over && !wanted.remove(&copy.details.when) {
            spare.push(copy);
        }
    }
    let mut missing: Vec<_> = wanted.into_iter().collect();
    missing.sort_by_cached_key(When::sort_key);
    let mut spare = spare.into_iter();
    for when in missing {
        // Moving one is less to send than removing it and adding another.
        upsert.push(match spare.next() {
            Some(copy) => Event { details: Details { when, ..copy.details }, ..copy },
            None => copy_at(target, when),
        });
    }
    delete.extend(spare.map(|copy| Versioned { id: copy.id, version: copy.version }));
}

fn copy_at(target: Uuid, when: When) -> Event {
    let details = Details {
        title: TITLE.into(),
        location: "".into(),
        notes: "".into(),
        reminders: vec![],
        color: None,
        free: false,
        private: true,
        guests: vec![],
        answer: None,
        when,
    };
    Event { id: Uuid::new_v4(), calendar_id: target, details, rule: None, exceptions: vec![], task: None, locked: Some(Lock::Copy), organizer: None, call: None, version: 0 }
}
