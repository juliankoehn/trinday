//! Mail about bookings. Nothing is queued: next to each booking stands what the visitor and the user last heard,
//! and when that is no longer true they get a mail. So it does not matter who changed it where.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Answer, Companion, Invitation, Lang, Reply, Text, read_reply};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use uuid::Uuid;

use crate::attempts::Attempts;
use crate::booking::{Booking, By, Status, Visit};
use crate::words::{Pair, fill, words};
use crate::{Error, Identity, Service, Store, sync::Provider};

pub(crate) const LEASE: Duration = Duration::from_secs(300);
/// About a day with growing pauses.
pub(crate) const MOST_FAILURES: i32 = 12;
const DAY: Duration = Duration::from_secs(24 * 3600);
const LONGEST_WORDS: usize = 4000;

/// One mail, ready to go.
pub struct Letter {
    pub to: String,
    /// The name next to our address.
    pub from: String,
    pub reply_to: Option<String>,
    /// Comes back in answers. Without the part after the `@`.
    pub id: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    /// Method and iCalendar text.
    pub invite: Option<(&'static str, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsent {
    /// Will never arrive.
    Refused,
    Later,
}

pub trait Post: Send + Sync + 'static {
    /// Where answers arrive.
    fn address(&self) -> &str;
    fn send(&self, letter: Letter) -> impl Future<Output = Result<(), Unsent>> + Send;
}

/// A mail that came in.
pub struct Incoming {
    pub id: Option<String>,
    /// In lower case.
    pub from: String,
    /// The bookings that the mails it answers were about.
    pub about: Vec<Uuid>,
    /// Which of those the guest brings that mail went to, if any.
    pub companion: Option<u64>,
    /// Written by a program, such as a note of absence.
    pub automatic: bool,
    /// Says that a mail of ours did not arrive.
    pub bounce: bool,
    pub calendar: Option<String>,
    pub text: String,
}

/// What someone was told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub status: Status,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    #[serde(default)]
    pub location: Text,
    /// Who of a team has it.
    #[serde(default)]
    pub host: Option<Uuid>,
    /// Who else of the team is there, with their names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub beside: BTreeMap<Uuid, Text>,
    /// Whom the guest brings. Only noted for the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<Text>,
    /// When that was. Older versions did not note it.
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
}
impl Told {
    fn is_handed(&self, now: &Self) -> bool {
        // Without a team nobody else can have it.
        self.host.zip(now.host).is_some_and(|(before, now)| before != now)
    }
    fn holds(&self, now: &Self) -> bool {
        (self.status, self.start, self.end, &self.location) == (now.status, now.start, now.end, &now.location) && !self.is_handed(now) && self.missing_in(now).is_empty()
    }
    /// Who `now` has beside whoever leads and this one has not. Whoever took the lead is no news.
    fn missing_in<'a>(&self, now: &'a Self) -> Vec<&'a str> {
        now.beside.iter().filter(|(id, _)| Some(**id) != self.host && !self.beside.contains_key(id)).map(|(_, name)| name.expose()).collect()
    }
}

/// What someone the guest brings was last told.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heard {
    pub email: Text,
    pub told: Told,
    pub sequence: i32,
    pub undelivered: bool,
    /// From their calendar.
    pub answer: Option<Answer>,
    /// The time of the last reminder.
    #[serde(default)]
    pub reminded: Option<DateTime<Utc>>,
    /// The time of one that still has to get out.
    #[serde(default)]
    pub missed: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy)]
pub struct Job {
    pub visit: Visit,
    pub booking: Uuid,
    /// Until when nobody else takes it.
    pub until: DateTime<Utc>,
    pub failures: i32,
    /// When the guest is to be reminded, as planned the last time.
    pub remind_at: Option<DateTime<Utc>>,
}

/// Everything a mail about a booking can say.
pub struct Draft {
    pub booking: Booking,
    pub location: Text,
    /// The place in the calendar, whoever wrote it.
    pub held_place: Text,
    /// The secret of the visitor.
    pub key: Option<String>,
    pub told: Option<Told>,
    pub host_told: Option<Told>,
    pub sequence: i32,
    /// What they wrote and the user was not mailed yet.
    pub unsaid: Text,
    /// Of those the guest brings, whoever was told something.
    pub companions: Vec<Heard>,
    pub by: By,
    /// The user, or the team.
    pub host: Text,
    /// Who of the team it is with.
    pub with: Option<Text>,
    /// The others who are there. Whoever sends it fills that in.
    pub beside: Vec<Text>,
    /// The event is there, at the time of the booking.
    pub in_calendar: bool,
    /// Only follows the booking of someone else, and that one goes on.
    pub goes_on: bool,
    pub host_tz: String,
    pub host_lang: Lang,
    /// Minutes before the start, and what to say then. Nothing when the offer is gone.
    pub reminders: Option<(Vec<u32>, Text)>,
    /// Empty when the user wants no mail or no address is known.
    pub host_email: Option<Text>,
}

pub trait PostStore: Send + Sync + 'static {
    /// Takes some that are due, so nobody else does for a while.
    fn letters_due(&self, lease: Duration, most: i64) -> impl Future<Output = Result<Vec<Job>, Error>> + Send;
    /// Those due that `aligned` was not said of yet, without taking them from whoever sends mail one day.
    fn unaligned(&self, most: i64) -> impl Future<Output = Result<Vec<Job>, Error>> + Send;
    fn aligned(&self, job: &Job) -> impl Future<Output = Result<(), Error>> + Send;
    fn draft(&self, visit: Visit, booking: Uuid) -> impl Future<Output = Result<Option<Draft>, Error>> + Send;
    fn told_guest(&self, visit: Visit, booking: Uuid, told: &Told, sequence: i32, arrived: bool) -> impl Future<Output = Result<(), Error>> + Send;
    /// Replaces what they were told before.
    fn told_companion(&self, visit: Visit, booking: Uuid, heard: &Heard) -> impl Future<Output = Result<(), Error>> + Send;
    /// Without an answer our mail did not reach them.
    fn companion_answered(&self, visit: Visit, booking: Uuid, email: &Text, answer: Option<Answer>) -> impl Future<Output = Result<(), Error>> + Send;
    /// The reminder planned for `at` is `done`, or has to be tried again.
    fn companion_reminded(&self, visit: Visit, booking: Uuid, email: &Text, at: DateTime<Utc>, done: bool) -> impl Future<Output = Result<(), Error>> + Send;
    fn told_host(&self, visit: Visit, booking: Uuid, told: &Told) -> impl Future<Output = Result<(), Error>> + Send;
    /// Counts from now on, whatever happens to the rest of the job.
    fn remind_guest_at(&self, job: &Job, at: Option<DateTime<Utc>>) -> impl Future<Output = Result<(), Error>> + Send;
    /// Unless it became due again meanwhile. It comes back when the guest is to be reminded.
    fn letter_done(&self, job: &Job) -> impl Future<Output = Result<(), Error>> + Send;
    fn letter_later(&self, job: &Job, pause: Duration) -> impl Future<Output = Result<(), Error>> + Send;
    /// Whose booking an answer names.
    fn visit_about(&self, booking: Uuid) -> impl Future<Output = Result<Option<Visit>, Error>> + Send;
    fn undelivered(&self, visit: Visit, booking: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    fn answered(&self, visit: Visit, booking: Uuid, answer: Answer) -> impl Future<Output = Result<(), Error>> + Send;
    /// Keeps what they wrote and plans the mail about it, unless `mail` was the last one that did so.
    fn said(&self, visit: Visit, booking: Uuid, mail: Option<&str>, words: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// Looks at this booking soon, whether there is something to say about it.
    fn remind(&self, visit: Visit, booking: Uuid) -> impl Future<Output = Result<(), Error>> + Send;
    /// Unless they wrote more meanwhile.
    fn passed_on(&self, visit: Visit, booking: Uuid, words: &str) -> impl Future<Output = Result<(), Error>> + Send;
}

#[derive(PartialEq, Eq)]
enum Waiting {
    Guest,
    Host,
}

/// Per day. Strangers can enter any address, and a mailbox that sends too much gets closed.
pub(crate) struct Limits {
    guests: Attempts<String>,
    hosts: Attempts<String>,
    pages: Attempts<Uuid>,
    pub(crate) all: Attempts<()>,
    /// One booking can name several of them, so they get less and never use up what the guests need.
    companions: Attempts<String>,
    crowds: Attempts<Uuid>,
    crowd: Attempts<()>,
}
impl Default for Limits {
    fn default() -> Self {
        Self { guests: Attempts::within(DAY, 30), hosts: Attempts::within(DAY, 200), pages: Attempts::within(DAY, 300), all: Attempts::within(DAY, 2000), companions: Attempts::within(DAY, 10), crowds: Attempts::within(DAY, 150), crowd: Attempts::within(DAY, 800) }
    }
}

pub fn uid(booking: Uuid) -> String {
    format!("{booking}@trinday")
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Runs as long as the server does. `site` is where the public pages are.
    pub async fn post_forever(self: Arc<Self>, post: Arc<impl Post>, site: String) {
        loop {
            if let Err(error) = self.post_due(&*post, &site).await {
                tracing::warn!(%error, "mail about bookings could not be sent");
            }
            if let Err(error) = self.invite_due(&*post, &site).await {
                tracing::warn!(%error, "invitations could not be sent");
            }
            if let Err(error) = self.note_due(&*post, &site).await {
                tracing::warn!(%error, "mail about the end of plans could not be sent");
            }
            let _ = timeout(Duration::from_secs(15), self.posting.notified()).await;
        }
    }

    /// For a server without a mailbox. The others at an appointment follow whoever leads there too, and the mail waits.
    pub async fn align_forever(self: Arc<Self>) {
        loop {
            if let Err(error) = self.align_due().await {
                tracing::warn!(%error, "appointments of several people could not be kept the same");
            }
            let _ = timeout(Duration::from_secs(15), self.posting.notified()).await;
        }
    }
    pub async fn align_due(&self) -> Result<(), Error> {
        loop {
            let jobs = self.store.unaligned(100).await?;
            if jobs.is_empty() {
                return Ok(());
            }
            for job in jobs {
                match self.align(job.visit, job.booking).await {
                    Ok(()) => self.store.aligned(&job).await?,
                    Err(error) => {
                        tracing::warn!(%error, "an appointment of several people could not be kept the same");
                        self.store.letter_later(&job, Duration::from_secs(60)).await?;
                    }
                }
            }
        }
    }

    pub async fn post_due(&self, post: &impl Post, site: &str) -> Result<(), Error> {
        loop {
            let jobs = self.store.letters_due(LEASE, 10).await?;
            if jobs.is_empty() {
                return Ok(());
            }
            for job in jobs {
                match self.deliver(post, site, &job).await {
                    Ok(None) => self.store.letter_done(&job).await?,
                    Ok(Some(waiting)) if job.failures >= MOST_FAILURES => {
                        tracing::warn!("a mail about a booking was given up");
                        if waiting == Waiting::Guest {
                            self.store.undelivered(job.visit, job.booking).await?;
                            self.tell(job.visit.workspace_id());
                        }
                        self.store.letter_done(&job).await?;
                    }
                    other => {
                        if let Err(error) = other {
                            tracing::warn!(%error, "a mail about a booking could not be written");
                        }
                        self.store.letter_later(&job, Duration::from_secs(60 << job.failures.clamp(0, 8))).await?;
                    }
                }
            }
        }
    }

    /// Only what reached the mail service counts, and what is too much for today waits.
    async fn hand_over(&self, post: &impl Post, visit: Visit, letter: Letter, most: &Attempts<String>) -> Result<(), Unsent> {
        let (Limits { pages, all, .. }, page, to) = (&self.letters, visit.workspace_id(), letter.to.clone());
        if !(most.has_room(&to) && pages.has_room(&page) && all.has_room(&())) {
            tracing::warn!("too many mails for one day");
            return Err(Unsent::Later);
        }
        let sent = post.send(letter).await;
        if sent != Err(Unsent::Later) {
            let _ = (most.take(to), pages.take(page), all.take(()));
        }
        sent
    }

    /// Whose mail still has to go out, if any.
    async fn deliver(&self, post: &impl Post, site: &str, job: &Job) -> Result<Option<Waiting>, Error> {
        self.align(job.visit, job.booking).await?;
        let _letter = self.counter.letter(job.booking).lock().await;
        let Some(mut draft) = self.store.draft(job.visit, job.booking).await? else { return Ok(None) };
        if let Some(lead) = draft.booking.lead_id {
            return self.deliver_beside(post, site, job, draft, lead).await;
        }
        // Also when the team is gone. Those of a single person have no name of a host.
        let beside = if draft.booking.host_name.expose().is_empty() { BTreeMap::new() } else { self.beside(job.booking).await? };
        draft.beside = beside.values().cloned().collect();
        let booking = &draft.booking;
        let mut heard = draft.told.as_ref().and_then(|told| told.at);
        let (mut later, mut unreminded) = (None, false);
        if booking.end >= Utc::now() {
            let location = if booking.status == Status::Accepted { draft.location.clone() } else { Text::default() };
            let mut companions: Vec<Text> = booking.visitor.companions.iter().map(|one| one.email.clone()).collect();
            companions.sort_by(|a, b| a.expose().cmp(b.expose()));
            let now = Told { status: booking.status, start: booking.start, end: booking.end, location, host: booking.team_id.map(|_| job.visit.user_id()), beside, companions, at: Some(Utc::now()) };
            if !draft.told.as_ref().is_some_and(|told| told.holds(&now)) {
                heard = now.at;
                let mut sequence = draft.sequence + 1;
                let mut arrived = !booking.undelivered;
                if let Some(letter) = to_guest(&draft, &now, sequence, post.address(), site) {
                    arrived = match self.hand_over(post, job.visit, letter, &self.letters.guests).await {
                        Ok(()) => true,
                        Err(Unsent::Refused) => false,
                        Err(Unsent::Later) => return Ok(Some(Waiting::Guest)),
                    };
                } else {
                    sequence = draft.sequence;
                }
                self.store.told_guest(job.visit, booking.id, &now, sequence, arrived).await?;
                if !arrived {
                    self.tell(job.visit.workspace_id());
                }
            }
            if job.remind_at.is_some_and(|at| at <= Utc::now()) && moments(&draft, job.remind_at).contains(&job.remind_at.unwrap_or_default()) && !booking.undelivered {
                if let Some(letter) = reminder(&draft, &now, post.address(), site) {
                    match self.hand_over(post, job.visit, letter, &self.letters.guests).await {
                        Ok(()) => {}
                        Err(Unsent::Refused) => {
                            self.store.undelivered(job.visit, booking.id).await?;
                            self.tell(job.visit.workspace_id());
                        }
                        // Given up without a word: they know of the appointment, and their address is fine.
                        Err(Unsent::Later) if job.failures < MOST_FAILURES => (later, unreminded) = (Some(Waiting::Host), true),
                        Err(Unsent::Later) => tracing::warn!("a reminder was given up"),
                    }
                }
            }
            // Both, whatever becomes of the first.
            let (told, reminded) = (self.tell_companions(post, job, &draft, &now).await?, self.remind_companions(post, job, &draft, &now).await?);
            if !(told && reminded) {
                later = later.or(Some(Waiting::Host));
            }
            let next = next_reminder(&draft, job.remind_at, heard, Utc::now());
            // One that did not get out keeps its time and is tried again, without holding up the user's own mail.
            if !unreminded && next != job.remind_at {
                self.store.remind_guest_at(job, next).await?;
            }
            let same = draft.host_told.as_ref().is_some_and(|told| (told.status, told.start) == (now.status, now.start) && told.beside.keys().eq(now.beside.keys()) && told.companions == now.companions);
            if !same {
                if let Some(letter) = to_host(&draft, &now, site) {
                    if self.hand_over(post, job.visit, letter, &self.letters.hosts).await == Err(Unsent::Later) {
                        return Ok(Some(Waiting::Host));
                    }
                }
                self.store.told_host(job.visit, booking.id, &now).await?;
            }
        }
        let words = draft.unsaid.expose();
        if !words.is_empty() {
            if let Some(letter) = said_to_host(&draft, words) {
                if self.hand_over(post, job.visit, letter, &self.letters.hosts).await == Err(Unsent::Later) {
                    return Ok(Some(Waiting::Host));
                }
            }
            self.store.passed_on(job.visit, booking.id, words).await?;
        }
        Ok(later)
    }

    /// Whether all of them know. Each is noted alone, so nobody hears anything twice because of someone else.
    async fn tell_companions(&self, post: &impl Post, job: &Job, draft: &Draft, now: &Told) -> Result<bool, Error> {
        let (page, mut done) = (job.visit.workspace_id(), true);
        let now = Told { companions: vec![], ..for_companions(draft, now) };
        let gone = Told { status: Status::Cancelled, ..now.clone() };
        let stay = draft.booking.visitor.companions.iter().map(|one| (&one.email, draft.companions.iter().find(|heard| heard.email == one.email), &now));
        let leave = draft.companions.iter().filter(|heard| !heard.undelivered && heard.told.status.counts() && !is_brought(draft, &heard.email)).map(|heard| (&heard.email, Some(heard), &gone));
        for (email, before, now) in stay.chain(leave) {
            // That it is off comes once and must not get lost, however full the day is.
            let off = matches!(now.status, Status::Declined | Status::Cancelled);
            if before.is_some_and(|heard| heard.told.holds(now)) {
                continue;
            }
            let sequence = before.map_or(0, |heard| heard.sequence) + 1;
            let Some(letter) = to_companion(draft, email, before.map(|heard| &heard.told), now, sequence, post.address()) else { continue };
            let Limits { companions, crowds, crowd, .. } = &self.letters;
            let to = letter.to.clone();
            let room = off || companions.has_room(&to) && crowds.has_room(&page) && crowd.has_room(&());
            let sent = if room { post.send(letter).await } else { Err(Unsent::Later) };
            if sent == Err(Unsent::Later) && job.failures < MOST_FAILURES {
                done = false;
                continue;
            }
            if sent != Err(Unsent::Later) {
                let _ = (companions.take(to), crowds.take(page), crowd.take(()));
            }
            // While a new time is open, the old one is what they know.
            let told = match before.filter(|_| now.status == Status::Pending) {
                Some(heard) => Told { start: heard.told.start, end: heard.told.end, ..now.clone() },
                None => now.clone(),
            };
            // With the same time, their answer to it and what is planned for it stay.
            let same = before.filter(|heard| (heard.told.status, heard.told.start, heard.told.end) == (told.status, told.start, told.end));
            let told = Told { at: same.map_or(told.at, |heard| heard.told.at), ..told };
            let heard = Heard { email: email.clone(), told, sequence, undelivered: sent.is_err(), answer: same.and_then(|heard| heard.answer), reminded: before.and_then(|heard| heard.reminded), missed: same.and_then(|heard| heard.missed) };
            self.store.told_companion(job.visit, draft.booking.id, &heard).await?;
            self.tell(page);
        }
        Ok(done)
    }

    /// Apart from the guest, so that trouble with one of them never reminds another one twice.
    async fn remind_companions(&self, post: &impl Post, job: &Job, draft: &Draft, now: &Told) -> Result<bool, Error> {
        let (page, clock, mut done) = (job.visit.workspace_id(), Utc::now(), true);
        if now.status != Status::Accepted || now.start <= clock {
            return Ok(true);
        }
        let planned = job.remind_at.filter(|at| *at <= clock && moments(draft, job.remind_at).contains(at));
        let now = for_companions(draft, now);
        for heard in draft.companions.iter().filter(|heard| !heard.undelivered && heard.answer != Some(Answer::Declined) && is_brought(draft, &heard.email)) {
            let Some(due) = planned.max(heard.missed) else { continue };
            let knows = heard.told.status == Status::Accepted && heard.told.start == now.start && heard.told.at.is_some_and(|at| at + TimeDelta::hours(1) < due);
            if !knows || heard.reminded.is_some_and(|at| at >= due) {
                continue;
            }
            let Limits { companions, crowds, crowd, .. } = &self.letters;
            let to = heard.email.expose().to_owned();
            let room = companions.has_room(&to) && crowds.has_room(&page) && crowd.has_room(&());
            let sent = if room { post.send(remind_companion(draft, &heard.email, &now, post.address())).await } else { Err(Unsent::Later) };
            let again = sent == Err(Unsent::Later) && job.failures < MOST_FAILURES;
            self.store.companion_reminded(job.visit, draft.booking.id, &heard.email, due, !again).await?;
            if again {
                done = false;
                continue;
            }
            if sent != Err(Unsent::Later) {
                let _ = (companions.take(to), crowds.take(page), crowd.take(()));
            }
            if sent == Err(Unsent::Refused) {
                self.store.companion_answered(job.visit, draft.booking.id, &heard.email, None).await?;
                self.tell(page);
            }
        }
        Ok(done)
    }

    async fn beside(&self, lead: Uuid) -> Result<BTreeMap<Uuid, Text>, Error> {
        Ok(self.store.party(lead).await?.into_iter().map(|fellow| (fellow.visit.user_id(), fellow.name)).collect())
    }

    /// Whoever leads and changed themselves who else is there needs no mail about it.
    pub(crate) async fn knows_beside(&self, lead: Uuid, actor: Uuid) -> Result<(), Error> {
        let Some(visit) = self.store.visit_about(lead).await?.filter(|visit| visit.user_id() == actor) else { return Ok(()) };
        let _letter = self.counter.letter(lead).lock().await;
        let Some(told) = self.store.draft(visit, lead).await?.and_then(|draft| draft.host_told) else { return Ok(()) };
        self.store.told_host(visit, lead, &Told { beside: self.beside(lead).await?, ..told }).await
    }

    /// To someone who is there next to whoever leads. The guest hears everything from the latter.
    async fn deliver_beside(&self, post: &impl Post, site: &str, job: &Job, mut draft: Draft, lead: Uuid) -> Result<Option<Waiting>, Error> {
        let leads = self.store.visit_about(lead).await?;
        let first = match leads {
            Some(leads) => self.store.booking(leads, lead).await?.filter(Booking::counts),
            None => None,
        };
        draft.goes_on = first.is_some();
        if let Some(first) = &first {
            let others = self.store.party(lead).await?.into_iter().filter(|fellow| fellow.id != job.booking).map(|fellow| fellow.name);
            draft.beside = [first.host_name.clone()].into_iter().chain(others).collect();
        }
        let booking = &draft.booking;
        // Only what is settled. Whoever leads answers requests.
        if booking.end >= Utc::now() && booking.status != Status::Pending {
            let now = Told { status: booking.status, start: booking.start, end: booking.end, location: draft.location.clone(), host: Some(job.visit.user_id()), beside: BTreeMap::new(), companions: vec![], at: Some(Utc::now()) };
            if !draft.host_told.as_ref().is_some_and(|told| (told.status, told.start) == (now.status, now.start)) {
                if let Some(letter) = to_host(&draft, &now, site) {
                    if self.hand_over(post, job.visit, letter, &self.letters.hosts).await == Err(Unsent::Later) {
                        return Ok(Some(Waiting::Host));
                    }
                }
                self.store.told_host(job.visit, booking.id, &now).await?;
            }
        }
        // Whoever leads hears that someone is no longer there.
        if let (Some(leads), true, false) = (leads, draft.goes_on, booking.counts()) {
            self.store.remind(leads, lead).await?;
        }
        Ok(None)
    }

    /// Whether the mail was about a booking, so nobody has to look at it.
    pub async fn receive(&self, mail: Incoming) -> Result<bool, Error> {
        let reply = mail.calendar.as_deref().and_then(read_reply);
        let named = reply.as_ref().and_then(|reply| reply.uid.get(..36)?.parse().ok());
        let mut found = None;
        for id in named.into_iter().chain(mail.about.iter().copied()).take(5) {
            if let Some(visit) = self.store.visit_about(id).await? {
                found = Some((visit, id));
                break;
            }
        }
        let Some((visit, id)) = found else {
            for id in mail.about.iter().filter(|_| mail.bounce).take(5) {
                if self.store.invitation_returned(*id).await? {
                    return Ok(true);
                }
            }
            return Ok(false);
        };
        let Some(draft) = self.store.draft(visit, id).await? else { return Ok(false) };
        let companions = &draft.booking.visitor.companions;
        if mail.bounce {
            match mail.companion {
                Some(seat) => {
                    if let Some(heard) = draft.companions.iter().find(|heard| seat_of(id, &heard.email) == seat) {
                        self.store.companion_answered(visit, id, &heard.email, None).await?;
                    }
                }
                None => self.store.undelivered(visit, id).await?,
            }
            self.tell(visit.workspace_id());
            return Ok(true);
        }
        // Some answer from another address than the one they are invited with.
        let guest = draft.booking.visitor.email.expose();
        // Whom the answer is for counts more than whose mailbox it came from.
        let of = |email: &str| companions.iter().find(|companion| companion.email.expose() == email);
        // They know which booking it is, but may not answer in the name of the guest.
        let companion = reply.as_ref().and_then(|reply| of(reply.email.expose())).or_else(|| of(&mail.from));
        if let Some(companion) = companion {
            return self.companion_wrote(visit, id, &draft, companion, reply.filter(|reply| named == Some(id) && reply.email == companion.email), &mail).await;
        }
        // Someone who does not come along any more. Nor may they answer for the guest.
        if draft.companions.iter().any(|heard| heard.email.expose() == mail.from || reply.as_ref().is_some_and(|reply| reply.email == heard.email)) {
            return Ok(reply.is_some());
        }
        if mail.from != guest && reply.as_ref().is_none_or(|reply| reply.email.expose() != guest) {
            return Ok(false);
        }
        if let Some(reply) = reply.filter(|_| named == Some(id)) {
            // About a time that no longer holds. The newer invitation asks them again.
            if reply.sequence.is_some_and(|sequence| sequence < draft.sequence) {
                return Ok(true);
            }
            if reply.answer != Answer::Declined {
                self.store.answered(visit, id, reply.answer).await?;
                self.tell(visit.workspace_id());
                return Ok(true);
            }
            return match self.cancel_for_guest(visit, id, reply.comment.clone()).await {
                // Already off or over.
                Ok(()) | Err(Error::Stale) => Ok(true),
                // Only the user can take that event apart.
                Err(Error::Refused) => {
                    let kept = [words(&draft.host_lang).declined_but_kept.as_str(), reply.comment.expose()].join("\n");
                    self.pass_on(visit, id, mail.id.as_deref(), kept.trim()).await.map(|()| true)
                }
                Err(error) => Err(error),
            };
        }
        if !mail.automatic {
            let words = own_words(&mail.text);
            if !words.is_empty() {
                self.pass_on(visit, id, mail.id.as_deref(), &words).await?;
            }
        }
        Ok(true)
    }

    /// A no only counts for themselves.
    async fn companion_wrote(&self, visit: Visit, id: Uuid, draft: &Draft, companion: &Companion, reply: Option<Reply>, mail: &Incoming) -> Result<bool, Error> {
        let words = match reply {
            Some(reply) => {
                let heard = draft.companions.iter().find(|heard| heard.email == companion.email);
                if heard.is_none_or(|heard| reply.sequence.is_some_and(|sequence| sequence < heard.sequence)) {
                    return Ok(true);
                }
                self.store.companion_answered(visit, id, &companion.email, Some(reply.answer)).await?;
                self.tell(visit.workspace_id());
                own_words(reply.comment.expose())
            }
            None if mail.automatic => String::new(),
            None => own_words(&mail.text),
        };
        if !words.is_empty() {
            let named = format!("{}{words}", signed(companion));
            self.pass_on(visit, id, mail.id.as_deref(), &named).await?;
        }
        Ok(true)
    }

    /// The words go out with the other mail, so nothing is lost or said twice when that fails.
    async fn pass_on(&self, visit: Visit, booking: Uuid, mail: Option<&str>, words: &str) -> Result<(), Error> {
        self.store.said(visit, booking, mail, words).await?;
        self.tell(visit.workspace_id());
        self.posting.notify_one();
        Ok(())
    }
}

/// Before what someone the guest brings wrote.
fn signed(companion: &Companion) -> String {
    format!("{} ({}):\n", companion.name.expose(), companion.email.expose())
}

/// Without what they quote.
fn own_words(text: &str) -> String {
    let mut lines: Vec<&str> = vec![];
    for line in text.lines().map(str::trim_end) {
        let below = line.starts_with("-----") || line.starts_with("_____");
        if line.starts_with('>') || below {
            // "On Monday someone wrote:" can take two lines.
            let intro = lines.iter().rposition(|line| !line.is_empty()).filter(|at| !below && lines[*at].ends_with(':'));
            if let Some(at) = intro {
                let start = if at > 0 && !lines[at - 1].is_empty() && !lines[at].starts_with("Am ") && !lines[at].starts_with("On ") { at - 1 } else { at };
                lines.truncate(start);
            }
            break;
        }
        lines.push(line);
    }
    lines.join("\n").replace('\0', "").trim().chars().take(LONGEST_WORDS).collect()
}

/// Never holds anything the visitor wrote: strangers can enter any address.
fn to_guest(draft: &Draft, now: &Told, sequence: i32, address: &str, site: &str) -> Option<Letter> {
    let (booking, before) = (&draft.booking, draft.told.as_ref());
    let (w, key) = (words(&booking.visitor.lang), draft.key.as_ref()?);
    let (title, host) = (booking.title.expose(), draft.host.expose());
    let was = before.map(|told| told.status);
    let moved = before.is_some_and(|told| told.start != now.start || told.end != now.end);
    let handed = before.is_some_and(|told| told.is_handed(now));
    let joined = before.is_some_and(|told| !told.missing_in(now).is_empty());
    let link = format!("{site}/b#{key}");
    let [subject, lead] = match (now.status, was) {
        (Status::Accepted, Some(Status::Accepted)) if moved => &w.moved,
        (Status::Accepted, Some(Status::Accepted)) if handed => &w.handed,
        (Status::Accepted, Some(Status::Accepted)) if joined => &w.joined,
        (Status::Accepted, Some(Status::Accepted)) => &w.place,
        (Status::Accepted, _) => &w.confirmed,
        (Status::Pending, _) => &w.requested,
        (Status::Declined, _) => &w.declined,
        (Status::Cancelled, Some(Status::Accepted | Status::Pending)) => &w.cancelled,
        (Status::Cancelled, _) => return None,
    };
    // A request is still the same to them, whoever answers it.
    if (handed || joined) && now.status == Status::Pending && was == Some(Status::Pending) && !moved {
        return None;
    }
    let open = matches!(now.status, Status::Accepted | Status::Pending);
    let mut facts = vec![(w.event.as_str(), title.to_owned()), (&w.when, w.time(now.start, now.end, &booking.visitor.tz))];
    // Whoever only keeps the note of a cancelled one was never the person they had it with.
    if let Some(person) = draft.with.as_ref().filter(|_| open || !handed) {
        facts.push((&w.with, all(Some(person), if open { &draft.beside } else { &[] })));
    }
    if !now.location.expose().is_empty() {
        facts.push((&w.place_name, now.location.expose().to_owned()));
    }
    if !open && draft.by != By::Guest && !booking.reason.expose().is_empty() {
        facts.push((&w.reason, booking.reason.expose().to_owned()));
    }
    let event = format!("{title} · {host}");
    let invited = was == Some(Status::Accepted);
    let invite = (now.status == Status::Accepted || invited).then(|| {
        let cancelled = now.status != Status::Accepted;
        let shown = before.filter(|_| cancelled).unwrap_or(now);
        let invitation = Invitation {
            uid: &uid(booking.id),
            sequence,
            cancelled,
            title: &event,
            location: shown.location.expose(),
            notes: &format!("{}: {link}", w.change),
            host: (host, address),
            guest: booking.visitor.email.expose(),
            start: shown.start,
            end: shown.end,
        };
        (invitation.method(), invitation.write(Utc::now()))
    });
    let button = open.then_some((w.change.as_str(), link));
    let (text, html) = write(&booking.visitor.lang, &fill(lead, &[("host", host)]), &facts, None, button.as_ref(), &w.guest_foot);
    Some(Letter {
        to: booking.visitor.email.expose().to_owned(),
        from: fill(&w.via, &[("host", host)]),
        // The one address that reads calendar answers.
        reply_to: Some(address.to_owned()),
        id: format!("{}.{sequence}", booking.id),
        subject: format!("{subject}: {title}"),
        text,
        html,
        invite,
    })
}

fn is_brought(draft: &Draft, email: &Text) -> bool {
    draft.booking.visitor.companions.iter().any(|one| one.email == *email)
}

/// The place is still the one the guest wrote, perhaps with something added.
fn has_own_place(draft: &Draft) -> bool {
    let words = |place: &Text| place.expose().split_whitespace().collect::<Vec<_>>().join(" ");
    draft.booking.place_by_guest && (draft.held_place.expose().is_empty() || words(&draft.held_place).contains(&words(&draft.booking.place)))
}
/// What is true by now, with the place those the guest brings may see.
fn for_companions(draft: &Draft, now: &Told) -> Told {
    let location = match has_own_place(draft) {
        true if now.status == Status::Accepted => plain_place(draft.held_place.expose()).as_str().into(),
        true => Text::default(),
        false => now.location.clone(),
    };
    Told { location, ..now.clone() }
}

/// An address a stranger wrote, as others may get it from us: nothing in it can be clicked or called. Empty when it is not
/// like an address.
fn plain_place(place: &str) -> String {
    let place = place.split_whitespace().collect::<Vec<_>>().join(" ");
    // Whatever stands between the digits, only letters end a number. One with a 0 or a + in front can be called sooner.
    let calls = place.split(char::is_alphabetic).any(|part| {
        let digits = |part: &str| part.chars().filter(|c| c.is_numeric()).count();
        let from = part.char_indices().filter(|(at, c)| *c == '+' || *c == '0' && !part[..*at].ends_with(char::is_numeric)).map(|(at, _)| at).next();
        digits(part) >= 10 || from.is_some_and(|at| digits(&part[at..]) >= 7) || part.chars().any(|c| c.is_numeric() && !c.is_ascii())
    });
    if calls || place.chars().count() > 150 || !place.chars().any(char::is_alphabetic) || place.contains(['@', '。', '．', '｡']) || place.contains("://") {
        return String::new();
    }
    let mut plain = String::new();
    for c in place.chars() {
        // Programs make a link of whatever looks like a name on the web.
        if plain.ends_with('.') && c.is_alphabetic() {
            plain.push(' ');
        }
        plain.push(c);
    }
    plain
}

/// To someone the guest brings, once it is settled. Of what the visitor wrote it only holds the plain place, and only the guest
/// can change the appointment.
fn to_companion(draft: &Draft, email: &Text, before: Option<&Told>, now: &Told, sequence: i32, address: &str) -> Option<Letter> {
    let (booking, lang) = (&draft.booking, &draft.booking.visitor.lang);
    let (w, title, host) = (words(lang), booking.title.expose(), draft.host.expose());
    let was = before.map(|told| told.status);
    let [subject, lead] = match (now.status, before) {
        (Status::Accepted, Some(told)) if told.status == Status::Accepted => match told {
            told if (told.start, told.end) != (now.start, now.end) => &w.moved,
            told if told.is_handed(now) => &w.handed,
            told if !told.missing_in(now).is_empty() => &w.joined,
            _ => &w.place,
        },
        (Status::Accepted, _) => &w.invited_along,
        (Status::Pending, Some(told)) if told.status == Status::Accepted => &w.reopened,
        (Status::Declined | Status::Cancelled, Some(told)) if told.status.counts() => if is_brought(draft, email) { &w.cancelled } else { &w.uninvited },
        _ => return None,
    };
    let on = now.status == Status::Accepted;
    // What is off is the time they know.
    let shown = before.filter(|_| !on).unwrap_or(now);
    let mut facts = vec![(w.event.as_str(), title.to_owned()), (&w.when, w.time(shown.start, shown.end, &booking.visitor.tz))];
    if let Some(person) = draft.with.as_ref().filter(|_| on) {
        facts.push((&w.with, all(Some(person), &draft.beside)));
    }
    if !shown.location.expose().is_empty() {
        facts.push((&w.place_name, place_for(draft, &shown.location)));
    }
    if is_brought(draft, email) && matches!(now.status, Status::Declined | Status::Cancelled) && draft.by != By::Guest && !booking.reason.expose().is_empty() {
        facts.push((&w.reason, booking.reason.expose().to_owned()));
    }
    let invite = (on || was == Some(Status::Accepted)).then(|| {
        let invitation = Invitation {
            uid: &uid(booking.id),
            sequence,
            cancelled: !on,
            title: &format!("{title} · {host}"),
            location: shown.location.expose(),
            notes: "",
            host: (host, address),
            guest: email.expose(),
            start: shown.start,
            end: shown.end,
        };
        (invitation.method(), invitation.write(Utc::now()))
    });
    let (text, html) = write(lang, &fill(lead, &[("host", host)]), &facts, None, None, &w.companion_foot);
    Some(Letter {
        to: email.expose().to_owned(),
        from: fill(&w.via, &[("host", host)]),
        reply_to: Some(address.to_owned()),
        id: format!("{}{COMPANION}{:x}.{sequence}", booking.id, seat_of(booking.id, email)),
        subject: format!("{subject}: {title}"),
        text,
        html,
        invite,
    })
}
fn place_for(draft: &Draft, place: &Text) -> String {
    if has_own_place(draft) { format!("{} ({})", place.expose(), words(&draft.booking.visitor.lang).from_guest) } else { place.expose().to_owned() }
}

/// Tells who of those the guest brings a mail went to, without their address. Stays the same for years (FNV-1a).
fn seat_of(booking: Uuid, email: &Text) -> u64 {
    booking.as_bytes().iter().chain(email.expose().as_bytes()).fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3))
}
/// Between the booking and whom of those the guest brings it went to, in the id of a mail.
const COMPANION: &str = ".with-";

/// The booking a mail of ours was about, and which of those the guest brings it went to.
pub fn about(mail: &str) -> Option<(Uuid, Option<u64>)> {
    let booking = mail.get(..36)?.parse().ok()?;
    Some((booking, mail[36..].strip_prefix(COMPANION).and_then(|rest| u64::from_str_radix(rest.split('.').next()?, 16).ok())))
}

/// When this guest is to be reminded, past or not. Without the offer only what was `planned` is left.
fn moments(draft: &Draft, planned: Option<DateTime<Utc>>) -> Vec<DateTime<Utc>> {
    let booking = &draft.booking;
    if booking.status != Status::Accepted || booking.start <= Utc::now() {
        return vec![];
    }
    match &draft.reminders {
        Some((minutes, _)) => minutes.iter().map(|minutes| booking.start - TimeDelta::minutes((*minutes).into())).collect(),
        None => planned.into_iter().filter(|at| *at < booking.start).collect(),
    }
}

/// Within an hour after they `heard` about it nobody needs a reminder, unless it was planned before.
fn next_reminder(draft: &Draft, planned: Option<DateTime<Utc>>, heard: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let from = heard.map_or(now, |heard| now.max(heard + TimeDelta::hours(1)));
    moments(draft, planned).into_iter().filter(|at| *at > from || *at > now && Some(*at) == planned).min()
}

/// Like the others it never holds anything the visitor wrote.
fn reminder(draft: &Draft, now: &Told, address: &str, site: &str) -> Option<Letter> {
    let (booking, host) = (&draft.booking, draft.host.expose());
    let (w, title) = (words(&booking.visitor.lang), booking.title.expose());
    let [subject, lead] = &w.reminder;
    let mut facts = vec![(w.event.as_str(), title.to_owned()), (&w.when, w.time(now.start, now.end, &booking.visitor.tz))];
    if let Some(person) = &draft.with {
        facts.push((&w.with, all(Some(person), &draft.beside)));
    }
    if !now.location.expose().is_empty() {
        facts.push((&w.place_name, now.location.expose().to_owned()));
    }
    let own = draft.reminders.as_ref().map(|(_, text)| text.expose()).filter(|text| !text.is_empty());
    let button = (w.change.as_str(), format!("{site}/b#{}", draft.key.as_ref()?));
    let (text, html) = write(&booking.visitor.lang, &fill(lead, &[("host", host)]), &facts, own, Some(&button), &w.guest_foot);
    Some(Letter {
        to: booking.visitor.email.expose().to_owned(),
        from: fill(&w.via, &[("host", host)]),
        reply_to: Some(address.to_owned()),
        id: format!("{}.reminder-{}", booking.id, Utc::now().timestamp()),
        subject: format!("{subject}: {title}"),
        text,
        html,
        invite: None,
    })
}

/// Without a link, because only the guest can change something.
fn remind_companion(draft: &Draft, email: &Text, now: &Told, address: &str) -> Letter {
    let (booking, host, lang) = (&draft.booking, draft.host.expose(), &draft.booking.visitor.lang);
    let (w, title) = (words(lang), booking.title.expose());
    let [subject, lead] = &w.reminder;
    let mut facts = vec![(w.event.as_str(), title.to_owned()), (&w.when, w.time(now.start, now.end, &booking.visitor.tz))];
    if let Some(person) = &draft.with {
        facts.push((&w.with, all(Some(person), &draft.beside)));
    }
    if !now.location.expose().is_empty() {
        facts.push((&w.place_name, place_for(draft, &now.location)));
    }
    let own = draft.reminders.as_ref().map(|(_, text)| text.expose()).filter(|text| !text.is_empty());
    let (text, html) = write(lang, &fill(lead, &[("host", host)]), &facts, own, None, &w.companion_foot);
    Letter {
        to: email.expose().to_owned(),
        from: fill(&w.via, &[("host", host)]),
        reply_to: Some(address.to_owned()),
        id: format!("{}{COMPANION}{:x}.reminder-{}", booking.id, seat_of(booking.id, email), Utc::now().timestamp()),
        subject: format!("{subject}: {title}"),
        text,
        html,
        invite: None,
    }
}

fn all(first: Option<&Text>, others: &[Text]) -> String {
    first.into_iter().chain(others).map(Text::expose).collect::<Vec<_>>().join(", ")
}

fn host_letter(draft: &Draft, [subject, lead]: &Pair, when: (DateTime<Utc>, DateTime<Utc>), message: &str, quote: Option<&str>, button: Option<(&str, String)>) -> Option<Letter> {
    let (booking, visitor, w) = (&draft.booking, &draft.booking.visitor, words(&draft.host_lang));
    let (title, name) = (booking.title.expose(), visitor.name.expose());
    let mut facts = vec![(w.event.as_str(), title.to_owned()), (&w.when, w.time(when.0, when.1, &draft.host_tz)), (&w.guest, format!("{name} ({})", visitor.email.expose()))];
    if !visitor.companions.is_empty() {
        facts.push((&w.companions, visitor.companions.iter().map(|one| format!("{} ({})", one.name.expose(), one.email.expose())).collect::<Vec<_>>().join("\n")));
    }
    if draft.with.is_some() {
        facts.push((&w.team, draft.host.expose().to_owned()));
    }
    if booking.counts() && !draft.beside.is_empty() {
        facts.push((&w.beside, all(None, &draft.beside)));
    }
    if !message.is_empty() {
        facts.push((&w.message, message.to_owned()));
    }
    let (text, html) = write(&draft.host_lang, &fill(lead, &[("name", name)]), &facts, quote, button.as_ref(), &w.host_foot);
    Some(Letter {
        to: draft.host_email.as_ref()?.expose().to_owned(),
        from: "Trinday".into(),
        reply_to: Some(visitor.email.expose().to_owned()),
        id: format!("host-{}", Uuid::new_v4()),
        subject: format!("{subject}: {title} · {name}"),
        text,
        html,
        invite: None,
    })
}

/// Lets whoever has this mailbox in. `link` counts once and only for a short time.
pub fn sign_in_letter(to: String, lang: &Lang, link: &str) -> Letter {
    let w = words(lang);
    let [subject, lead] = &w.sign_in;
    let (text, html) = write(lang, lead, &[], None, Some(&(w.sign_in_now.as_str(), link.to_owned())), &w.sign_in_foot);
    Letter { to, from: "Trinday".into(), reply_to: None, id: format!("sign-in-{}", Uuid::new_v4()), subject: subject.clone(), text, html, invite: None }
}

/// Only about what others did. The user knows what they did themselves.
fn to_host(draft: &Draft, now: &Told, site: &str) -> Option<Letter> {
    let (booking, w) = (&draft.booking, words(&draft.host_lang));
    let told = draft.host_told.as_ref();
    // Nothing else is new, whoever changed something before that.
    if let Some(told) = told.filter(|told| now.status.counts() && (told.status, told.start) == (now.status, now.start)) {
        let (joined, left) = (told.missing_in(now), now.missing_in(told));
        // A request has nobody in the calendar yet.
        let (pair, names) = match (now.status, joined.is_empty(), left.is_empty()) {
            (Status::Accepted, false, _) => (&w.mate_joined, joined),
            (Status::Accepted, true, false) => (&w.mate_left, left),
            _ if told.companions != now.companions => (&w.guest_brings, vec![]),
            _ => return None,
        };
        return host_letter(draft, &with_host(pair, &names.join(", ")), (now.start, now.end), "", None, Some((&w.bookings, format!("{site}/bookings"))));
    }
    let follows = booking.lead_id.is_some();
    let pair = match (now.status, told) {
        // The guest changed whom they bring before the user did something.
        _ if draft.by == By::Host && now.status.counts() && told.is_some_and(|told| told.companions != now.companions) => &w.guest_brings,
        _ if draft.by == By::Host => return None,
        (Status::Accepted, None) if draft.by == By::Team => &w.team_gave,
        (Status::Accepted, Some(_)) if draft.by == By::Team && follows => &w.team_moved,
        (Status::Accepted, _) if draft.by == By::Team => &w.team_accepted,
        (Status::Declined, Some(_)) if draft.by == By::Team => &w.team_declined,
        (Status::Cancelled, Some(_)) if draft.by == By::Team && !booking.passed_to.expose().is_empty() => &w.team_passed,
        (Status::Cancelled, Some(_)) if draft.by == By::Team && follows && draft.goes_on => &w.team_freed,
        (Status::Cancelled, Some(_)) if draft.by == By::Team => &w.team_cancelled,
        (Status::Pending, None) => &w.new_request,
        (Status::Pending, Some(_)) => &w.other_request,
        (Status::Accepted, None) => &w.new_booking,
        (Status::Accepted, Some(_)) => &w.guest_moved,
        (Status::Cancelled, Some(_)) if !booking.passed_to.expose().is_empty() => &w.passed_on,
        (Status::Cancelled, Some(_)) => &w.guest_cancelled,
        _ => return None,
    };
    let mut pair = with_host(pair, booking.passed_to.expose());
    if now.status == Status::Accepted && draft.by == By::Team {
        pair[1] = format!("{} {}", pair[1], if draft.in_calendar { &w.in_calendar } else { &w.not_in_calendar });
    }
    let message = if matches!(now.status, Status::Cancelled | Status::Declined) { &booking.reason } else { &booking.visitor.notes };
    host_letter(draft, &pair, (now.start, now.end), message.expose(), None, Some((&w.bookings, format!("{site}/bookings"))))
}

/// The name of the guest comes later.
fn with_host([subject, lead]: &Pair, host: &str) -> Pair {
    [subject.clone(), fill(lead, &[("host", host), ("name", "{name}")])]
}

fn said_to_host(draft: &Draft, said: &str) -> Option<Letter> {
    let [subject, lead] = &words(&draft.host_lang).guest_wrote;
    let companion = draft.booking.visitor.companions.iter().find(|one| said.starts_with(&signed(one)));
    let lead = companion.map_or_else(|| lead.clone(), |one| fill(lead, &[("name", one.name.expose())]));
    let mut letter = host_letter(draft, &[subject.clone(), lead], (draft.booking.start, draft.booking.end), "", Some(said), None)?;
    if let Some(one) = companion {
        letter.reply_to = Some(one.email.expose().to_owned());
    }
    Some(letter)
}

/// The same as text and as a page. Everything that comes in is escaped here.
pub(crate) fn write(lang: &Lang, lead: &str, facts: &[(&str, String)], quote: Option<&str>, button: Option<&(&str, String)>, foot: &str) -> (String, String) {
    let safe = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>");
    let hello = &words(lang).hello;
    let mut text = format!("{hello}\n\n{lead}\n");
    let mut rows = String::new();
    if let Some(words) = quote {
        text.push_str(&format!("\n{words}\n"));
        rows.push_str(&format!("<p style=\"margin:0 0 20px;padding:12px 16px;background:#f6f6f4;border-radius:10px\">{}</p>", safe(words)));
    }
    text.push('\n');
    if !facts.is_empty() {
    rows.push_str("<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" style=\"margin:0 0 24px\">");
    for (name, value) in facts {
        text.push_str(&format!("{name}: {value}\n"));
        rows.push_str(&format!("<tr><td style=\"padding:4px 20px 4px 0;color:#6b6b66;vertical-align:top\">{}</td><td style=\"padding:4px 0;vertical-align:top\">{}</td></tr>", safe(name), safe(value)));
    }
    rows.push_str("</table>");
    }
    if let Some((label, link)) = button {
        text.push_str(&format!("\n{label}:\n{link}\n"));
        rows.push_str(&format!("<p style=\"margin:0 0 24px\"><a href=\"{}\" style=\"display:inline-block;padding:10px 18px;border-radius:10px;background:#1c1c1a;color:#ffffff;text-decoration:none;font-weight:600\">{}</a></p>", safe(link), safe(label)));
    }
    text.push_str(&format!("\n--\n{foot}\n"));
    let html = format!(
        "<!doctype html><html lang=\"{}\" dir=\"auto\"><body style=\"margin:0;padding:32px 16px;background:#ffffff;color:#1c1c1a;font:16px/1.5 -apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif\"><div style=\"max-width:520px;margin:0 auto\"><p style=\"margin:0 0 12px\">{}</p><p style=\"margin:0 0 20px;font-size:18px;font-weight:600\">{}</p>{rows}<p style=\"margin:0;padding-top:16px;border-top:1px solid #e6e6e2;color:#6b6b66;font-size:13px\">{}</p></div></body></html>",
        lang.as_str(), safe(hello), safe(lead), safe(foot)
    );
    (text, html)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU8, Ordering};

    use crate::mock::{Mock, Nobody};
    use crate::sync::{Credential, Fault, Found, Listing, Look, Place};

    const GUEST: &str = "gast@example.com";
    const HOST: &str = "ada@example.org";

    impl Provider for Nobody {
        fn login(&self, _: &str, _: &str, _: &str) -> Option<(String, String)> {
            None
        }
        async fn find(&self, _: &Credential, _: Option<&str>) -> Result<Found, Fault> {
            Err(Fault::Missing)
        }
        async fn list(&self, _: &Place, _: &str, _: Option<&str>) -> Result<Listing, Fault> {
            Err(Fault::Missing)
        }
        async fn fetch(&self, _: &Place, _: &str, _: &[String]) -> Result<Vec<Look>, Fault> {
            Err(Fault::Missing)
        }
        async fn put(&self, _: &Place, _: &str, _: &str, _: Option<&str>) -> Result<(), Fault> {
            Err(Fault::Missing)
        }
        async fn delete(&self, _: &Place, _: &str, _: Option<&str>) -> Result<(), Fault> {
            Err(Fault::Missing)
        }
    }

    #[derive(Default)]
    struct Outbox {
        letters: Mutex<Vec<Letter>>,
        /// 1 for later, 2 for refused.
        fault: AtomicU8,
        /// Mail to them has to wait.
        deaf: Mutex<Option<&'static str>>,
    }
    impl Post for Outbox {
        fn address(&self) -> &str {
            "termine@trinday.test"
        }
        async fn send(&self, letter: Letter) -> Result<(), Unsent> {
            match self.fault.load(Ordering::Relaxed) {
                1 => return Err(Unsent::Later),
                2 => return Err(Unsent::Refused),
                _ => {}
            }
            if self.deaf.lock().unwrap().is_some_and(|deaf| deaf == letter.to) {
                return Err(Unsent::Later);
            }
            self.letters.lock().unwrap().push(letter);
            Ok(())
        }
    }

    struct World {
        service: Service<Nobody, Mock, Nobody>,
        store: Mock,
        out: Outbox,
        booking: Uuid,
    }
    impl World {
        fn new() -> Self {
            let store = Mock::booked(GUEST, HOST);
            let booking = store.0.lock().unwrap().booking.id;
            Self { service: Service::new(Nobody, store.clone(), Nobody).with_mail(), store, out: Outbox::default(), booking }
        }
        fn hurry(&self) {
            self.store.0.lock().unwrap().job = Some((Utc::now(), 0));
        }
        fn waits(&self) -> bool {
            self.store.0.lock().unwrap().job.is_some()
        }
        /// What went out since the last time: to the guest, and to the host.
        async fn sent(&self) -> (Vec<Letter>, Vec<Letter>) {
            self.service.post_due(&self.out, "https://app.test").await.unwrap();
            std::mem::take(&mut *self.out.letters.lock().unwrap()).into_iter().partition(|letter| letter.to == GUEST)
        }
        fn mail(&self) -> Incoming {
            Incoming { id: None, from: GUEST.into(), about: vec![self.booking], companion: None, automatic: false, bounce: false, calendar: None, text: String::new() }
        }
        fn reply(&self, answer: &str, from: &str, sequence: i32) -> Incoming {
            let calendar = format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:{}\r\nSEQUENCE:{sequence}\r\nATTENDEE;PARTSTAT={answer}:mailto:{from}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                uid(self.booking)
            );
            Incoming { from: from.into(), calendar: Some(calendar), ..self.mail() }
        }
    }

    #[tokio::test]
    async fn only_the_guest_can_answer() {
        let world = World::new();
        world.sent().await;
        // The mock knows no way to cancel, so an accepted no would fail here.
        assert_eq!(world.service.receive(world.reply("DECLINED", "other@example.com", 1)).await, Ok(false));
        assert_eq!(world.service.receive(Incoming { about: vec![Uuid::new_v4()], ..world.mail() }).await, Ok(false));
        assert_eq!(world.service.receive(Incoming { calendar: Some("BEGIN:VCALENDAR".into()), about: vec![], ..world.mail() }).await, Ok(false));
        // A yes is only noted.
        assert_eq!(world.service.receive(world.reply("ACCEPTED", GUEST, 1)).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().booking.answer, Some(Answer::Accepted));
        assert!(!world.waits());
    }

    #[tokio::test]
    async fn an_answer_to_an_older_time_does_not_count() {
        let world = World::new();
        world.sent().await;
        world.store.0.lock().unwrap().booking.end += chrono::TimeDelta::hours(1);
        world.hurry();
        assert_eq!(world.sent().await.0.len(), 1);
        assert_eq!(world.service.receive(world.reply("DECLINED", GUEST, 1)).await, Ok(true));
        assert_eq!(world.service.receive(world.reply("ACCEPTED", GUEST, 1)).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().booking.answer, None);
        assert_eq!(world.service.receive(world.reply("ACCEPTED", GUEST, 2)).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().booking.answer, Some(Answer::Accepted));
    }

    #[tokio::test]
    async fn too_many_mails_wait_instead_of_getting_lost() {
        let world = World::new();
        // Mail that does not get out uses nothing up.
        world.out.fault.store(1, Ordering::Relaxed);
        for _ in 0..5 {
            world.hurry();
            world.sent().await;
        }
        world.out.fault.store(0, Ordering::Relaxed);
        let mut sent = 0;
        for n in 0..31 {
            world.store.0.lock().unwrap().location = format!("Raum {n}").as_str().into();
            world.hurry();
            sent += world.sent().await.0.len();
        }
        assert_eq!((sent, world.waits()), (30, true));
        assert!(!world.store.0.lock().unwrap().booking.undelivered);
    }

    #[tokio::test]
    async fn a_lost_mail_to_the_host_says_nothing_about_the_guest() {
        for (told, undelivered) in [(true, false), (false, true)] {
            let world = World::new();
            if told {
                world.sent().await;
                assert_eq!(world.service.receive(Incoming { text: "Hallo".into(), ..world.mail() }).await, Ok(true));
            }
            world.out.fault.store(1, Ordering::Relaxed);
            world.store.0.lock().unwrap().job = Some((Utc::now(), MOST_FAILURES));
            world.sent().await;
            assert!(!world.waits(), "it was given up");
            assert_eq!(world.store.0.lock().unwrap().booking.undelivered, undelivered);
        }
    }

    /// Times that belong to the booking of tomorrow at this hour.
    fn reminding(minutes: &[u32]) -> World {
        let world = World::new();
        world.store.0.lock().unwrap().reminders = Some((minutes.to_vec(), "Bring bitte die Karte mit.".into()));
        world
    }
    impl World {
        /// As if the time had come: the appointment is that much closer.
        async fn later(&self, minutes: i64) -> Vec<Letter> {
            let by = chrono::TimeDelta::minutes(minutes);
            {
                let mut kept = self.store.0.lock().unwrap();
                let kept = &mut *kept;
                kept.booking.start -= by;
                kept.booking.end -= by;
                for at in [&mut kept.told, &mut kept.host_told].into_iter().flatten().flat_map(|told| [&mut told.start, &mut told.end]) {
                    *at -= by;
                }
                if let Some(at) = kept.told.as_mut().and_then(|told| told.at.as_mut()) {
                    *at -= by;
                }
                kept.remind_at = kept.remind_at.map(|at| at - by);
                kept.job = kept.job.map(|(due, failures)| (due - by, failures));
            }
            self.sent().await.0
        }
    }

    #[tokio::test]
    async fn the_guest_is_reminded_once_for_each_time() {
        let world = reminding(&[60, 600]);
        assert_eq!(world.sent().await.0.len(), 1, "the confirmation");
        assert!(world.later(800).await.is_empty(), "too early");
        let first = world.later(50).await;
        assert_eq!(first.len(), 1);
        assert_eq!((first[0].subject.as_str(), first[0].invite.is_some()), ("Reminder: Gespräch", false));
        assert!(first[0].text.contains("Bring bitte die Karte mit.") && first[0].text.contains("https://app.test/b#") && !first[0].text.contains("Gast"), "{}", first[0].text);
        world.hurry();
        assert!(world.sent().await.0.is_empty(), "not again");
        assert_eq!(world.later(550).await.len(), 1);
        assert!(!world.waits(), "nothing is left to say");
        assert!(world.later(20).await.is_empty());
    }

    #[tokio::test]
    async fn nobody_is_reminded_of_what_they_just_heard() {
        // Two days before is over, and a minute from now is too soon after the confirmation.
        let world = reminding(&[2880, 1439]);
        assert_eq!(world.sent().await.0.len(), 1);
        assert!(!world.waits());
        // Not even when something else happens within that hour.
        let world = reminding(&[1400]);
        world.sent().await;
        world.later(10).await;
        world.hurry();
        world.sent().await;
        assert!(!world.waits());
        // A new place does not take away what was planned.
        let world = reminding(&[1200]);
        world.sent().await;
        world.later(230).await;
        world.store.0.lock().unwrap().location = "Raum 2".into();
        world.hurry();
        assert_eq!(world.sent().await.0.len(), 1);
        assert_eq!(world.later(15).await.len(), 1);
    }

    #[tokio::test]
    async fn a_reminder_follows_the_appointment() {
        let world = reminding(&[600]);
        world.sent().await;
        {
            let mut kept = world.store.0.lock().unwrap();
            kept.booking.start += chrono::TimeDelta::days(1);
            kept.booking.end += chrono::TimeDelta::days(1);
        }
        world.hurry();
        assert_eq!(world.sent().await.0.len(), 1, "the new time");
        assert!(world.later(900).await.is_empty(), "the old time is forgotten");
        assert_eq!(world.later(1440).await.len(), 1);

        let world = reminding(&[600]);
        world.sent().await;
        world.store.0.lock().unwrap().booking.status = Status::Cancelled;
        world.hurry();
        world.sent().await;
        assert!(!world.waits() && world.later(900).await.is_empty(), "called off");
    }

    #[tokio::test]
    async fn trouble_with_a_reminder_ends_with_the_appointment() {
        let world = reminding(&[60]);
        world.sent().await;
        world.out.fault.store(1, Ordering::Relaxed);
        world.store.0.lock().unwrap().unsaid = "Bis gleich".into();
        assert!(world.later(1390).await.is_empty() && world.waits(), "it tries again");
        world.out.fault.store(0, Ordering::Relaxed);
        world.hurry();
        assert_eq!(world.sent().await.0.len(), 1);

        let world = reminding(&[60]);
        world.sent().await;
        world.out.fault.store(1, Ordering::Relaxed);
        world.later(1390).await;
        world.out.fault.store(0, Ordering::Relaxed);
        assert!(world.later(60).await.is_empty(), "it has begun");
        assert!(!world.waits() && !world.store.0.lock().unwrap().booking.undelivered);
    }

    #[tokio::test]
    async fn what_was_planned_stays_when_the_offer_is_gone() {
        let world = reminding(&[60]);
        world.sent().await;
        world.store.0.lock().unwrap().reminders = None;
        assert_eq!(world.later(1390).await.len(), 1);
        assert!(!world.waits());
    }

    const KIM: &str = "kim@example.com";
    const BO: &str = "bo@example.com";

    /// The guest brings two others, and everyone was told.
    async fn crowd(status: Status) -> (World, Vec<Letter>) {
        let world = World::new();
        {
            let mut kept = world.store.0.lock().unwrap();
            kept.booking.status = status;
            kept.booking.visitor.companions = [("Kim", KIM), ("Bo", BO)].map(|(name, email)| Companion { name: name.into(), email: email.into() }).to_vec();
        }
        let letters = world.to_companions().await;
        (world, letters)
    }
    impl World {
        async fn to_companions(&self) -> Vec<Letter> {
            self.hurry();
            self.sent().await.1.into_iter().filter(|letter| letter.to != HOST).collect()
        }
        async fn becomes(&self, status: Status) -> Vec<Letter> {
            self.store.0.lock().unwrap().booking.status = status;
            self.to_companions().await
        }
    }
    fn told(letters: &[Letter]) -> Vec<(&str, &str, Option<&str>)> {
        letters.iter().map(|letter| (letter.to.as_str(), letter.subject.as_str(), letter.invite.as_ref().map(|(method, _)| *method))).collect()
    }

    #[tokio::test]
    async fn those_the_guest_brings_hear_only_what_is_settled() {
        let (world, letters) = crowd(Status::Pending).await;
        assert!(letters.is_empty(), "nobody agreed yet");
        let letters = world.becomes(Status::Accepted).await;
        assert_eq!(told(&letters), [(KIM, "Invitation: Gespräch", Some("REQUEST")), (BO, "Invitation: Gespräch", Some("REQUEST"))]);
        for letter in &letters {
            let all = format!("{}{}{}", letter.text, letter.html, letter.invite.as_ref().unwrap().1);
            assert!(!all.contains("/b#") && !all.contains("Gast") && !all.contains("Kim") && !all.contains(GUEST), "{all}");
        }
        assert!(world.to_companions().await.is_empty(), "only once");
        // Another time that waits for a yes, and then a no.
        assert_eq!(told(&world.becomes(Status::Pending).await), [(KIM, "Looking for a new time: Gespräch", Some("CANCEL")), (BO, "Looking for a new time: Gespräch", Some("CANCEL"))]);
        assert_eq!(told(&world.becomes(Status::Declined).await)[0], (KIM, "Cancelled: Gespräch", None));
        // One that never was settled says nothing.
        let (world, _) = crowd(Status::Pending).await;
        assert!(world.becomes(Status::Declined).await.is_empty());
    }

    #[tokio::test]
    async fn those_the_guest_brings_answer_only_for_themselves() {
        let (world, letters) = crowd(Status::Accepted).await;
        assert_eq!(about(&letters[1].id), Some((world.booking, Some(seat_of(world.booking, &BO.into())))));
        assert_eq!(about(&format!("{}.3@example.org", world.booking)), Some((world.booking, None)));
        // The mock knows no way to cancel, so calling it off would fail here.
        assert_eq!(world.service.receive(world.reply("DECLINED", KIM, 1)).await, Ok(true));
        assert_eq!(world.service.receive(Incoming { from: "mailer-daemon@example.com".into(), bounce: true, companion: about(&letters[1].id).unwrap().1, ..world.mail() }).await, Ok(true));
        // Also when a program sends it from the mailbox of the guest.
        assert_eq!(world.service.receive(Incoming { from: GUEST.into(), ..world.reply("DECLINED", KIM, 1) }).await, Ok(true));
        {
            let kept = world.store.0.lock().unwrap();
            let known: Vec<_> = kept.companions.iter().map(|one| (one.email.expose(), one.answer, one.undelivered)).collect();
            assert_eq!(known, [(KIM, Some(Answer::Declined), false), (BO, None, true)]);
            assert!(!kept.booking.undelivered && kept.booking.answer.is_none());
        }
        assert_eq!(world.service.receive(Incoming { from: KIM.into(), text: "Ich komme später".into(), ..world.mail() }).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().booking.said.expose(), "Kim (kim@example.com):\nIch komme später");
        let (_, own) = world.sent().await;
        let letter = own.iter().find(|letter| letter.to == HOST && letter.text.contains("komme später")).unwrap();
        assert!(letter.text.contains("Kim hat geschrieben") || letter.text.contains("Kim wrote"), "{}", letter.text);
        assert_eq!(letter.reply_to.as_deref(), Some(KIM));
        // Nor can they call it off in the name of the guest.
        assert_eq!(world.service.receive(Incoming { from: KIM.into(), ..world.reply("DECLINED", GUEST, 1) }).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().booking.status, Status::Accepted);
        // An answer to an older time does not count.
        world.store.0.lock().unwrap().booking.end += chrono::TimeDelta::hours(1);
        assert_eq!(told(&world.to_companions().await)[0], (KIM, "Moved: Gespräch", Some("REQUEST")));
        assert_eq!(world.service.receive(world.reply("ACCEPTED", KIM, 1)).await, Ok(true));
        assert_eq!(world.store.0.lock().unwrap().companions[0].answer, None);
    }

    #[tokio::test]
    async fn those_the_guest_brings_get_the_place_without_anything_to_click() {
        let (world, _) = crowd(Status::Pending).await;
        {
            let mut kept = world.store.0.lock().unwrap();
            (kept.booking.place, kept.booking.place_by_guest) = ("evil.example".into(), true);
            kept.location = "evil.example, 2. Stock".into();
        }
        let letters = world.becomes(Status::Accepted).await;
        assert_eq!(letters.len(), 2);
        for letter in &letters {
            assert!(letter.text.contains("Where: evil. example, 2. Stock (entered by the guest)"), "{}", letter.text);
            assert!(!format!("{}{}{}", letter.text, letter.html, letter.invite.as_ref().unwrap().1).contains("evil.example"));
        }
    }

    #[tokio::test]
    async fn a_place_of_the_host_is_not_said_to_be_from_the_guest() {
        let (world, _) = crowd(Status::Pending).await;
        {
            let mut kept = world.store.0.lock().unwrap();
            (kept.booking.place, kept.booking.place_by_guest) = ("Werkstr. 5".into(), true);
            kept.location = "https://meet.example.com/x".into();
        }
        let letters = world.becomes(Status::Accepted).await;
        assert!(letters[0].text.contains("https://meet.example.com/x") && !letters[0].text.contains("entered by"), "{}", letters[0].text);
    }

    #[tokio::test]
    async fn an_answer_stays_while_the_time_does() {
        let (world, _) = crowd(Status::Accepted).await;
        world.service.receive(world.reply("DECLINED", KIM, 1)).await.unwrap();
        world.store.0.lock().unwrap().location = "Raum 4".into();
        assert_eq!(told(&world.to_companions().await)[0], (KIM, "Changed: Gespräch", Some("REQUEST")));
        assert_eq!(world.store.0.lock().unwrap().companions[0].answer, Some(Answer::Declined));
    }

    #[test]
    fn a_place_a_stranger_wrote_is_only_an_address() {
        for (place, plain) in [
            ("Werkstr. 5,\n24118  Kiel", "Werkstr. 5, 24118 Kiel"),
            ("Haus 12-14 24118 Kiel", "Haus 12-14 24118 Kiel"),
            ("St.Georg 3/4", "St. Georg 3/4"),
            ("Kiel, www.evil.com/x", "Kiel, www. evil. com/x"),
            ("Ruf an: 0900 123 456, Kiel", ""),
            ("Kiel +49 (431) 1234", ""),
            ("0431 5555", ""),
            ("Ruf 0900–123,456", ""),
            ("Ruf ０９００ １２３", ""),
            ("Str. 5, 04107 Leipzig", "Str. 5, 04107 Leipzig"),
            ("Haus 12-14, 24118 Kiel", "Haus 12-14, 24118 Kiel"),
            ("a@example.com", ""),
            ("https://evil.example", ""),
        ] {
            assert_eq!(plain_place(place), plain);
        }
        assert_eq!(plain_place(&"Kiel ".repeat(40)), "");
    }

    #[tokio::test]
    async fn whoever_the_guest_brings_can_change() {
        let (world, _) = crowd(Status::Accepted).await;
        let bring = |all: &[&str]| world.store.0.lock().unwrap().booking.visitor.companions = all.iter().map(|email| Companion { name: "X".into(), email: (*email).into() }).collect();
        bring(&[BO, "lu@example.com"]);
        world.hurry();
        let (_, letters) = world.sent().await;
        let own: Vec<_> = letters.iter().filter(|letter| letter.to == HOST).collect();
        assert!(own.len() == 1 && own[0].text.contains("lu@example.com") && own[0].text.contains("weiteren Teilnehmer"), "{:?}", own.iter().map(|one| &one.text).collect::<Vec<_>>());
        let rest: Vec<_> = letters.into_iter().filter(|letter| letter.to != HOST).collect();
        assert_eq!(told(&rest), [("lu@example.com", "Invitation: Gespräch", Some("REQUEST")), (KIM, "No longer invited: Gespräch", Some("CANCEL"))]);
        assert!(world.to_companions().await.is_empty(), "only once");
        // Whoever is out can change nothing any more, also not for the guest.
        for name in [KIM, GUEST] {
            assert_eq!(world.service.receive(Incoming { from: KIM.into(), ..world.reply("DECLINED", name, 9) }).await, Ok(true));
        }
        assert_eq!(world.service.receive(Incoming { from: KIM.into(), text: "Schade".into(), ..world.mail() }).await, Ok(false));
        bring(&[BO, KIM]);
        let letters = world.to_companions().await;
        assert_eq!(told(&letters), [(KIM, "Invitation: Gespräch", Some("REQUEST")), ("lu@example.com", "No longer invited: Gespräch", Some("CANCEL"))]);
        assert!(letters[0].invite.as_ref().unwrap().1.contains("SEQUENCE:3\r\n"));
    }

    #[tokio::test]
    async fn those_the_guest_brings_are_reminded_once() {
        let (world, _) = crowd(Status::Accepted).await;
        {
            let mut held = world.store.0.lock().unwrap();
            let kept = &mut *held;
            // An hour before, and that was a minute ago. They have known it since yesterday.
            let start = Utc::now() + TimeDelta::minutes(59);
            let known = Some(Utc::now() - TimeDelta::days(1));
            (kept.booking.start, kept.booking.end) = (start, start + TimeDelta::minutes(30));
            let end = kept.booking.end;
            kept.reminders = Some((vec![60], "Karte mitbringen".into()));
            kept.remind_at = Some(start - TimeDelta::hours(1));
            for told in [kept.told.as_mut().unwrap(), kept.host_told.as_mut().unwrap()] {
                (told.start, told.end, told.at) = (start, end, known);
            }
            for heard in &mut kept.companions {
                (heard.told.start, heard.told.end, heard.told.at) = (start, end, known);
            }
        }
        *world.out.deaf.lock().unwrap() = Some(KIM);
        world.hurry();
        let (guest, others) = world.sent().await;
        assert_eq!((guest.len(), told(&others)), (1, vec![(BO, "Reminder: Gespräch", None)]));
        assert!(others[0].text.contains("Karte mitbringen") && !others[0].text.contains("/b#"));
        assert!(world.waits());
        *world.out.deaf.lock().unwrap() = None;
        // Also when the offer is gone by now.
        world.store.0.lock().unwrap().reminders = None;
        world.hurry();
        let (guest, others) = world.sent().await;
        assert_eq!((guest.len(), told(&others)), (0, vec![(KIM, "Reminder: Gespräch", None)]));
        assert!(!world.waits());
    }

    #[tokio::test]
    async fn trouble_with_one_repeats_nothing_for_the_others() {
        let (world, _) = crowd(Status::Pending).await;
        *world.out.deaf.lock().unwrap() = Some(KIM);
        assert_eq!(told(&world.becomes(Status::Accepted).await), [(BO, "Invitation: Gespräch", Some("REQUEST"))]);
        assert!(world.waits());
        *world.out.deaf.lock().unwrap() = None;
        assert_eq!(told(&world.to_companions().await), [(KIM, "Invitation: Gespräch", Some("REQUEST"))]);
        assert!(!world.waits());
        // Whoever cannot be reached is given up one day, and the guest is fine.
        *world.out.deaf.lock().unwrap() = Some(KIM);
        {
            let mut kept = world.store.0.lock().unwrap();
            kept.booking.end += chrono::TimeDelta::hours(1);
            kept.job = Some((Utc::now(), MOST_FAILURES));
        }
        world.sent().await;
        let kept = world.store.0.lock().unwrap();
        assert!(kept.job.is_none() && !kept.booking.undelivered && kept.companions.iter().any(|one| one.email.expose() == KIM && one.undelivered));
    }

    #[test]
    fn keeps_only_what_they_wrote_themselves() {
        assert_eq!(own_words("Kann ich jemanden mitbringen?\n\nAm Mi., 24. Dez. 2026 um 12:00 schrieb Ada über Trinday\n<termine@example.org>:\n\n> Hallo,\n> dein Termin"), "Kann ich jemanden mitbringen?");
        assert_eq!(own_words("Yes: two things\n\nOn Wed Ada wrote:\n> Hello"), "Yes: two things");
        assert_eq!(own_words("Danke!\n________________________________\nVon: Ada"), "Danke!");
        assert_eq!(own_words("Drei Fragen:\neins"), "Drei Fragen:\neins");
    }

    #[test]
    fn a_page_cannot_be_broken_out_of() {
        let (text, html) = write(&Lang::default(), "<b>x</b>", &[("Ort", "\"><script>".into())], Some("a\nb"), None, "Fuß");
        assert!(!html.contains("<script>") && !html.contains("<b>x") && html.contains("a<br>b"));
        assert!(text.contains("<b>x</b>"));
    }
}
