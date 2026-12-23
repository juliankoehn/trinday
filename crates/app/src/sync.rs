//! Keeps the calendars of connected accounts the same here and at the provider. Knows neither HTTP nor SQL.
//!
//! There is no queue: what has to be sent is whatever differs from the last state both sides had (`Remote`),
//! so an interruption at any point loses nothing.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use domain::{Event, Reading, Text, merge, read, same_content, with_local, write};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{Access, Error, Identity, Service, Store};

/// How often to look for changes while someone has the app open, and otherwise.
const OPEN: Duration = Duration::from_secs(2 * 60);
const CLOSED: Duration = Duration::from_secs(10 * 60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Clients give up on an answer after 15 seconds.
const CONNECTING: Duration = Duration::from_secs(12);
const ONE_SYNC: Duration = Duration::from_secs(5 * 60);
const CHUNK: usize = 50;

#[derive(Debug, Clone)]
pub struct Credential {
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

/// Where the calendars of an account are.
pub struct Place {
    pub credential: Credential,
    pub home: String,
}

pub struct Found {
    pub home: String,
    pub calendars: Vec<Offered>,
}

pub struct Offered {
    pub path: String,
    pub name: Text,
    /// As `#rrggbb`.
    pub color: Option<String>,
    pub writable: bool,
    /// Belongs to someone else or is shared with others.
    pub shared: bool,
    pub marker: Option<String>,
}

/// What changed since a marker.
pub struct Listing {
    /// Path and version.
    pub items: Vec<(String, String)>,
    pub gone: Vec<String>,
    pub marker: Option<String>,
    /// Lists everything there is, so what is missing is gone.
    pub complete: bool,
}

pub struct Resource {
    pub path: String,
    pub etag: String,
    pub raw: Text,
}

pub trait Provider: Send + Sync + 'static {
    /// A fixed name to save with the account.
    fn name(&self) -> &'static str;
    /// `home` from an earlier answer saves looking for it again.
    fn find(&self, credential: &Credential, home: Option<&str>) -> impl Future<Output = Result<Found, Fault>> + Send;
    fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> impl Future<Output = Result<Listing, Fault>> + Send;
    /// In the order of `paths`. Empty where nothing is.
    fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> impl Future<Output = Result<Vec<Option<Resource>>, Fault>> + Send;
    /// Without `etag` only if nothing is there yet.
    fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> impl Future<Output = Result<(), Fault>> + Send;
    fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> impl Future<Output = Result<(), Fault>> + Send;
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
    pub account: Text,
    pub state: State,
    /// Seconds since 1970.
    pub synced_at: Option<i64>,
    /// Events with changes the provider did not accept.
    pub refused: Vec<Uuid>,
    /// How many events the app cannot show.
    pub unreadable: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Connect {
    pub account: Text,
    pub password: Text,
    /// The zone for events that name none.
    pub tz: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    /// Synchronise now, and try again what was refused.
    Sync,
    /// Take back the refused change of an event.
    Discard { event: Uuid },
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
    /// An account that is already connected keeps its calendars and gets the new credentials.
    fn connect(&self, access: Access, provider: &str, tz: &str, credential: &Credential) -> impl Future<Output = Result<Uuid, Error>> + Send;
    fn disconnect(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    /// Notes each access and what it is for.
    fn credential(&self, access: Access, connection: Uuid, purpose: &'static str) -> impl Future<Output = Result<Credential, Error>> + Send;
    /// Home and time zone.
    fn origin(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<(Option<String>, String), Error>> + Send;
    /// Makes the calendars here the ones that the account has. Also tells whether that changed something.
    fn link(&self, access: Access, connection: Uuid, found: &Found) -> impl Future<Output = Result<(Vec<Link>, bool), Error>> + Send;

    fn etags(&self, access: Access, calendar: Uuid) -> impl Future<Output = Result<HashMap<String, Option<String>>, Error>> + Send;
    fn known(&self, access: Access, calendar: Uuid, paths: &[String]) -> impl Future<Output = Result<Vec<Known>, Error>> + Send;
    /// Completely or not at all. Tells whether events changed.
    fn settle(&self, access: Access, calendar: Uuid, settled: Vec<Settled>) -> impl Future<Output = Result<bool, Error>> + Send;
    fn mark(&self, access: Access, calendar: Uuid, marker: Option<&str>) -> impl Future<Output = Result<(), Error>> + Send;

    /// New events first, then changed ones, then what has to go.
    fn outgoing(&self, access: Access, connection: Uuid) -> impl Future<Output = Result<Vec<Outgoing>, Error>> + Send;
    /// Notes where an event is about to be created.
    fn reserve(&self, access: Access, calendar: Uuid, event: Uuid, path: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// Does not send this version of the event again. `None` stands for its deletion.
    fn refuse(&self, access: Access, calendar: Uuid, path: &str, version: Option<i64>) -> impl Future<Output = Result<(), Error>> + Send;
    fn synced(&self, access: Access, calendar: Uuid, path: &str, version: i64) -> impl Future<Output = Result<(), Error>> + Send;
    /// The refused event with its calendar.
    fn refused(&self, access: Access, connection: Uuid, event: Uuid) -> impl Future<Output = Result<(Uuid, Known), Error>> + Send;

    fn due(&self) -> impl Future<Output = Result<Vec<Job>, Error>> + Send;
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
    tz: &'a str,
}

/// Every account that is being synchronised, so none is twice at a time.
type Running = Arc<Mutex<HashSet<Uuid>>>;
struct Turn(Running, Uuid);
impl Drop for Turn {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.1);
    }
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Checks the credentials at the provider before anything is saved. The events follow in the background.
    pub async fn connect(&self, token: &str, workspace_id: Uuid, request: Connect) -> Result<Uuid, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let trimmed = |text: &Text| Text::from(text.expose().trim());
        let credential = Credential { account: trimmed(&request.account), password: trimmed(&request.password) };
        let fits = |text: &Text, max| (1..=max).contains(&text.expose().len()) && !text.expose().chars().any(char::is_control);
        if !(fits(&credential.account, 254) && credential.account.expose().contains('@') && fits(&credential.password, 200) && domain::valid_zone(&request.tz)) {
            return Err(Error::Invalid);
        }
        let found = match timeout(CONNECTING, self.provider.find(&credential, None)).await {
            Ok(Ok(found)) => found,
            Ok(Err(Fault::SignIn)) => return Err(Error::Refused),
            _ => return Err(Error::Provider),
        };
        let id = self.store.connect(access, self.provider.name(), &request.tz, &credential).await?;
        self.store.link(access, id, &found).await?;
        self.tell(workspace_id);
        self.wake.notify_one();
        Ok(id)
    }

    /// Removes the credentials and everything that came from the account. Nothing changes at the provider.
    pub async fn disconnect(&self, token: &str, workspace_id: Uuid, connection: Uuid) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.store.disconnect(access, connection).await?;
        self.tell(workspace_id);
        Ok(())
    }

    pub async fn command(&self, token: &str, workspace_id: Uuid, connection: Uuid, command: Command) -> Result<(), Error> {
        let access = self.authorize(token, workspace_id).await?;
        match command {
            Command::Sync => self.store.retry(access, connection).await?,
            Command::Discard { event } => {
                let (_, tz) = self.store.origin(access, connection).await?;
                let (calendar, known) = self.store.refused(access, connection, event).await?;
                self.store.settle(access, calendar, vec![discard(known, calendar, &tz)]).await?;
            }
        }
        self.tell(workspace_id);
        self.wake.notify_one();
        Ok(())
    }

    /// Lets clients load the new state.
    fn tell(&self, workspace: Uuid) {
        // Fails only when nobody is watching.
        let _ = self.changes.send((workspace, Uuid::nil()));
    }

    /// Runs as long as the server does.
    pub async fn sync_forever(self: Arc<Self>) {
        let running = Running::default();
        loop {
            match self.store.due().await {
                Ok(jobs) => {
                    for job in jobs {
                        if !running.lock().unwrap_or_else(PoisonError::into_inner).insert(job.connection) {
                            continue;
                        }
                        let (service, turn) = (self.clone(), Turn(running.clone(), job.connection));
                        tokio::spawn(async move {
                            service.run(&job).await;
                            drop(turn);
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
        for job in self.store.due().await? {
            self.run(&job).await;
        }
        Ok(())
    }

    async fn run(&self, job: &Job) {
        if let Err(error) = self.try_run(job).await {
            tracing::warn!(%error, "the state of a sync could not be saved");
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
        }
        Ok(())
    }

    async fn sync(&self, access: Access, connection: Uuid, changed: &mut bool) -> Result<(), Problem> {
        let credential = self.store.credential(access, connection, "sync").await?;
        let (home, tz) = self.store.origin(access, connection).await?;
        let found = match self.provider.find(&credential, home.as_deref()).await {
            Err(Fault::Missing) if home.is_some() => self.provider.find(&credential, None).await?,
            found => found?,
        };
        let (links, linked) = self.store.link(access, connection, &found).await?;
        *changed |= linked;
        let place = Place { credential, home: found.home };
        let run = Run { access, place: &place, tz: &tz };
        for link in &links {
            let now = found.calendars.iter().find(|calendar| calendar.path == link.path).and_then(|calendar| calendar.marker.as_ref());
            if link.marker.is_none() || link.marker.as_ref() != now {
                self.pull(&run, link, changed).await?;
            }
        }
        // Sending can bring news that lead to something else to send.
        for _ in 0..3 {
            let outgoing = self.store.outgoing(access, connection).await?;
            if outgoing.is_empty() {
                break;
            }
            for item in outgoing {
                *changed |= self.push(&run, item).await?;
            }
        }
        Ok(())
    }

    async fn pull(&self, run: &Run<'_>, link: &Link, changed: &mut bool) -> Result<(), Problem> {
        let listing = match self.provider.list(run.place, &link.path, link.marker.as_deref()).await {
            Err(Fault::Marker) => self.provider.list(run.place, &link.path, None).await?,
            listing => listing?,
        };
        let etags = self.store.etags(run.access, link.calendar).await?;
        let mut gone = listing.gone;
        if listing.complete {
            let present: HashSet<&String> = listing.items.iter().map(|(path, _)| path).collect();
            gone.extend(etags.iter().filter(|(path, etag)| etag.is_some() && !present.contains(path)).map(|(path, _)| path.clone()));
        }
        let gone: Vec<_> = gone.into_iter().filter(|path| etags.contains_key(path)).map(News::Gone).collect();
        for chunk in gone.chunks(CHUNK) {
            *changed |= self.settle(run, link.calendar, chunk, None).await?;
        }
        let new: Vec<String> = listing.items.into_iter().filter(|(path, etag)| etags.get(path).and_then(Option::as_ref) != Some(etag)).map(|(path, _)| path).collect();
        for paths in new.chunks(CHUNK) {
            let news = self.look(run, &link.path, paths).await?;
            *changed |= self.settle(run, link.calendar, &news, None).await?;
        }
        self.store.mark(run.access, link.calendar, listing.marker.as_deref()).await?;
        Ok(())
    }

    async fn look(&self, run: &Run<'_>, calendar: &str, paths: &[String]) -> Result<Vec<News>, Problem> {
        let found = self.provider.fetch(run.place, calendar, paths).await?;
        Ok(found.into_iter().zip(paths).map(|(found, path)| found.map_or_else(|| News::Gone(path.clone()), News::Is)).collect())
    }

    /// `sent` is what the provider was just given.
    async fn settle(&self, run: &Run<'_>, calendar: Uuid, news: &[News], sent: Option<&Event>) -> Result<bool, Problem> {
        let paths: Vec<_> = news.iter().map(|news| news.path().clone()).collect();
        for _ in 0..5 {
            let mut known: HashMap<_, _> = self.store.known(run.access, calendar, &paths).await?.into_iter().map(|known| (known.remote.path.clone(), known)).collect();
            let settled = news.iter().filter_map(|news| decide(news, known.remove(news.path()), sent, calendar, run.tz)).collect();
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
            return self.push_deletion(run, calendar, &item.calendar_path, remote).await;
        };
        let (path, etag, raw) = match item.remote {
            Some(Remote { path, etag, raw, .. }) => (path, etag, raw),
            None => {
                let path = format!("{}{}.ics", item.calendar_path, Uuid::new_v4());
                self.store.reserve(access, calendar, event.id, &path).await?;
                (path, None, None)
            }
        };
        let new = etag.is_none();
        // The name in the text is the one of the file, so a second attempt gives it the same.
        let name = path.rsplit('/').next().and_then(|file| file.strip_suffix(".ics")).filter(|_| new);
        let source = if new { item.origin.as_ref() } else { raw.as_ref() };
        let Ok(text) = write(&event, source.map(Text::expose), name, run.tz, now()) else {
            self.store.refuse(access, calendar, &path, Some(event.version)).await?;
            return Ok(true);
        };
        if !new && raw.as_ref().map(Text::expose) == Some(&text) {
            self.store.synced(access, calendar, &path, event.version).await?;
            return Ok(false);
        }
        let paths = [path];
        match self.provider.put(run.place, &paths[0], &text, etag.as_deref()).await {
            Ok(()) => {
                let news = self.look(run, &item.calendar_path, &paths).await?;
                if matches!(news[..], [News::Gone(_)]) {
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

    async fn push_deletion(&self, run: &Run<'_>, calendar: Uuid, calendar_path: &str, remote: Remote) -> Result<bool, Problem> {
        let gone = |path: &str| Settled { path: path.to_owned(), write: Write::Nothing, remote: None, synced: None, unreadable: false };
        match self.provider.delete(run.place, &remote.path, remote.etag.as_deref()).await {
            Ok(()) | Err(Fault::Missing) => Ok(self.store.settle(run.access, calendar, vec![gone(&remote.path)]).await?),
            Err(Fault::Changed) => {
                let news = self.look(run, calendar_path, &[remote.path]).await?;
                self.settle(run, calendar, &news, None).await
            }
            Err(Fault::Refused) => {
                let known = self.store.known(run.access, calendar, std::slice::from_ref(&remote.path)).await?.into_iter().next();
                match known {
                    // It is still there, so it is shown again.
                    Some(known) if known.event.is_none() && known.remote.raw.is_some() => Ok(self.store.settle(run.access, calendar, vec![discard(known, calendar, run.tz)]).await?),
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

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

fn event_in(raw: &Text, id: Uuid, calendar: Uuid, tz: &str) -> Option<Event> {
    match read(raw.expose(), id, calendar, tz) {
        Reading::Event(event) => Some(*event),
        Reading::Nothing | Reading::Unreadable => None,
    }
}

/// Goes back to what the provider has.
fn discard(known: Known, calendar: Uuid, tz: &str) -> Settled {
    let Known { remote, event } = known;
    let path = remote.path.clone();
    let id = remote.event_id.unwrap_or_else(Uuid::new_v4);
    let theirs = remote.raw.as_ref().and_then(|raw| event_in(raw, id, calendar, tz));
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

/// Brings together what the provider has now and what the app has.
/// Where both changed the same, the app's side counts, and a change counts more than a deletion.
fn decide(news: &News, known: Option<Known>, sent: Option<&Event>, calendar: Uuid, tz: &str) -> Option<Settled> {
    let (remote, event) = known.map_or((None, None), |known| (Some(known.remote), known.event));
    let id = remote.as_ref().and_then(|remote| remote.event_id);
    let base = remote.as_ref().and_then(|remote| event_in(remote.raw.as_ref()?, id?, calendar, tz));
    // Moved to another calendar: here it counts as deleted.
    let (mine, moved) = match event {
        Some(event) if event.calendar_id != calendar => (None, true),
        event => (event, false),
    };
    let delete = |mine: Option<Event>| mine.map_or(Write::Nothing, |mine| Write::Delete { id: mine.id, version: mine.version });

    let resource = match news {
        News::Gone(path) => {
            remote?;
            // What was changed here stays, and is created anew.
            let unsent = mine.as_ref().is_some_and(|mine| base.as_ref().is_none_or(|base| !same_content(base, mine)));
            let write = if unsent { Write::Nothing } else { delete(mine) };
            return Some(Settled { path: path.clone(), write, remote: None, synced: None, unreadable: false });
        }
        News::Is(resource) => resource,
    };
    let path = resource.path.clone();
    let now = |event_id| Some(Remote { path: path.clone(), etag: Some(resource.etag.clone()), raw: Some(resource.raw.clone()), event_id });
    let settled = |write, event_id, synced| Settled { path: path.clone(), write, remote: now(event_id), synced, unreadable: false };

    let id = id.unwrap_or_else(Uuid::new_v4);
    let theirs = match read(resource.raw.expose(), id, calendar, tz) {
        Reading::Event(event) => *event,
        reading => return Some(Settled { unreadable: matches!(reading, Reading::Unreadable), ..settled(delete(mine), None, None) }),
    };
    let Some(mine) = mine else {
        // Deleted here, and nothing new there: it still has to go.
        if base.as_ref().is_some_and(|base| same_content(base, &theirs)) {
            return Some(settled(Write::Nothing, Some(id), None));
        }
        let id = if moved { Uuid::new_v4() } else { id };
        return Some(settled(Write::Save(Box::new(Event { id, ..theirs })), Some(id), Some(0)));
    };

    let theirs = Event { version: mine.version, ..with_local(theirs, &mine) };
    // An unfinished creation: what is there came from here.
    let base = with_local(sent.cloned().or(base).unwrap_or_else(|| theirs.clone()), &mine);
    let merged = merge(Some(&base), Some(&mine), Some(&theirs)).event.unwrap_or_else(|| theirs.clone());
    let merged = Event { locked: theirs.locked, version: mine.version, ..merged };
    let synced = same_content(&merged, &theirs).then_some(mine.version);
    let write = if merged == mine { Write::Nothing } else { Write::Save(Box::new(merged)) };
    Some(settled(write, Some(id), synced))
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
