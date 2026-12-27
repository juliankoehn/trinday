//! Use cases and the one permission check. Identity and storage are traits.

pub mod assistant;
mod attempts;
pub mod billing;
pub mod booking;
pub mod brand;
pub mod ending;
pub mod mirror;
#[cfg(test)]
mod mock;
pub mod plan;
pub mod post;
pub mod sync;
pub mod team;
mod together;
pub mod tools;
pub mod turns;
mod travel;
mod words;

pub use attempts::Attempts;

use std::fmt;
use std::future::Future;

use domain::{Event, Lang, Text};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, Notify};
use tokio::sync::broadcast::{self, error::RecvError};
use uuid::Uuid;

/// Never carries content or the text of a lower-level error, so it may be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unauthenticated,
    /// The account was deleted after this sign-in.
    Erased,
    /// Nobody can tell right now who asks.
    Identity,
    /// Also the answer for data of others, so nobody learns that it exists.
    NotFound,
    /// Someone else changed the same thing first.
    Stale,
    Invalid,
    /// The calendar provider does not accept the credentials.
    Refused,
    /// The calendar provider cannot be reached.
    Provider,
    /// Copies of events are still at the provider.
    Left,
    /// Too many attempts in a short time.
    TooMany,
    /// The plan of the user does not include it.
    Plan,
    Storage(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthenticated => f.write_str("not signed in"),
            Self::Erased => f.write_str("account deleted"),
            Self::Identity => f.write_str("the sign-in service could not be reached"),
            Self::NotFound => f.write_str("not found"),
            Self::Stale => f.write_str("changed by someone else"),
            Self::Invalid => f.write_str("invalid"),
            Self::Refused => f.write_str("credentials refused"),
            Self::Provider => f.write_str("the calendar provider could not be reached"),
            Self::Left => f.write_str("copies are still at the calendar provider"),
            Self::TooMany => f.write_str("too many attempts"),
            Self::Plan => f.write_str("not included in the plan"),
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

#[derive(Clone)]
pub struct Login {
    pub subject: Subject,
    /// When the provider issued the proof, in seconds since 1970.
    pub issued_at: i64,
}

/// What became of the sign-in at the provider when the account was deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignIn {
    Deleted,
    /// The provider could not be reached. The server tries again.
    Pending,
    /// This server may not delete it.
    Kept,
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
    /// The account it belongs to. This and the next two are set by the server only.
    #[serde(default)]
    pub connection: Option<Uuid>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub shared: bool,
    /// Whether its provider makes video calls in it. Set by the server only, too.
    #[serde(default = "yes")]
    pub calls: bool,
    #[serde(default)]
    pub version: i64,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
    /// Only when everything was asked for.
    pub connections: Vec<sync::Connection>,
    /// Only when everything was asked for.
    pub mirrors: Vec<mirror::Mirror>,
    /// Bookings that wait for the user. Only when everything was asked for.
    pub requests: i64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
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

/// What the sign-in service said about a user, for showing it to them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub name: Option<String>,
    pub email: Option<String>,
}

/// Marks a token as the key of a sign-in in a browser. Only the server puts it there, never a client.
pub const WEB: &str = "web:";

/// Whether a token claims to be one that only the server makes. No client may send such a one.
pub fn is_reserved(token: &str) -> bool {
    token.starts_with(WEB) || token.starts_with(assistant::AI)
}

/// Proof that a user may use a workspace. Only `Service::authorize` makes one for users; for people from outside
/// there is `booking::Visit`. The store asks for it, so no use case can skip the check.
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
    fn verify(&self, token: &str) -> impl Future<Output = Result<Login, Error>> + Send;
    /// Whether `delete` can work at all.
    fn deletes(&self) -> bool;
    /// Removes the sign-in at the provider. Someone already gone counts as removed.
    fn delete(&self, subject: &Subject) -> impl Future<Output = Result<(), Error>> + Send;
}

pub trait Store: sync::SyncStore + mirror::MirrorStore + booking::BookingStore + brand::BrandStore + post::PostStore + billing::BillingStore + team::TeamStore + assistant::AssistantStore + turns::TurnStore + plan::PlanStore + ending::EndingStore {
    /// Whether it answers right now.
    fn ready(&self) -> impl Future<Output = Result<(), Error>> + Send;
    /// Creates the user with a personal workspace and a first calendar when the subject is new.
    /// Fails with `Erased` for a login from before a deletion, and while the sign-in still has to go. Also when the
    /// client `known` a workspace of the deleted account: its login is renewed by itself and is no new sign-up.
    fn open_session(&self, login: &Login, known: Option<Uuid>) -> impl Future<Output = Result<Session, Error>> + Send;
    /// Remembers what the user reads the app in, if nothing is known yet or they have `chosen` it. Whether that is new.
    fn speak(&self, user_id: Uuid, lang: &Lang, chosen: bool) -> impl Future<Output = Result<bool, Error>> + Send;
    /// Only true for a workspace of their own, never for a team.
    fn is_member(&self, user_id: Uuid, workspace_id: Uuid) -> impl Future<Output = Result<bool, Error>> + Send;
    /// The best of their own and those of their teams.
    fn term(&self, access: Access) -> impl Future<Output = Result<ending::Term, Error>> + Send;
    fn snapshot(&self, access: Access) -> impl Future<Output = Result<Snapshot, Error>> + Send;
    fn apply(&self, access: Access, changes: ChangeSet) -> impl Future<Output = Result<Snapshot, Error>> + Send;
    /// Removes the user with everything they own and remembers when. `pending`: the sign-in still has to go.
    fn erase(&self, access: Access, subject: &Subject, pending: bool) -> impl Future<Output = Result<(), Error>> + Send;
    fn pending_erasures(&self) -> impl Future<Output = Result<Vec<Subject>, Error>> + Send;
    fn is_pending(&self, subject: &Subject) -> impl Future<Output = Result<bool, Error>> + Send;
    fn finish_erasure(&self, subject: &Subject) -> impl Future<Output = Result<(), Error>> + Send;
    /// Remembers a sign-in in a browser for 30 days. `key` is a secret, so only its hash may be stored.
    fn keep_sign_in(&self, key: &str, login: &Login, profile: &Profile) -> impl Future<Output = Result<(), Error>> + Send;
    /// Fails with `Erased` for a sign-in from before a deletion.
    fn kept_sign_in(&self, key: &str) -> impl Future<Output = Result<Option<(Login, Profile)>, Error>> + Send;
    fn end_sign_in(&self, key: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// Forgets expired sign-ins, and finished erasures once no backup can bring the data back.
    fn forget_erasures(&self) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Tells about changes in one workspace, as they are saved.
pub struct Watch {
    workspace_id: Uuid,
    changes: broadcast::Receiver<(Uuid, Uuid)>,
    _opened: sync::Opened,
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

pub struct Service<I, S, P> {
    identity: I,
    store: S,
    provider: P,
    open: sync::Open,
    attempts: attempts::Attempts<Uuid>,
    counter: booking::Counter,
    letters: post::Limits,
    inviting: team::Limits,
    /// Calls when someone may have to hear about a booking.
    posting: Notify,
    mails: bool,
    /// Where guests can read what happens to their data, by language.
    privacy: std::collections::BTreeMap<String, String>,
    /// The terms of what is sold, by language.
    terms: std::collections::BTreeMap<String, String>,
    /// Whether what people may use depends on their plan.
    plans: bool,
    teams: bool,
    /// Who takes the money. Nobody on most servers.
    till: Option<billing::Till>,
    paying: attempts::Attempts<Uuid>,
    /// What each program with an AI asks for.
    assisting: attempts::Attempts<Uuid>,
    /// Calls when something may have changed what someone pays for.
    settling: Notify,
    /// Held while the payment service is asked and the answer saved. Enough as long as one server does it.
    billing: Mutex<()>,
    /// Calls when an account may have become due.
    wake: Notify,
    /// Workspace and id of each saved change set. Enough as long as one server does all the writing.
    changes: broadcast::Sender<(Uuid, Uuid)>,
    /// Held while a sign-in is removed, so nobody removes the one of someone who signed up again meanwhile.
    finishing: Mutex<()>,
    /// Held while copies are compared. Enough as long as one server does all the writing.
    copying: Mutex<()>,
}

impl<I: Identity, S: Store, P: sync::Provider> Service<I, S, P> {
    pub fn new(identity: I, store: S, provider: P) -> Self {
        Self { identity, store, provider, open: sync::Open::default(), attempts: attempts::Attempts::new(10), counter: booking::Counter::default(), letters: post::Limits::default(), inviting: team::Limits::default(), posting: Notify::new(), mails: false, privacy: Default::default(), terms: Default::default(), plans: false, teams: false, till: None, paying: attempts::Attempts::new(40), assisting: attempts::Attempts::new(600), settling: Notify::new(), billing: Mutex::default(), wake: Notify::new(), changes: broadcast::Sender::new(256), finishing: Mutex::default(), copying: Mutex::default() }
    }

    /// Says to everyone that mail about bookings is sent.
    pub fn with_mail(self) -> Self {
        Self { mails: true, ..self }
    }

    /// Links to a privacy policy where guests book and where people connect a calendar, by language.
    pub fn with_privacy(self, privacy: std::collections::BTreeMap<String, String>) -> Self {
        Self { privacy, ..self }
    }

    /// Links to the terms people agree to when they buy a plan, by language.
    pub fn with_terms(self, terms: std::collections::BTreeMap<String, String>) -> Self {
        Self { terms, ..self }
    }

    pub fn privacy(&self) -> &std::collections::BTreeMap<String, String> {
        &self.privacy
    }

    /// Lets people found teams.
    pub fn with_teams(self) -> Self {
        Self { teams: true, ..self }
    }

    pub async fn ready(&self) -> Result<(), Error> {
        self.store.ready().await
    }

    /// `known` is the workspace the client already has something of. `lang` is what it shows its texts in, and `chosen`
    /// says that the user just picked it. Otherwise two devices in two languages would rename the copies in turns.
    pub async fn session(&self, token: &str, known: Option<Uuid>, lang: Option<&Lang>, chosen: bool) -> Result<Session, Error> {
        let login = self.login(token).await?;
        let session = self.store.open_session(&login, known).await?;
        if let Some(lang) = lang
            && self.store.speak(session.user_id, lang, chosen).await?
        {
            self.renew(Access { user_id: session.user_id, workspace_id: session.workspace_id }).await;
        }
        Ok(session)
    }

    async fn login(&self, token: &str) -> Result<Login, Error> {
        if let Some(key) = token.strip_prefix(assistant::AI) {
            return Ok(self.holder(key).await?.login);
        }
        match token.strip_prefix(WEB) {
            Some(key) => Ok(self.store.kept_sign_in(key).await?.ok_or(Error::Unauthenticated)?.0),
            None => self.identity.verify(token).await,
        }
    }

    /// Turns a token of the sign-in service into a sign-in that `key` opens. The token is not kept.
    pub async fn sign_in(&self, token: &str, key: &str, profile: &Profile) -> Result<(), Error> {
        let login = self.identity.verify(token).await?;
        self.store.keep_sign_in(key, &login, profile).await
    }

    pub async fn signed_in(&self, key: &str) -> Result<(Subject, Profile), Error> {
        let (login, profile) = self.store.kept_sign_in(key).await?.ok_or(Error::Unauthenticated)?;
        Ok((login.subject, profile))
    }

    pub async fn sign_out(&self, key: &str) -> Result<(), Error> {
        self.store.end_sign_in(key).await
    }

    /// Deletes the account of whoever asks. The data goes first and at once; the sign-in follows.
    /// The client names the workspace it shows, so an old window cannot delete a newer account.
    /// Fails with `Left` when copies are still at a calendar provider, unless `anyway`.
    pub async fn erase(&self, token: &str, workspace_id: Uuid, anyway: bool) -> Result<SignIn, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let subject = self.login(token).await?.subject;
        let connections = self.store.snapshot(access).await?.connections;
        // Nobody could remove the copies later.
        if !anyway {
            let gone = join_all(connections.iter().map(|connection| self.withdraw(access, connection.id, sync::CONNECTING))).await;
            if gone.into_iter().any(|gone| gone != Ok(true)) {
                return Err(Error::Left);
            }
        }
        let credentials = join_all(connections.iter().map(|connection| self.store.credential(access, connection.id, "disconnect"))).await;
        let deletes = self.identity.deletes();
        // Until the account is gone nobody books them any more.
        let (_, mut touched) = self.teams_left_behind(access).await?;
        let (teams, turns) = loop {
            let turns = self.counter.all_turns(touched.iter().copied()).await;
            let (teams, now) = self.teams_left_behind(access).await?;
            if now.is_subset(&touched) {
                break (teams, turns);
            }
            // Someone joined while we waited.
            touched = now;
        };
        let (mut given, followed) = self.leave_behind(access, &teams).await?;
        given.extend(self.let_go(booking::Visit::to(access.user_id(), access.workspace_id())).await?);
        let mut done = self.store.erase(access, &subject, deletes).await;
        for turn in 1..10 {
            // A change was saved at the same moment, here or in one of their teams.
            if done != Err(Error::Stale) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20 * turn)).await;
            done = self.store.erase(access, &subject, deletes).await;
        }
        drop(turns);
        for visit in given {
            self.spread(visit).await;
        }
        done?;
        for (visit, lead) in followed {
            if let Err(error) = self.store.remind(visit, lead).await {
                tracing::warn!(%error, "someone will not hear who is no longer there");
            }
        }
        self.settling.notify_one();
        // Other windows ask again and learn that the account is gone.
        let _ = self.changes.send((workspace_id, Uuid::nil()));
        join_all(credentials.into_iter().map(|credential| self.leave(credential.ok()))).await;
        if !deletes {
            return Ok(SignIn::Kept);
        }
        // From here on the account is gone, whatever else fails.
        Ok(if self.finish(&subject).await.is_ok() { SignIn::Deleted } else { SignIn::Pending })
    }

    async fn finish(&self, subject: &Subject) -> Result<(), Error> {
        let _turn = self.finishing.lock().await;
        if !self.store.is_pending(subject).await? {
            return Ok(());
        }
        self.identity.delete(subject).await?;
        self.store.finish_erasure(subject).await
    }

    /// To be called now and then. Returns how many sign-ins still have to go.
    pub async fn tidy(&self) -> Result<usize, Error> {
        let mut left = 0;
        for subject in self.store.pending_erasures().await? {
            left += usize::from(!self.identity.deletes() || self.finish(&subject).await.is_err());
        }
        self.store.forget_erasures().await?;
        self.store.forget_assistants().await?;
        Ok(left)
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
        self.renew(access).await;
        self.wake.notify_one();
        Ok(saved)
    }

    /// Checked once, so the caller has to end it after a while and let the user ask again.
    pub async fn watch(&self, token: &str, workspace_id: Uuid) -> Result<Watch, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let watch = Watch { workspace_id: access.workspace_id, changes: self.changes.subscribe(), _opened: self.open.add(workspace_id) };
        // Nobody was looking, so the last sync can be a while ago.
        self.store.hurry(access, std::time::Duration::from_secs(120)).await?;
        self.wake.notify_one();
        Ok(watch)
    }

    async fn authorize(&self, token: &str, workspace_id: Uuid) -> Result<Access, Error> {
        let user_id = self.session(token, Some(workspace_id), None, false).await?.user_id;
        if self.store.is_member(user_id, workspace_id).await? { Ok(Access { user_id, workspace_id }) } else { Err(Error::NotFound) }
    }
}
