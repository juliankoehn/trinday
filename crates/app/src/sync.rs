//! Keeps the calendars of connected accounts the same here and at the provider. Knows neither HTTP nor SQL.
//!
//! There is no queue: what has to be sent is whatever differs from the last state both sides had (`Remote`),
//! so an interruption at any point loses nothing.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Call, Details, Event, Lock, Owner, Reading, Text, When, has_guests, merge, read, same_content, with_local, without_answers, write};
use futures_util::stream::{self, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

use crate::{Access, Error, Identity, Service, Store};

/// How often to look for changes while someone has the app open, and otherwise.
const OPEN: Duration = Duration::from_secs(2 * 60);
const CLOSED: Duration = Duration::from_secs(10 * 60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Clients give up on an answer after 15 seconds.
pub(crate) const CONNECTING: Duration = Duration::from_secs(12);
const ONE_SYNC: Duration = Duration::from_secs(5 * 60);
/// Longer than one sync can take.
const LEASE: Duration = Duration::from_secs(6 * 60);
const CHUNK: usize = 50;
/// Accounts that are read at the same time.
const AT_WORK: usize = 16;
/// Requests to one provider at the same time.
const AT_ONCE: usize = 6;
/// So many failures in one sync are no longer about single events.
const MOST_FAILURES: usize = 3;

#[derive(Debug, Clone)]
pub struct Credential {
    pub provider: String,
    /// For providers that everyone can run. Otherwise empty.
    pub server: String,
    pub account: Text,
    pub password: Text,
}

/// What went wrong at the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The credentials do not work.
    SignIn,
    /// May work later, at the earliest after the given time.
    Later(Option<Duration>),
    /// Someone changed the resource meanwhile.
    Changed,
    Missing,
    /// The provider will never accept this.
    Refused,
    /// The marker is too old to tell what changed since.
    Marker,
}

/// Another time for an event that the user is invited to.
pub struct Proposal {
    /// When this date of a series was planned first. Empty for all of the event.
    pub original: Option<DateTime<Utc>>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// Where the calendars of an account are.
pub struct Place {
    pub credential: Credential,
    pub home: String,
}

pub struct Found {
    pub home: String,
    /// In lower case, the preferred one first. Empty when nobody looked for them.
    pub addresses: Option<Vec<String>>,
    pub calendars: Vec<Offered>,
    /// Says something about everything there is, so what is missing is gone.
    pub complete: bool,
}

pub struct Offered {
    pub path: String,
    pub name: Text,
    /// As `#rrggbb`.
    pub color: Option<String>,
    pub writable: bool,
    /// Belongs to someone else or is shared with others.
    pub shared: bool,
    /// Comes along unless the user says otherwise.
    pub wanted: bool,
    /// Whether the provider makes video calls in it.
    pub calls: bool,
    pub marker: Option<String>,
}

/// What changed since a marker.
pub struct Listing {
    /// Path and version. Without a version it is not clear what is there.
    pub items: Vec<(String, Option<String>)>,
    pub gone: Vec<String>,
    pub marker: Option<String>,
    /// Lists everything there is, so what is missing is gone.
    pub complete: bool,
    /// What the provider told along with the list, so nobody has to ask for it again.
    pub known: Vec<Resource>,
}

pub struct Resource {
    pub path: String,
    pub etag: String,
    pub raw: Text,
}

pub enum Look {
    Is(Resource),
    Gone,
    /// The provider could not say.
    Unclear,
}

pub trait Provider: Send + Sync + 'static {
    /// Address and account in the one way to write them. `None` for what cannot be one, or for an unknown provider.
    fn login(&self, provider: &str, server: &str, account: &str) -> Option<(String, String)>;
    /// `home` from an earlier answer saves looking for it again.
    fn find(&self, credential: &Credential, home: Option<&str>) -> impl Future<Output = Result<Found, Fault>> + Send;
    fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> impl Future<Output = Result<Listing, Fault>> + Send;
    /// In the order of `paths`.
    fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> impl Future<Output = Result<Vec<Look>, Fault>> + Send;
    /// Without `etag` only if nothing is there yet.
    fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> impl Future<Output = Result<(), Fault>> + Send;
    fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> impl Future<Output = Result<(), Fault>> + Send;
    /// Asks who invited the user for another time, and answers with maybe until then. Most providers know no such thing.
    fn propose(&self, _: &Place, _: &str, _: &Proposal) -> impl Future<Output = Result<(), Fault>> + Send {
        async { Err(Fault::Refused) }
    }
    /// What takes the place of the password from now on. Some providers replace it again and again.
    fn renewed(&self, _: &Credential) -> Option<Text> {
        None
    }
    /// Gives access back that the user granted at the provider. A password has nothing to give back.
    fn leave(&self, _: &Credential) -> impl Future<Output = ()> + Send {
        async {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Still loading for the first time.
    New,
    Ready,
    /// The user has to enter the credentials again.
    SignIn,
    Unavailable,
}

/// A calendar account at a provider, as clients see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: Uuid,
    pub provider: String,
    /// For providers that everyone can run. Otherwise empty.
    pub server: String,
    pub account: Text,
    pub state: State,
    /// Seconds since 1970.
    pub synced_at: Option<i64>,
    /// Events with changes the provider did not accept.
    pub refused: Vec<Uuid>,
    /// How many events the app cannot show.
    pub unreadable: i64,
    /// All that the account has, also those the user does not want here.
    pub calendars: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub id: Uuid,
    /// As the provider calls it.
    pub name: Text,
    pub shared: bool,
    pub chosen: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Connect {
    pub provider: String,
    #[serde(default)]
    pub server: String,
    pub account: Text,
    pub password: Text,
    /// The zone for events that name none.
    pub tz: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    /// Synchronise now, and try again what was refused.
    Sync,
    /// Take back the refused change of an event.
    Discard { event: Uuid },
    /// Whether a calendar of the account is wanted here. At the provider nothing changes.
    Choose { calendar: Uuid, chosen: bool },
    /// Asks who invited the user for another time. `original` names one date of a series.
    Propose { event: Uuid, original: Option<String>, start: DateTime<Utc>, end: DateTime<Utc> },
}

#[derive(Debug, Clone, Copy)]
pub struct Job {
    pub workspace: Uuid,
    pub user: Uuid,
    pub connection: Uuid,
    pub failures: i32,
}

pub struct Link {
    pub calendar: Uuid,
    pub path: String,
    pub marker: Option<String>,
    pub read_only: bool,
}

/// What both sides had in common the last time.
#[derive(Clone)]
pub struct Remote {
    pub path: String,
    /// Empty while it is not known whether the resource was created.
    pub etag: Option<String>,
    pub raw: Option<Text>,
    /// Empty for something that is no event for the app.
    pub event_id: Option<Uuid>,
    /// One of the copies this app looks after.
    pub copy: bool,
}

pub struct Known {
    pub remote: Remote,
    /// Also when it lives in another calendar now.
    pub event: Option<Event>,
}

pub struct Outgoing {
    pub calendar: Uuid,
    pub calendar_path: String,
    /// Empty when it was deleted here or moved away.
    pub event: Option<Event>,
    pub remote: Option<Remote>,
    /// The text of the event in the calendar it comes from.
    pub origin: Option<Text>,
    /// The calendar no longer accepts changes.
    pub read_only: bool,
}

pub enum Write {
    Nothing,
    /// Fails when the event has another version by now. Version 0 creates it.
    Save(Box<Event>),
    Delete { id: Uuid, version: i64 },
}

pub struct Settled {
    pub path: String,
    pub write: Write,
    /// The new common state. Empty when the provider no longer has it.
    pub remote: Option<Remote>,
    /// The version of the event that says the same as the provider, before `write`. Empty: there is still something to send.
    pub synced: Option<i64>,
    pub unreadable: bool,
}

pub enum Outcome {
    Done,
    SignIn,
    Failed { pause: Duration },
}

pub trait SyncStore: Send + Sync + 'static {
    /// An account that is already connected, also under another name, keeps its calendars and gets the new credentials.
    fn connect(&self, access: Access, tz: &str, credential: &Credential, home: &str) -> impl Future<Output = Result<Uuid, Error>> + Send;
    fn disconnect(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    /// Notes each access and what it is for.
    fn credential(&self, access: Access, connection: Uuid, purpose: &'static str) -> impl Future<Output = Result<Credential, Error>> + Send;
    /// Takes the new password, unless the user signed in anew meanwhile.
    fn renew(&self, access: Access, connection: Uuid, old: &Text, new: &Text) -> impl Future<Output = Result<(), Error>> + Send;
    /// Where the calendars are, and whose they are.
    fn origin(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(Option<String>, Owner), Error>> + Send;
    /// Makes the calendars here the ones that the account has. Also tells whether that changed something.
    /// A calendar goes only after several lists without it, because a list can be wrong.
    /// Only those the user wants come here.
    fn link(&self, access: Access, connection: Uuid, found: &Found) -> impl Future<Output = Result<(Vec<Link>, bool), Error>> + Send;

    /// Fails with `Refused` for one that bookings or copies go to, and with `Stale` while changes wait to be sent.
    fn choose(&self, access: Access, connection: Uuid, calendar: Uuid, chosen: bool) -> impl Future<Output = Result<(), Error>> + Send;

    /// Events of the workspace that are missing here although nobody deleted them, like one that was on its way
    /// to a calendar that is gone. With the calendar and account they come from. Copies are never lost: those have to go.
    fn lost(&self, access: Access) -> impl Future<Output = Result<Vec<(Uuid, Owner, Known)>, Error>> + Send;

    fn etags(&self, access: Access, calendar: Uuid) -> impl Future<Output = Result<HashMap<String, Option<String>>, Error>> + Send;
    fn known(&self, access: Access, calendar: Uuid, paths: &[String]) -> impl Future<Output = Result<Vec<Known>, Error>> + Send;
    /// Completely or not at all. Tells whether events changed.
    fn settle(&self, access: Access, calendar: Uuid, settled: Vec<Settled>) -> impl Future<Output = Result<bool, Error>> + Send;
    fn mark(&self, access: Access, calendar: Uuid, marker: Option<&str>) -> impl Future<Output = Result<(), Error>> + Send;

    /// New events first, then changed ones, then copies, then what has to go.
    fn outgoing(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<Vec<Outgoing>, Error>> + Send;
    /// Notes where an event is about to be created. False when the user deleted or moved it meanwhile.
    fn reserve(&self, access: Access, calendar: Uuid, event: Uuid, path: &str) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Does not send this version of the event again. `None` stands for its deletion.
    fn refuse(&self, access: Access, calendar: Uuid, path: &str, version: Option<i64>) -> impl Future<Output = Result<(), Error>> + Send;
    fn synced(&self, access: Access, calendar: Uuid, path: &str, version: i64) -> impl Future<Output = Result<(), Error>> + Send;
    /// The refused event with its calendar.
    fn refused(&self, access: Access, connection: Uuid, event: Uuid) -> impl Future<Output = Result<(Uuid, Known), Error>> + Send;

    /// An event with its path at the provider, unless it is a copy.
    fn found(&self, access: Access, connection: Uuid, event: Uuid) -> impl Future<Output = Result<(Event, String), Error>> + Send;

    /// Takes over one account, unless a sync is at work there.
    fn take(&self, access: Access, connection: Uuid, lease: Duration) -> impl Future<Output = Result<Option<Job>, Error>> + Send;
    /// Takes over what is due. Until `release`, or for at most `lease`, no other server gets it.
    fn due(&self, lease: Duration, most: usize) -> impl Future<Output = Result<Vec<Job>, Error>> + Send;
    fn release(&self, job: &Job) -> impl Future<Output = Result<(), Error>> + Send;
    fn start(&self, job: &Job, next: Duration) -> impl Future<Output = Result<(), Error>> + Send;
    /// Tells whether clients see something new.
    fn finish(&self, job: &Job, outcome: Outcome) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Makes accounts due that were last synchronised longer ago than `idle`.
    fn hurry(&self, access: Access, idle: Duration) -> impl Future<Output = Result<(), Error>> + Send;
    /// Makes one account due and forgets what was refused.
    fn retry(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Counts who has a workspace open.
#[derive(Clone, Default)]
pub(crate) struct Open(Arc<Mutex<HashMap<Uuid, usize>>>);

pub(crate) struct Opened(Open, Uuid);

impl Open {
    pub fn add(&self, workspace: Uuid) -> Opened {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner).entry(workspace).or_default() += 1;
        Opened(self.clone(), workspace)
    }
    fn has(&self, workspace: Uuid) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&workspace)
    }
}
impl Drop for Opened {
    fn drop(&mut self) {
        let mut open = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.1);
            }
        }
    }
}

enum Problem {
    Provider(Fault),
    Here(Error),
}
impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        Self::Provider(fault)
    }
}
impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self::Here(error)
    }
}

enum News {
    Is(Resource),
    Gone(String),
}
impl News {
    fn path(&self) -> &String {
        match self {
            Self::Is(resource) => &resource.path,
            Self::Gone(path) => path,
        }
    }
}

/// Where a sync is at work.
struct Run<'a> {
    access: Access,
    place: &'a Place,
    owner: &'a Owner,
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Checks the credentials at the provider before anything is saved. The events follow in the background.
    pub async fn connect(&self, token: &str, workspace_id: Uuid, request: Connect) -> Result<Uuid, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let (server, account) = self.provider.login(&request.provider, request.server.trim(), request.account.expose().trim()).ok_or(Error::Invalid)?;
        let credential = Credential { provider: request.provider, server, account: Text::from(account.as_str()), password: Text::from(request.password.expose().trim()) };
        let fits = |text: &Text, max| (1..=max).contains(&text.expose().len()) && !text.expose().chars().any(char::is_control);
        if !(fits(&credential.account, 254) && fits(&credential.password, 200) && domain::valid_zone(&request.tz)) {
            return Err(Error::Invalid);
        }
        // Otherwise anyone could try out passwords of others from here.
        self.attempts.take(access.user_id())?;
        let found = match timeout(CONNECTING, self.provider.find(&credential, None)).await {
            Ok(Ok(found)) => found,
            Ok(Err(Fault::SignIn)) => return Err(Error::Refused),
            _ => return Err(Error::Provider),
        };
        self.join(access, &request.tz, &credential, &found).await
    }

    /// Connects the account that someone just signed in to at its provider. Only the provider knows its name.
    pub async fn connect_granted(&self, token: &str, workspace_id: Uuid, provider: &str, grant: &str, tz: &str) -> Result<Uuid, Error> {
        let access = self.authorize(token, workspace_id).await?;
        if !domain::valid_zone(tz) || !(1..=4096).contains(&grant.len()) {
            return Err(Error::Invalid);
        }
        let mut credential = Credential { provider: provider.to_owned(), server: String::new(), account: "".into(), password: grant.into() };
        let found = match timeout(CONNECTING, self.provider.find(&credential, None)).await {
            Ok(Ok(found)) => found,
            // Also when the user left out the access to calendars.
            Ok(Err(Fault::SignIn | Fault::Refused)) => return Err(Error::Refused),
            _ => return Err(Error::Provider),
        };
        let account = found.addresses.as_ref().and_then(|all| all.first()).filter(|account| account.len() <= 254).ok_or(Error::Provider)?;
        credential.account = Text::from(account.as_str());
        self.join(access, tz, &credential, &found).await
    }

    async fn join(&self, access: Access, tz: &str, credential: &Credential, found: &Found) -> Result<Uuid, Error> {
        let id = self.store.connect(access, tz, credential, &found.home).await?;
        self.store.link(access, id, found).await?;
        self.tell(access.workspace_id());
        self.wake.notify_one();
        Ok(id)
    }

    /// Whatever goes wrong here, the account goes.
    pub(crate) async fn leave(&self, credential: Option<Credential>) {
        if let Some(credential) = credential {
            let _ = timeout(Duration::from_secs(5), self.provider.leave(&credential)).await;
        }
    }

    /// Removes the credentials and everything that came from the account. At the provider only the copies go.
    /// Fails with `Left` when some are still there, unless `anyway`.
    pub async fn disconnect(&self, token: &str, workspace_id: Uuid, connection: Uuid, anyway: bool) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        if !anyway && !self.withdraw(access, connection, CONNECTING).await? {
            return Err(Error::Left);
        }
        let credential = self.store.credential(access, connection, "disconnect").await.ok();
        self.store.disconnect(access, connection).await?;
        self.leave(credential).await;
        self.restore(access).await?;
        self.renew(access).await;
        self.tell(workspace_id);
        Ok(())
    }

    pub async fn command(&self, token: &str, workspace_id: Uuid, connection: Uuid, command: Command) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        match command {
            Command::Sync => self.store.retry(access, connection).await?,
            Command::Discard { event } => {
                let (_, owner) = self.store.origin(access, connection).await?;
                let (calendar, known) = self.store.refused(access, connection, event).await?;
                self.store.settle(access, calendar, vec![discard(known, calendar, &owner)]).await?;
                self.restore(access).await?;
            }
            Command::Choose { calendar, chosen } => {
                self.store.choose(access, connection, calendar, chosen).await?;
                self.restore(access).await?;
                self.renew(access).await;
            }
            Command::Propose { event, original, start, end } => {
                self.propose(access, connection, event, original.as_deref(), start, end).await?;
                self.store.retry(access, connection).await?;
            }
        }
        self.tell(workspace_id);
        self.wake.notify_one();
        Ok(())
    }

    async fn propose(&self, access: Access, connection: Uuid, event: Uuid, original: Option<&str>, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<(), Error> {
        if start >= end || end - start > TimeDelta::days(31) || start <= Utc::now() {
            return Err(Error::Invalid);
        }
        let (event, path) = self.store.found(access, connection, event).await?;
        let original = original.map(|key| domain::original_at(&event, key)).transpose().map_err(|_| Error::Invalid)?;
        // One time cannot stand for all dates of a series.
        if event.details.answer.is_none() || matches!(event.details.when, When::AllDay { .. }) || event.rule.is_some() != original.is_some() {
            return Err(Error::Invalid);
        }
        // Each one sends a mail to somebody else.
        self.attempts.take(access.user_id())?;
        let credential = self.store.credential(access, connection, "propose").await?;
        let home = self.store.origin(access, connection).await?.0.unwrap_or_default();
        let place = Place { credential, home };
        let done = timeout(CONNECTING, self.provider.propose(&place, &path, &Proposal { original, start, end })).await;
        if let Some(new) = self.provider.renewed(&place.credential) {
            self.store.renew(access, connection, &place.credential.password, &new).await?;
        }
        match done {
            Ok(Ok(())) => Ok(()),
            Ok(Err(Fault::Refused)) => Err(Error::Refused),
            Ok(Err(Fault::Missing)) => Err(Error::NotFound),
            _ => Err(Error::Provider),
        }
    }

    /// Lets clients load the new state.
    pub(crate) fn tell(&self, workspace: Uuid) {
        // Fails only when nobody is watching.
        let _ = self.changes.send((workspace, Uuid::nil()));
    }

    /// Runs as long as the server does.
    pub async fn sync_forever(self: Arc<Self>) {
        // However many accounts wait, only some are read at once.
        let room = Arc::new(Semaphore::new(AT_WORK));
        loop {
            if let Err(error) = self.reflect_due().await {
                tracing::warn!(%error, "copies could not be renewed");
            }
            match self.store.due(LEASE, room.available_permits()).await {
                Ok(jobs) => {
                    for job in jobs {
                        let service = self.clone();
                        // Nobody else takes one, so there is one for each.
                        let permit = room.clone().try_acquire_owned();
                        tokio::spawn(async move {
                            service.run(&job).await;
                            drop(permit);
                            // Something may have become due meanwhile.
                            service.wake.notify_one();
                        });
                    }
                }
                Err(error) => tracing::warn!(%error, "due accounts could not be read"),
            }
            let _ = timeout(Duration::from_secs(10), self.wake.notified()).await;
        }
    }

    /// Synchronises everything that is due, one after the other.
    pub async fn sync_due(&self) -> Result<(), Error> {
        for job in self.store.due(LEASE, AT_WORK).await? {
            self.run(&job).await;
        }
        Ok(())
    }

    async fn run(&self, job: &Job) {
        if let Err(error) = self.try_run(job).await {
            tracing::warn!(%error, "the state of a sync could not be saved");
        }
        if let Err(error) = self.store.release(job).await {
            tracing::warn!(%error, "an account could not be released");
        }
    }

    async fn try_run(&self, job: &Job) -> Result<(), Error> {
        // Said before, so a change made meanwhile makes it due again.
        self.store.start(job, if self.open.has(job.workspace) { OPEN } else { CLOSED }).await?;
        if !self.store.is_member(job.user, job.workspace).await? {
            return Ok(());
        }
        let access = Access { user_id: job.user, workspace_id: job.workspace };
        let mut changed = false;
        let done = timeout(ONE_SYNC, self.sync(access, job.connection, &mut changed)).await;
        let outcome = match done.unwrap_or(Err(Problem::Provider(Fault::Later(None)))) {
            Ok(()) => Outcome::Done,
            // Disconnected meanwhile.
            Err(Problem::Here(Error::NotFound)) => return Ok(()),
            Err(Problem::Provider(Fault::SignIn)) => Outcome::SignIn,
            Err(problem) => {
                let least = match problem {
                    Problem::Provider(Fault::Later(after)) => after.unwrap_or_default(),
                    Problem::Provider(_) => Duration::ZERO,
                    Problem::Here(error) => {
                        tracing::warn!(%error, "a sync failed here");
                        Duration::ZERO
                    }
                };
                let pause = Duration::from_secs(60) * 2u32.pow(job.failures.clamp(0, 6) as u32);
                Outcome::Failed { pause: pause.max(least).min(LONGEST_PAUSE) }
            }
        };
        changed |= self.store.finish(job, outcome).await?;
        if changed {
            self.tell(job.workspace);
            self.renew(access).await;
        }
        Ok(())
    }

    async fn sync(&self, access: Access, connection: Uuid, changed: &mut bool) -> Result<(), Problem> {
        let credential = self.store.credential(access, connection, "sync").await?;
        let (home, _) = self.store.origin(access, connection).await?;
        let found = match self.provider.find(&credential, home.as_deref()).await {
            Err(Fault::Missing) if home.is_some() => self.provider.find(&credential, None).await?,
            found => found?,
        };
        if let Some(new) = self.provider.renewed(&credential) {
            self.store.renew(access, connection, &credential.password, &new).await?;
        }
        let (links, linked) = self.store.link(access, connection, &found).await?;
        let (_, owner) = self.store.origin(access, connection).await?;
        *changed |= linked;
        *changed |= self.restore(access).await?;
        let place = Place { credential, home: found.home };
        let run = Run { access, place: &place, owner: &owner };
        // One calendar or event that does not work must not stop the others.
        let mut failures = Failures::default();
        for link in &links {
            let now = found.calendars.iter().find(|calendar| calendar.path == link.path).and_then(|calendar| calendar.marker.as_ref());
            if link.marker.is_none() || link.marker.as_ref() != now {
                failures.note(self.pull(&run, link, changed).await)?;
            }
        }
        // Sending can bring news that lead to something else to send.
        for _ in 0..3 {
            let outgoing = self.store.outgoing(access, connection).await?;
            if outgoing.is_empty() {
                break;
            }
            for item in outgoing {
                *changed |= failures.note(self.push(&run, item).await)?.unwrap_or(false);
            }
            if failures.first.is_some() {
                break;
            }
        }
        failures.first.map_or(Ok(()), |fault| Err(fault.into()))
    }

    /// Removes all copies from an account, also at the provider. Tells whether none is left there.
    /// What takes too long goes on with the next syncs.
    pub(crate) async fn withdraw(&self, access: Access, connection: Uuid, most: Duration) -> Result<bool, Error> {
        let end = Instant::now() + most;
        self.store.unmirror(access, connection).await?;
        self.reflect(access).await?;
        if self.store.leaving(access, connection).await? == 0 {
            return Ok(true);
        }
        // A sync at work could just be sending a copy.
        let job = loop {
            match self.store.take(access, connection, LEASE).await? {
                Some(job) => break job,
                None if Instant::now() < end => sleep(Duration::from_millis(100)).await,
                None => return Ok(false),
            }
        };
        let sent = timeout_at(end, async {
            self.restore(access).await?;
            self.send_deletions(access, connection).await
        });
        let sent = sent.await;
        self.store.release(&job).await?;
        self.wake.notify_one();
        if let Ok(Err(Problem::Here(error))) = sent {
            return Err(error);
        }
        Ok(self.store.leaving(access, connection).await? == 0)
    }

    async fn send_deletions(&self, access: Access, connection: Uuid) -> Result<(), Problem> {
        let credential = self.store.credential(access, connection, "disconnect").await?;
        let (home, owner) = self.store.origin(access, connection).await?;
        let home = self.provider.find(&credential, home.as_deref()).await?.home;
        let place = Place { credential, home };
        let run = Run { access, place: &place, owner: &owner };
        let failures = std::sync::Mutex::new(Failures::default());
        let deletions = self.store.outgoing(access, connection).await?.into_iter().filter(|item| item.event.is_none());
        let sent = stream::iter(deletions).map(|item| self.push(&run, item)).buffer_unordered(AT_ONCE);
        sent.map(|done| failures.lock().expect("nothing panics here").note(done).map(drop)).try_collect().await
    }

    /// Shows events again that are missing here without having been deleted.
    async fn restore(&self, access: Access) -> Result<bool, Error> {
        let mut changed = false;
        for (calendar, owner, known) in self.store.lost(access).await? {
            changed |= self.store.settle(access, calendar, vec![discard(known, calendar, &owner)]).await?;
        }
        Ok(changed)
    }

    async fn pull(&self, run: &Run<'_>, link: &Link, changed: &mut bool) -> Result<(), Problem> {
        let listing = match self.provider.list(run.place, &link.path, link.marker.as_deref()).await {
            Err(Fault::Marker) => self.provider.list(run.place, &link.path, None).await?,
            listing => listing?,
        };
        let etags = self.store.etags(run.access, link.calendar).await?;
        // What changes while a long list is read can be in it twice.
        let mut listed = HashSet::new();
        let mut items: Vec<_> = listing.items.into_iter().rev().filter(|(path, _)| listed.insert(path.clone())).collect();
        items.reverse();
        let mut gone: Vec<_> = listing.gone.into_iter().filter(|path| !listed.contains(path)).collect();
        if listing.complete {
            gone.extend(etags.iter().filter(|(path, etag)| etag.is_some() && !listed.contains(*path)).map(|(path, _)| path.clone()));
        }
        let gone: Vec<_> = gone.into_iter().filter(|path| etags.contains_key(path)).map(News::Gone).collect();
        for chunk in gone.chunks(CHUNK) {
            *changed |= self.settle(run, link.calendar, chunk, None).await?;
        }
        let mut told: HashMap<_, _> = listing.known.into_iter().map(|resource| (resource.path.clone(), resource)).collect();
        let new: Vec<String> = items.into_iter().filter(|(path, etag)| etag.is_none() || etags.get(path).and_then(Option::as_ref) != etag.as_ref()).map(|(path, _)| path).collect();
        let mut all = true;
        for paths in new.chunks(CHUNK) {
            let (had, missing): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|path| told.contains_key(path));
            let mut news: Vec<_> = had.iter().filter_map(|path| told.remove(path)).map(News::Is).collect();
            if !missing.is_empty() {
                news.extend(self.look(run, &link.path, &missing).await?);
            }
            *changed |= self.settle(run, link.calendar, &news, None).await?;
            if news.len() == paths.len() {
                continue;
            }
            all = false;
            let clear: HashSet<_> = news.iter().map(News::path).collect();
            let unclear = paths.iter().filter(|path| !clear.contains(path) && !etags.contains_key(*path)).map(|path| Settled {
                path: path.clone(),
                write: Write::Nothing,
                remote: Some(Remote { path: path.clone(), etag: None, raw: None, event_id: None, copy: false }),
                synced: None,
                unreadable: true,
            });
            self.store.settle(run.access, link.calendar, unclear.collect()).await?;
        }
        // With the old marker they are listed again the next time.
        if !all {
            return Ok(());
        }
        self.store.mark(run.access, link.calendar, listing.marker.as_deref()).await?;
        Ok(())
    }

    /// Leaves out what the provider could not say anything about.
    async fn look(&self, run: &Run<'_>, calendar: &str, paths: &[String]) -> Result<Vec<News>, Problem> {
        let found = self.provider.fetch(run.place, calendar, paths).await?;
        let news = found.into_iter().zip(paths).filter_map(|(found, path)| match found {
            Look::Is(resource) => Some(News::Is(resource)),
            Look::Gone => Some(News::Gone(path.clone())),
            Look::Unclear => None,
        });
        Ok(news.collect())
    }

    /// `sent` is what the provider was just given.
    async fn settle(&self, run: &Run<'_>, calendar: Uuid, news: &[News], sent: Option<&Event>) -> Result<bool, Problem> {
        let paths: Vec<_> = news.iter().map(|news| news.path().clone()).collect();
        for _ in 0..5 {
            let mut known: HashMap<_, _> = self.store.known(run.access, calendar, &paths).await?.into_iter().map(|known| (known.remote.path.clone(), known)).collect();
            let settled = news.iter().filter_map(|news| decide(news, known.remove(news.path()), sent, calendar, run.owner)).collect();
            match self.store.settle(run.access, calendar, settled).await {
                // The user changed one of the events at this moment.
                Err(Error::Stale) => {}
                done => return Ok(done?),
            }
        }
        Err(Problem::Here(Error::Stale))
    }

    async fn push(&self, run: &Run<'_>, item: Outgoing) -> Result<bool, Problem> {
        let (access, calendar) = (run.access, item.calendar);
        let Some(event) = item.event else {
            let Some(remote) = item.remote else { return Ok(false) };
            return self.push_deletion(run, calendar, &item.calendar_path, remote, item.read_only).await;
        };
        let (path, etag, raw) = match item.remote {
            Some(Remote { path, etag, raw, .. }) => (path, etag, raw),
            None => {
                let path = format!("{}{}.ics", item.calendar_path, Uuid::new_v4());
                if !self.store.reserve(access, calendar, event.id, &path).await? {
                    return Ok(false);
                }
                (path, None, None)
            }
        };
        let new = etag.is_none();
        // The name in the text is the one of the file, so a second attempt gives it the same.
        let name = path.rsplit('/').next().and_then(|file| file.strip_suffix(".ics")).filter(|_| new);
        let source = if new { item.origin.as_ref() } else { raw.as_ref() };
        let Ok(text) = write(&event, source.map(Text::expose), name, run.owner, now()) else {
            self.store.refuse(access, calendar, &path, Some(event.version)).await?;
            return Ok(true);
        };
        if !new && raw.as_ref().map(Text::expose) == Some(&text) {
            self.store.synced(access, calendar, &path, event.version).await?;
            return Ok(false);
        }
        let paths = [path];
        if item.read_only {
            self.store.refuse(access, calendar, &paths[0], Some(event.version)).await?;
            return Ok(true);
        }
        match self.provider.put(run.place, &paths[0], &text, etag.as_deref()).await {
            Ok(()) => {
                let news = self.look(run, &item.calendar_path, &paths).await?;
                // An invitation can leave the calendar once it is declined.
                let left = !new && event.locked == Some(Lock::Invitation);
                if !left && !matches!(news[..], [News::Is(_)]) {
                    return Err(Fault::Later(None).into());
                }
                // Providers may rewrite what they get, so this is what counts from now on.
                self.settle(run, calendar, &news, Some(&event)).await
            }
            Err(Fault::Changed | Fault::Missing) => {
                let news = self.look(run, &item.calendar_path, &paths).await?;
                if new && matches!(news[..], [News::Gone(_)]) {
                    // Neither there nor allowed there.
                    self.store.refuse(access, calendar, &paths[0], Some(event.version)).await?;
                    return Ok(true);
                }
                self.settle(run, calendar, &news, None).await
            }
            Err(Fault::Refused) => {
                self.store.refuse(access, calendar, &paths[0], Some(event.version)).await?;
                Ok(true)
            }
            Err(fault) => Err(fault.into()),
        }
    }

    async fn push_deletion(&self, run: &Run<'_>, calendar: Uuid, calendar_path: &str, remote: Remote, read_only: bool) -> Result<bool, Problem> {
        let gone = |path: &str| Settled { path: path.to_owned(), write: Write::Nothing, remote: None, synced: None, unreadable: false };
        let done = if read_only { Err(Fault::Refused) } else { self.provider.delete(run.place, &remote.path, remote.etag.as_deref()).await };
        match done {
            Ok(()) | Err(Fault::Missing) => Ok(self.store.settle(run.access, calendar, vec![gone(&remote.path)]).await?),
            Err(Fault::Changed) => {
                let news = self.look(run, calendar_path, &[remote.path]).await?;
                self.settle(run, calendar, &news, None).await
            }
            Err(Fault::Refused) => {
                let known = self.store.known(run.access, calendar, std::slice::from_ref(&remote.path)).await?.into_iter().next();
                match known {
                    // Nobody would see a copy that comes back. It is tried again every day.
                    Some(Known { remote: known, .. }) if known.copy => {
                        self.store.refuse(run.access, calendar, &remote.path, None).await?;
                        Ok(true)
                    }
                    // It is still there, so it is shown again, and next to the one that was moved away.
                    Some(Known { remote: known, event }) if known.raw.is_some() => {
                        let event_id = if event.is_some() { Some(Uuid::new_v4()) } else { known.event_id };
                        let back = discard(Known { remote: Remote { event_id, ..known }, event: None }, calendar, run.owner);
                        let shown = matches!(back.write, Write::Save(_));
                        self.store.settle(run.access, calendar, vec![back]).await?;
                        // The user should know why.
                        if shown {
                            self.store.refuse(run.access, calendar, &remote.path, Some(1)).await?;
                        }
                        Ok(true)
                    }
                    _ => {
                        self.store.refuse(run.access, calendar, &remote.path, None).await?;
                        Ok(false)
                    }
                }
            }
            Err(fault) => Err(fault.into()),
        }
    }
}

/// What went wrong at the provider while the rest went on.
#[derive(Default)]
struct Failures {
    first: Option<Fault>,
    count: usize,
}
impl Failures {
    /// Passes on what makes it pointless to go on.
    fn note<T>(&mut self, result: Result<T, Problem>) -> Result<Option<T>, Problem> {
        match result {
            Ok(done) => Ok(Some(done)),
            Err(Problem::Provider(fault)) if !matches!(fault, Fault::SignIn | Fault::Later(Some(_))) => {
                self.first.get_or_insert(fault);
                self.count += 1;
                if self.count < MOST_FAILURES { Ok(None) } else { Err(fault.into()) }
            }
            Err(problem) => Err(problem),
        }
    }
}

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

fn event_in(raw: &Text, id: Uuid, calendar: Uuid, owner: &Owner) -> Option<Event> {
    match read(raw.expose(), id, calendar, owner) {
        Reading::Event(event) => Some(*event),
        Reading::Nothing | Reading::Unreadable => None,
    }
}

/// Goes back to what the provider has.
fn discard(known: Known, calendar: Uuid, owner: &Owner) -> Settled {
    let Known { remote, event } = known;
    let path = remote.path.clone();
    let id = remote.event_id.unwrap_or_else(Uuid::new_v4);
    let theirs = remote.raw.as_ref().and_then(|raw| event_in(raw, id, calendar, owner));
    match (theirs, event) {
        (Some(theirs), mine) => {
            let version = mine.as_ref().map_or(0, |mine| mine.version);
            let theirs = match &mine {
                Some(mine) => with_local(theirs, mine),
                None => theirs,
            };
            Settled { path, write: Write::Save(Box::new(Event { version, ..theirs })), remote: Some(remote), synced: Some(version), unreadable: false }
        }
        (None, Some(mine)) => Settled { path, write: Write::Delete { id: mine.id, version: mine.version }, remote: None, synced: None, unreadable: false },
        (None, None) => Settled { path, write: Write::Nothing, remote: None, synced: None, unreadable: false },
    }
}

/// What the provider has, without what it added when it made the call that `wished` asks for.
fn before_call(mut theirs: Event, wished: &Event) -> Event {
    if wished.call.is_none() {
        return theirs;
    }
    let plain = |text: &Text| text.expose().split_whitespace().collect::<Vec<_>>().join(" ");
    let undo = |theirs: &mut Details, wished: &Details| {
        theirs.location.clone_from(&wished.location);
        // Microsoft writes the way into the call below the notes.
        if plain(&theirs.notes).starts_with(&plain(&wished.notes)) {
            theirs.notes.clone_from(&wished.notes);
        }
    };
    theirs.call = wished.call;
    undo(&mut theirs.details, &wished.details);
    for exception in &mut theirs.exceptions {
        let known = wished.exceptions.iter().find(|known| known.original == exception.original).and_then(|known| known.details.as_ref());
        if let (Some(theirs), Some(wished)) = (&mut exception.details, known) {
            undo(theirs, wished);
        }
    }
    theirs
}

/// Brings together what the provider has now and what the app has.
/// Where both changed the same, the app's side counts, and a change counts more than a deletion.
fn decide(news: &News, known: Option<Known>, sent: Option<&Event>, calendar: Uuid, owner: &Owner) -> Option<Settled> {
    // Something from here whose creation nobody confirmed yet.
    let unconfirmed = known.as_ref().is_some_and(|known| known.remote.raw.is_none() && known.remote.event_id.is_some());
    let (remote, event) = known.map_or((None, None), |known| (Some(known.remote), known.event));
    let id = remote.as_ref().and_then(|remote| remote.event_id);
    let base = remote.as_ref().and_then(|remote| event_in(remote.raw.as_ref()?, id?, calendar, owner));
    // Moved to another calendar: here it counts as deleted.
    let (mine, moved) = match event {
        Some(event) if event.calendar_id != calendar => (None, true),
        event => (event, false),
    };
    // Nobody but the server decides about a copy. Providers may rewrite what they were just given.
    if let (News::Is(resource), Some(mine)) = (news, mine.as_ref().filter(|mine| mine.locked == Some(Lock::Copy))) {
        let theirs = event_in(&resource.raw, mine.id, calendar, owner);
        let same = sent.is_some_and(|sent| sent.version == mine.version) || theirs.is_some_and(|theirs| theirs.locked == mine.locked && same_content(&theirs, mine));
        let remote = Remote { path: resource.path.clone(), etag: Some(resource.etag.clone()), raw: Some(resource.raw.clone()), event_id: Some(mine.id), copy: true };
        return Some(Settled { path: resource.path.clone(), write: Write::Nothing, remote: Some(remote), synced: same.then_some(mine.version), unreadable: false });
    }
    // What someone else arranged goes when they call it off, whatever the user answered.
    let unsent = mine.as_ref().is_some_and(|mine| mine.locked.is_none() && base.as_ref().is_none_or(|base| !same_content(base, mine)));
    let delete = |mine: Option<Event>| mine.map_or(Write::Nothing, |mine| Write::Delete { id: mine.id, version: mine.version });

    let resource = match news {
        News::Gone(path) => {
            remote?;
            // What was changed here stays, and is created anew. Guests were told that it is off, so nobody invites them again.
            let write = if unsent && !base.as_ref().is_some_and(has_guests) { Write::Nothing } else { delete(mine) };
            return Some(Settled { path: path.clone(), write, remote: None, synced: None, unreadable: false });
        }
        News::Is(resource) => resource,
    };
    let path = resource.path.clone();
    let copy = event_in(&resource.raw, Uuid::nil(), calendar, owner).is_some_and(|event| event.locked == Some(Lock::Copy));
    let now = |event_id| Some(Remote { path: path.clone(), etag: Some(resource.etag.clone()), raw: Some(resource.raw.clone()), event_id, copy });
    let settled = |write, event_id, synced| Settled { path: path.clone(), write, remote: now(event_id), synced, unreadable: false };

    let id = id.unwrap_or_else(Uuid::new_v4);
    let theirs = match read(resource.raw.expose(), id, calendar, owner) {
        Reading::Event(event) => *event,
        // Cannot be sent, so the user decides what happens to it.
        reading if unsent => return Some(Settled { unreadable: matches!(reading, Reading::Unreadable), ..settled(Write::Nothing, Some(id), None) }),
        reading => return Some(Settled { unreadable: matches!(reading, Reading::Unreadable), ..settled(delete(mine), None, None) }),
    };
    let Some(mine) = mine else {
        // Deleted here, and nothing new there: it still has to go.
        let base = sent.or(base.as_ref());
        if unconfirmed || base.is_some_and(|base| base.locked == Some(Lock::Copy)) || base.is_some_and(|base| same_content(&without_answers(base), &without_answers(&before_call(theirs.clone(), base))) && base.locked == theirs.locked) {
            return Some(settled(Write::Nothing, Some(id), None));
        }
        let id = if moved { Uuid::new_v4() } else { id };
        return Some(settled(Write::Save(Box::new(Event { id, ..theirs })), Some(id), Some(0)));
    };

    let theirs = Event { version: mine.version, ..with_local(theirs, &mine) };
    // An unfinished creation: what is there came from here.
    let base = with_local(sent.cloned().or(base).unwrap_or_else(|| before_call(theirs.clone(), &mine)), &mine);
    // Nobody could change such an event here, so any difference only comes from reading it anew.
    let merged = if matches!(mine.locked, Some(Lock::Guests | Lock::Format | Lock::Foreign)) { theirs.clone() } else { merge(Some(&base), Some(&mine), Some(&theirs)).event.unwrap_or_else(|| theirs.clone()) };
    let merged = Event { locked: theirs.locked, organizer: theirs.organizer.clone(), version: mine.version, ..merged };
    let synced = same_content(&merged, &theirs).then_some(mine.version);
    let write = if merged == mine { Write::Nothing } else { Write::Save(Box::new(merged)) };
    Some(settled(write, Some(id), synced))
}

/// Whose calendars such a video call comes with.
pub fn maker_of(call: Call) -> &'static str {
    match call {
        Call::Meet => "googleCalendar",
        Call::Teams => "microsoft365",
    }
}

/// The colour of the app that comes closest to one of a provider.
pub fn nearest_color(hex: &str) -> &'static str {
    let digits = hex.trim_start_matches('#');
    let part = |at: usize| digits.get(at..at + 2).and_then(|two| u8::from_str_radix(two, 16).ok()).map(f32::from);
    let (Some(r), Some(g), Some(b)) = (part(0), part(2), part(4)) else { return "blue" };
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 30.0 {
        return "gray";
    }
    let sixth = match max {
        max if max == r => ((g - b) / (max - min)).rem_euclid(6.0),
        max if max == g => (b - r) / (max - min) + 2.0,
        _ => (r - g) / (max - min) + 4.0,
    };
    match sixth * 60.0 {
        hue if hue < 12.0 => "red",
        hue if hue < 65.0 => "orange",
        hue if hue < 160.0 => "green",
        hue if hue < 196.0 => "teal",
        hue if hue < 250.0 => "blue",
        hue if hue < 295.0 => "purple",
        hue if hue < 345.0 => "pink",
        _ => "red",
    }
}

#[cfg(test)]
mod tests {
    use domain::{Answer, When};

    use super::*;
    use crate::mock::{Mock, Nobody};

    const ID: Uuid = Uuid::from_u128(1);
    const CALENDAR: Uuid = Uuid::from_u128(9);
    const LINK: &str = "https://teams.microsoft.com/l/meetup-join/x";

    fn owner() -> Owner {
        Owner { tz: "Europe/Berlin".into(), addresses: vec!["kim@example.com".into()], mark: "m".into(), calendars: vec![] }
    }
    fn asking() -> Event {
        let when = When::timed("2027-01-15T10:00", "2027-01-15T11:00", "Europe/Berlin").unwrap();
        let details = Details { title: "Runde".into(), location: "".into(), notes: "Bitte\nvorbereiten".into(), reminders: vec![], color: None, free: false, private: false, guests: vec![], answer: None, when };
        Event { id: ID, calendar_id: CALENDAR, details, rule: None, exceptions: vec![], task: None, locked: None, organizer: None, call: Some(Call::Teams), version: 3 }
    }
    fn made() -> Event {
        let event = asking();
        Event { call: None, details: Details { location: LINK.into(), notes: "Bitte vorbereiten\n____\nJoin".into(), ..event.details.clone() }, ..event }
    }
    fn raw(event: &Event) -> Text {
        write(event, None, None, &owner(), chrono::DateTime::UNIX_EPOCH).unwrap().as_str().into()
    }
    /// The provider now has `theirs`. Without `base` nobody heard yet whether it has the event at all.
    fn settle(base: Option<&Event>, mine: Option<Event>, theirs: &Event) -> Settled {
        let remote = Remote { path: "p".into(), etag: base.map(|_| "1".into()), raw: base.map(raw), event_id: Some(ID), copy: false };
        let news = News::Is(Resource { path: "p".into(), etag: "2".into(), raw: raw(theirs) });
        decide(&news, Some(Known { remote, event: mine }), None, CALENDAR, &owner()).unwrap()
    }

    #[test]
    fn a_deleted_event_does_not_come_back_with_its_link() {
        let settled = settle(Some(&asking()), None, &made());
        assert!(matches!(settled.write, Write::Nothing) && settled.synced.is_none(), "it still has to go");
        let moved = Event { calendar_id: Uuid::from_u128(8), ..asking() };
        assert!(matches!(settle(Some(&asking()), Some(moved), &made()).write, Write::Nothing));
        // What someone changed there still counts.
        let theirs = Event { details: Details { title: "Neu".into(), ..made().details }, ..made() };
        assert!(matches!(settle(Some(&asking()), None, &theirs).write, Write::Save(_)));
    }

    #[test]
    fn the_link_arrives_after_an_interrupted_creation() {
        let settled = settle(None, Some(asking()), &made());
        assert_eq!(settled.synced, Some(3));
        let Write::Save(event) = settled.write else { panic!("nothing was saved") };
        assert_eq!((event.call, event.details.location.expose(), event.details.notes.expose()), (None, LINK, made().details.notes.expose()));
        // What was changed here meanwhile is kept.
        let mine = Event { details: Details { title: "Neu".into(), ..asking().details }, ..asking() };
        let settled = settle(None, Some(mine), &made());
        let Write::Save(event) = settled.write else { panic!("nothing was saved") };
        assert_eq!((settled.synced, event.details.title.expose(), event.details.location.expose()), (None, "Neu", LINK));
    }

    /// A calendar at a provider that takes everything unless `fault` says otherwise.
    #[derive(Default)]
    struct There {
        /// Path to version and text.
        items: Mutex<HashMap<String, (u32, String)>>,
        /// Met by the next change that is sent.
        fault: Mutex<Option<Fault>>,
        /// What someone else saves right before that.
        meanwhile: Mutex<Option<String>>,
    }
    impl There {
        fn put_there(&self, path: &str, raw: &str) {
            let mut items = self.items.lock().unwrap();
            let version = items.get(path).map_or(1, |(version, _)| version + 1);
            items.insert(path.into(), (version, raw.into()));
        }
        /// Whether a change may happen to what is there.
        fn check(&self, path: &str, etag: Option<&str>) -> Result<(), Fault> {
            if let Some(fault) = self.fault.lock().unwrap().take() {
                return Err(fault);
            }
            if let Some(raw) = self.meanwhile.lock().unwrap().take() {
                self.put_there(path, &raw);
            }
            let now = self.items.lock().unwrap().get(path).map(|(version, _)| version.to_string());
            if now.as_deref() == etag { Ok(()) } else { Err(Fault::Changed) }
        }
    }
    impl Provider for There {
        fn login(&self, _: &str, _: &str, _: &str) -> Option<(String, String)> {
            None
        }
        async fn find(&self, _: &Credential, _: Option<&str>) -> Result<Found, Fault> {
            let home = Offered { path: "/home/".into(), name: "Privat".into(), color: None, writable: true, shared: false, wanted: true, calls: true, marker: None };
            Ok(Found { home: "/".into(), addresses: None, calendars: vec![home], complete: true })
        }
        async fn list(&self, _: &Place, _: &str, _: Option<&str>) -> Result<Listing, Fault> {
            let items = self.items.lock().unwrap().iter().map(|(path, (version, _))| (path.clone(), Some(version.to_string()))).collect();
            Ok(Listing { items, gone: vec![], marker: None, complete: true, known: vec![] })
        }
        async fn fetch(&self, _: &Place, _: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
            let items = self.items.lock().unwrap();
            Ok(paths.iter().map(|path| items.get(path).map_or(Look::Gone, |(version, raw)| Look::Is(Resource { path: path.clone(), etag: version.to_string(), raw: raw.as_str().into() }))).collect())
        }
        async fn put(&self, _: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
            self.check(path, etag)?;
            self.put_there(path, raw);
            Ok(())
        }
        async fn delete(&self, _: &Place, path: &str, etag: Option<&str>) -> Result<(), Fault> {
            self.check(path, etag)?;
            self.items.lock().unwrap().remove(path);
            Ok(())
        }
    }

    const PATH: &str = "/home/a.ics";
    const INVITED: &str = "ORGANIZER:mailto:kim@example.com\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:ich@example.com\r\n";

    fn text(title: &str, more: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:A\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Europe/Berlin:20261223T090000\r\nDTEND;TZID=Europe/Berlin:20261223T100000\r\nSUMMARY:{title}\r\n{more}END:VEVENT\r\nEND:VCALENDAR\r\n")
    }

    struct World(Service<Nobody, Mock, There>);
    impl World {
        /// Both sides have the event.
        async fn with(raw: &str) -> Self {
            let world = Self(Service::new(Nobody, Mock::booked("gast@example.com", "ada@example.org"), There::default()));
            world.0.provider.put_there(PATH, raw);
            assert!(world.sync().await);
            world
        }
        async fn sync(&self) -> bool {
            let access = Access { user_id: Uuid::nil(), workspace_id: Uuid::nil() };
            self.0.sync(access, Uuid::nil(), &mut false).await.is_ok()
        }
        fn there(&self, raw: &str) {
            self.0.provider.put_there(PATH, raw);
        }
        fn fails(&self, fault: Fault) {
            *self.0.provider.fault.lock().unwrap() = Some(fault);
        }
        /// The texts at the provider.
        fn sent(&self) -> Vec<String> {
            self.0.provider.items.lock().unwrap().values().map(|(_, raw)| raw.clone()).collect()
        }
        fn event(&self) -> Option<Event> {
            self.0.store.0.lock().unwrap().shelf.event.clone()
        }
        fn title(&self) -> Option<String> {
            self.event().map(|event| event.details.title.expose().to_owned())
        }
        fn refused(&self) -> Option<i64> {
            self.0.store.0.lock().unwrap().shelf.refused
        }
        fn edit(&self, change: impl FnOnce(&mut Details)) {
            let mut kept = self.0.store.0.lock().unwrap();
            let event = kept.shelf.event.as_mut().unwrap();
            change(&mut event.details);
            event.version += 1;
        }
        fn delete(&self) {
            let mut kept = self.0.store.0.lock().unwrap();
            (kept.shelf.event, kept.shelf.deleted) = (None, true);
        }
    }

    #[tokio::test]
    async fn changes_on_both_sides_come_together() {
        let world = World::with(&text("Arzt", "")).await;
        // Different fields: both count.
        world.edit(|details| details.notes = "nüchtern".into());
        world.there(&text("Zahnarzt", ""));
        assert!(world.sync().await);
        let event = world.event().unwrap();
        assert_eq!((event.details.title.expose(), event.details.notes.expose()), ("Zahnarzt", "nüchtern"));
        assert!(world.sent()[0].contains("SUMMARY:Zahnarzt") && world.sent()[0].contains("DESCRIPTION:nüchtern"));
        // The same field: the one from here.
        world.edit(|details| details.title = "Von hier".into());
        world.there(&text("Von dort", ""));
        assert!(world.sync().await);
        assert_eq!(world.title().as_deref(), Some("Von hier"));
        assert!(world.sent()[0].contains("SUMMARY:Von hier"));
        // Deleted there, changed here: it stays.
        world.edit(|details| details.title = "Bleibt".into());
        world.0.provider.items.lock().unwrap().clear();
        assert!(world.sync().await);
        assert_eq!(world.title().as_deref(), Some("Bleibt"));
        assert!(world.sent().len() == 1 && world.sent()[0].contains("SUMMARY:Bleibt"));
        // Deleted here, changed there: it comes back.
        world.delete();
        let path = world.0.provider.items.lock().unwrap().keys().next().unwrap().clone();
        world.0.provider.put_there(&path, &text("Wieder da", ""));
        assert!(world.sync().await);
        assert_eq!((world.title().as_deref(), world.sent().len()), (Some("Wieder da"), 1));
    }

    #[tokio::test]
    async fn a_change_right_after_the_last_look_is_not_overwritten() {
        let world = World::with(&text("Arzt", "")).await;
        world.edit(|details| details.notes = "x".into());
        *world.0.provider.meanwhile.lock().unwrap() = Some(text("Zahnarzt", ""));
        assert!(world.sync().await);
        assert!(world.sent()[0].contains("SUMMARY:Zahnarzt") && world.sent()[0].contains("DESCRIPTION:x"), "tried again with the new version");
    }

    #[tokio::test]
    async fn a_short_failure_is_no_refusal() {
        let world = World::with(&text("Arzt", "")).await;
        world.edit(|details| details.title = "Zahnarzt".into());
        world.fails(Fault::Later(None));
        assert!(!world.sync().await);
        assert_eq!(world.refused(), None);
        assert!(world.sync().await && world.sent()[0].contains("SUMMARY:Zahnarzt"));
        world.delete();
        world.fails(Fault::Later(None));
        assert!(!world.sync().await);
        assert_eq!((world.title(), world.refused(), world.sent().len()), (None, None, 1));
        assert!(world.sync().await);
        assert!(world.title().is_none() && world.sent().is_empty());
        // Other than what the provider will never take.
        let world = World::with(&text("Arzt", "")).await;
        world.edit(|details| details.title = "Nein".into());
        world.fails(Fault::Refused);
        assert!(world.sync().await);
        assert_eq!(world.refused(), world.event().map(|event| event.version));
        assert!(world.sync().await && world.sent()[0].contains("SUMMARY:Arzt"), "not again by itself");
    }

    #[tokio::test]
    async fn an_event_that_got_guests_meanwhile_is_not_deleted() {
        let world = World::with(&text("Arzt", "")).await;
        world.delete();
        world.there(&text("Arzt", "ATTENDEE:mailto:b@example.com\r\n"));
        assert!(world.sync().await);
        assert_eq!((world.title().as_deref(), world.sent().len()), (Some("Arzt"), 1));
    }

    #[tokio::test]
    async fn an_answer_does_not_count_for_a_new_time() {
        let world = World::with(&text("Einladung", INVITED)).await;
        assert_eq!(world.event().unwrap().details.answer, Some(Answer::Open));
        world.edit(|details| details.answer = Some(Answer::Accepted));
        world.there(&text("Einladung", INVITED).replace("T090000", "T080000"));
        assert!(world.sync().await);
        let details = world.event().unwrap().details;
        assert_eq!((details.when, details.answer), (When::timed("2026-12-23T08:00", "2026-12-23T10:00", "Europe/Berlin").unwrap(), Some(Answer::Open)));
    }

    #[tokio::test]
    async fn an_invitation_that_was_called_off_goes_even_with_an_unsent_answer() {
        let world = World::with(&text("Einladung", INVITED)).await;
        world.edit(|details| details.answer = Some(Answer::Accepted));
        world.0.provider.items.lock().unwrap().clear();
        assert!(world.sync().await);
        assert!(world.title().is_none() && world.sent().is_empty());
    }
}
