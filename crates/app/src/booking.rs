//! Others book time with a user. They learn when the user is free and nothing else.

use std::future::Future;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Answer, Details, Event, Hours, Lang, Offer, Schedule, Text, Visitor, When, slots, taken, valid_slug};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::attempts::Attempts;
use crate::{Access, Error, Identity, Service, Store, Versioned, sync::Provider};

/// The most a visitor can ask for at once.
const LONGEST_LOOK: TimeDelta = TimeDelta::days(45);
/// Bookings one address can have ahead of it with one user.
const MOST_AHEAD: usize = 10;
const WORKDAY: Hours = [9 * 60, 17 * 60];

/// Stands for someone from outside who named a page or holds the secret of a booking. It opens nothing but `BookingStore`,
/// so no calendar can be read with it.
#[derive(Clone, Copy)]
pub struct Visit(Access);
impl Visit {
    /// For the store, which found out whose page it is.
    pub fn to(user_id: Uuid, workspace_id: Uuid) -> Self {
        Self(Access { user_id, workspace_id })
    }
    pub fn user_id(&self) -> Uuid {
        self.0.user_id
    }
    pub fn workspace_id(&self) -> Uuid {
        self.0.workspace_id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    /// Its public address.
    pub handle: String,
    /// What visitors call the user.
    pub name: Text,
    /// Calendars that do not make the user busy.
    #[serde(default)]
    pub ignored: Vec<Uuid>,
    /// Whether the user gets mail about bookings, and in what language.
    #[serde(default = "yes")]
    pub notify: bool,
    #[serde(default)]
    pub lang: Lang,
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Waits for the user. Its time is kept free.
    Pending,
    Accepted,
    Declined,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Booking {
    pub id: Uuid,
    pub offer_id: Option<Uuid>,
    pub title: Text,
    pub visitor: Visitor,
    pub status: Status,
    /// Why it was declined or cancelled.
    pub reason: Text,
    /// Where the event is now, if there is one.
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub event_id: Option<Uuid>,
    /// The visitor does not get our mail.
    pub undelivered: bool,
    /// From their calendar.
    pub answer: Option<Answer>,
    /// What they last wrote back.
    pub said: Text,
}
impl Booking {
    fn counts(&self) -> bool {
        matches!(self.status, Status::Pending | Status::Accepted)
    }
    fn is_ahead(&self, now: DateTime<Utc>) -> bool {
        self.counts() && self.start > now
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Setup {
    pub page: Option<Page>,
    pub schedules: Vec<Schedule>,
    pub offers: Vec<Offer>,
    pub bookings: Vec<Booking>,
    /// Whether mail is sent at all, and where the user gets it.
    pub mail: bool,
    pub email: Option<Text>,
}

/// Everything that decides whether a time is free.
pub struct Ledger {
    pub page: Page,
    pub schedules: Vec<Schedule>,
    /// Those without a calendar cannot be booked, also when it only takes no changes.
    pub offers: Vec<Offer>,
    /// Without those that are long over.
    pub bookings: Vec<Booking>,
    /// Those of the bookings. When times are asked for, also those of calendars that count, unless they are long over.
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    /// `tz` and the name `hours` are for the first schedule, which a new page gets.
    SavePage { page: Page, tz: String, hours: Text },
    SaveSchedule { schedule: Schedule },
    DeleteSchedule { id: Uuid },
    SaveOffer { offer: Offer },
    DeleteOffer { id: Uuid },
    Accept { id: Uuid },
    Decline { id: Uuid, #[serde(default)] reason: Text },
    Cancel { id: Uuid, #[serde(default)] reason: Text },
}

/// What visitors see of an offer.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    slug: String,
    title: Text,
    description: Text,
    /// Empty for a link, which only those get who booked.
    location: Text,
    online: bool,
    minutes: u16,
    confirm: bool,
}
impl Shown {
    fn new(offer: &Offer) -> Self {
        let online = offer.location.expose().split_whitespace().any(is_link);
        Self {
            slug: offer.slug.clone(),
            title: offer.title.clone(),
            description: offer.description.clone(),
            location: if online { Text::default() } else { offer.location.clone() },
            online,
            minutes: offer.minutes,
            confirm: offer.confirm,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Welcome {
    name: Text,
    offers: Vec<Shown>,
}

#[derive(Debug, Serialize)]
pub struct Free {
    name: Text,
    offer: Shown,
    slots: Vec<DateTime<Utc>>,
    /// Whether whoever books gets a mail.
    mail: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Range {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}
impl Range {
    fn checked(self) -> Result<(DateTime<Utc>, DateTime<Utc>), Error> {
        if self.from < self.to && self.to - self.from <= LONGEST_LOOK { Ok((self.from, self.to)) } else { Err(Error::Invalid) }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// A secret the visitor made up. Without the answer they can ask again and still get only one booking.
    pub key: String,
    pub start: DateTime<Utc>,
    pub visitor: Visitor,
}

/// What someone sees of their own booking.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    id: Uuid,
    /// Of the user.
    host: Text,
    title: Text,
    location: Text,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    status: Status,
    reason: Text,
    visitor: Visitor,
    /// Where to book again. Empty when that is no longer possible.
    handle: String,
    slug: Option<String>,
    /// The user has to agree to another time.
    confirm: bool,
    mail: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Wish {
    Show,
    Slots { from: DateTime<Utc>, to: DateTime<Utc> },
    Move { start: DateTime<Utc> },
    Cancel { #[serde(default)] reason: Text },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Reply {
    Ticket(Box<Ticket>),
    Slots { slots: Vec<DateTime<Utc>> },
}

/// How a booking and its event change together.
pub struct Entry<'a> {
    pub booking: &'a Booking,
    /// Of a new booking: the secret, of which only the hash may be stored.
    pub key: Option<&'a str>,
    pub event: Option<&'a Event>,
    pub gone: Option<Versioned>,
    /// The visitor did it, so the user has to hear about it.
    pub by_guest: bool,
}

pub trait BookingStore: Send + Sync + 'static {
    fn booking_setup(&self, access: Access) -> impl Future<Output = Result<Setup, Error>> + Send;
    /// Only the commands about the setup. Fails with `Stale` when an address is taken, and with `Invalid` for a schedule in use.
    fn set_up(&self, access: Access, command: Command) -> impl Future<Output = Result<(), Error>> + Send;
    fn visit(&self, handle: &str) -> impl Future<Output = Result<Option<Visit>, Error>> + Send;
    fn visit_with(&self, key: &str) -> impl Future<Output = Result<Option<(Visit, Uuid)>, Error>> + Send;
    fn ledger(&self, visit: Visit, now: DateTime<Utc>, all: bool) -> impl Future<Output = Result<Ledger, Error>> + Send;
    fn booking(&self, visit: Visit, id: Uuid) -> impl Future<Output = Result<Option<Booking>, Error>> + Send;
    /// Completely or not at all.
    fn enter(&self, visit: Visit, entry: Entry<'_>) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Limits for people without an account.
pub(crate) struct Counter {
    looks: Attempts<String>,
    tries: Attempts<String>,
    pages: Attempts<Uuid>,
    /// One is held while someone books, so nobody else gets the same time. Few users share one.
    /// Enough as long as one server does all the writing.
    turns: [Mutex<()>; 64],
}
impl Counter {
    fn turn(&self, workspace: Uuid) -> &Mutex<()> {
        &self.turns[usize::from(workspace.as_bytes()[15]) % self.turns.len()]
    }
}
impl Default for Counter {
    fn default() -> Self {
        Self { looks: Attempts::new(300), tries: Attempts::new(15), pages: Attempts::new(60), turns: std::array::from_fn(|_| Mutex::default()) }
    }
}

impl Ledger {
    fn open(&self) -> impl Iterator<Item = &Offer> {
        self.offers.iter().filter(|offer| offer.active && offer.calendar_id.is_some())
    }
    fn offer(&self, slug: &str) -> Result<&Offer, Error> {
        self.open().find(|offer| offer.slug == slug).ok_or(Error::NotFound)
    }

    /// `except` is a booking that moves, so its own time counts as free.
    fn free(&self, offer: &Offer, except: Option<&Booking>, now: DateTime<Utc>, range: (DateTime<Utc>, DateTime<Utc>)) -> Result<Vec<DateTime<Utc>>, Error> {
        // Someone can name any year, and series would be followed until then.
        let range = (range.0.max(now - TimeDelta::days(1)), range.1.min(now + TimeDelta::days(i64::from(offer.ahead) + 2)));
        if range.0 >= range.1 {
            return Ok(vec![]);
        }
        let schedule = self.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).ok_or(Error::NotFound)?;
        let around = TimeDelta::days(2);
        let mut busy = vec![];
        for event in self.events.iter().filter(|event| Some(event.id) != except.and_then(|booking| booking.event_id)) {
            // An event nobody can read must not stop everything.
            busy.extend(taken(event, &schedule.tz, range.0 - around, range.1 + around).unwrap_or_default());
        }
        let mut booked = vec![];
        for booking in self.bookings.iter().filter(|booking| booking.counts() && Some(booking.id) != except.map(|booking| booking.id)) {
            let own = self.offers.iter().find(|offer| Some(offer.id) == booking.offer_id);
            let pad = |minutes: fn(&Offer) -> u16| TimeDelta::minutes(own.map_or(0, minutes).into());
            busy.push((booking.start - pad(|offer| offer.before), booking.end + pad(|offer| offer.after)));
            if booking.offer_id == Some(offer.id) {
                booked.push(booking.start);
            }
        }
        slots(offer, schedule, &busy, &booked, now, range).map_err(|_| Error::Invalid)
    }

    fn is_free(&self, offer: &Offer, except: Option<&Booking>, now: DateTime<Utc>, start: DateTime<Utc>) -> Result<bool, Error> {
        let Some(end) = start.checked_add_signed(TimeDelta::minutes(1)) else { return Ok(false) };
        Ok(self.free(offer, except, now, (start, end))?.contains(&start))
    }

    fn event_for(&self, offer: &Offer, booking: &Booking) -> Result<Event, Error> {
        let tz = self.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).map_or("UTC", |schedule| schedule.tz.as_str());
        let visitor = &booking.visitor;
        let mut words = visitor.notes.expose().to_owned();
        // The app would offer to join a call that a stranger wants the user in.
        if domain::meeting(&Text::default(), &visitor.notes).is_some() {
            words = words.split("https://").collect();
        }
        let notes = [visitor.name.expose(), visitor.email.expose(), &words].into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
        let details = Details {
            title: format!("{}: {}", offer.title.expose(), visitor.name.expose()).as_str().into(),
            location: offer.location.clone(),
            notes: notes.as_str().into(),
            reminders: vec![10],
            color: None,
            free: false,
            private: false,
            guests: vec![],
            answer: None,
            when: when(booking, tz)?,
        };
        let event = Event { id: Uuid::new_v4(), calendar_id: offer.calendar_id.ok_or(Error::NotFound)?, details, rule: None, exceptions: vec![], task: None, locked: None, organizer: None, version: 0 };
        domain::validate(&event).map_err(|_| Error::Invalid)?;
        Ok(event)
    }

    fn event_of(&self, booking: &Booking) -> Option<&Event> {
        self.events.iter().find(|event| Some(event.id) == booking.event_id)
    }

    fn ticket(&self, booking: &Booking, mail: bool) -> Ticket {
        let offer = self.open().find(|offer| Some(offer.id) == booking.offer_id);
        let location = self.event_of(booking).filter(|_| booking.status == Status::Accepted).map(|event| event.details.location.clone());
        Ticket {
            id: booking.id,
            host: self.page.name.clone(),
            title: booking.title.clone(),
            location: location.unwrap_or_default(),
            start: booking.start,
            end: booking.end,
            status: booking.status,
            reason: booking.reason.clone(),
            visitor: booking.visitor.clone(),
            handle: self.page.handle.clone(),
            confirm: offer.is_some_and(|offer| offer.confirm),
            slug: offer.map(|offer| offer.slug.clone()),
            mail: mail && !booking.undelivered,
        }
    }
}

fn when(booking: &Booking, tz: &str) -> Result<When, Error> {
    let local = |at: DateTime<Utc>| domain::convert(&at.format("%Y-%m-%dT%H:%M").to_string(), "UTC", tz).map_err(|_| Error::Invalid);
    let when = When::timed(&local(booking.start)?, &local(booking.end)?, tz);
    // In the hour that comes twice in autumn, local time can mean another moment.
    match when.ok().filter(|when| domain::moments(when) == Some((booking.start, booking.end))) {
        Some(when) => Ok(when),
        None if tz != "UTC" => self::when(booking, "UTC"),
        None => Err(Error::Invalid),
    }
}

/// Also without a scheme, as people type it.
fn is_link(word: &str) -> bool {
    let host = |host: &str| host.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && end.len() >= 2 && end.bytes().all(|b| b.is_ascii_alphabetic()));
    word.contains("://") || word.split_once('/').is_some_and(|(name, _)| host(name))
}

fn is_key(key: &str) -> bool {
    (43..=100).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// Long enough for an explanation.
fn reason(text: Text) -> Result<Text, Error> {
    if text.expose().chars().count() <= 1000 && !text.expose().contains('\0') { Ok(text.expose().trim().into()) } else { Err(Error::Invalid) }
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn booking_setup(&self, token: &str, workspace_id: Uuid) -> Result<Setup, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.setup(access).await
    }

    async fn setup(&self, access: Access) -> Result<Setup, Error> {
        Ok(Setup { mail: self.mails, ..self.store.booking_setup(access).await? })
    }

    pub async fn manage_booking(&self, token: &str, workspace_id: Uuid, command: Command) -> Result<Setup, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let fine = match &command {
            Command::SavePage { page, tz, hours } => {
                let name = page.name.expose().trim().chars().count();
                (3..=40).contains(&page.handle.len()) && valid_slug(&page.handle) && (1..=100).contains(&name) && page.ignored.len() <= 200 && first_schedule(tz, hours).validate().is_ok()
            }
            Command::SaveSchedule { schedule } => schedule.validate().is_ok(),
            Command::SaveOffer { offer } => offer.validate().is_ok(),
            _ => true,
        };
        if !fine {
            return Err(Error::Invalid);
        }
        match command {
            Command::Accept { id } => self.decide(access, id, Status::Accepted, Text::default()).await?,
            Command::Decline { id, reason: why } => self.decide(access, id, Status::Declined, reason(why)?).await?,
            Command::Cancel { id, reason: why } => self.decide(access, id, Status::Cancelled, reason(why)?).await?,
            setup => {
                let _turn = self.counter.turn(workspace_id).lock().await;
                self.store.set_up(access, setup).await?;
            }
        }
        self.tell(workspace_id);
        self.setup(access).await
    }

    async fn decide(&self, access: Access, id: Uuid, status: Status, reason: Text) -> Result<(), Error> {
        self.rebook(Visit(access), id, false, |ledger, booking| {
            let fits = if status == Status::Cancelled { booking.status == Status::Accepted && booking.end > Utc::now() } else { booking.status == Status::Pending };
            if !fits {
                return Err(Error::Stale);
            }
            if status == Status::Accepted {
                let offer = ledger.offers.iter().find(|offer| Some(offer.id) == booking.offer_id).ok_or(Error::NotFound)?;
                let event = ledger.event_for(offer, booking)?;
                return Ok((Booking { status, event_id: Some(event.id), ..booking.clone() }, Some(event)));
            }
            Ok((Booking { status, reason: reason.clone(), ..booking.clone() }, None))
        })
        .await
        .map(drop)
    }

    /// Changes one booking and its event. Without an event afterwards the one from before goes.
    async fn rebook(&self, visit: Visit, id: Uuid, by_guest: bool, change: impl Fn(&Ledger, &Booking) -> Result<(Booking, Option<Event>), Error>) -> Result<(Ledger, Booking), Error> {
        let turn = self.counter.turn(visit.workspace_id()).lock().await;
        for _ in 0..3 {
            let mut ledger = self.store.ledger(visit, Utc::now(), true).await?;
            let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
            // Whoever changed it has guests, details or more dates in it that must not get lost.
            if ledger.event_of(&booking).is_some_and(|event| event.locked.is_some() || event.rule.is_some()) {
                return Err(Error::Refused);
            }
            let (next, event) = change(&ledger, &booking)?;
            let gone = if event.is_none() { ledger.event_of(&booking).map(|event| Versioned { id: event.id, version: event.version }) } else { None };
            match self.store.enter(visit, Entry { booking: &next, key: None, event: event.as_ref(), gone, by_guest }).await {
                // A sync touched the event at this moment.
                Err(Error::Stale) => {}
                done => {
                    done?;
                    if let Some(event) = event {
                        ledger.events.retain(|other| other.id != event.id);
                        ledger.events.push(event);
                    }
                    drop(turn);
                    self.spread(visit).await;
                    return Ok((ledger, next));
                }
            }
        }
        // Not `Stale`: that would say the booking itself no longer allows it.
        Err(Error::Storage("a booking kept changing"))
    }

    /// After an event was written for someone from outside.
    async fn spread(&self, visit: Visit) {
        self.tell(visit.workspace_id());
        self.renew(visit.0).await;
        self.wake.notify_one();
        self.posting.notify_one();
    }

    async fn visit(&self, from: &str, handle: &str) -> Result<Visit, Error> {
        self.counter.looks.take(from.to_owned())?;
        if !valid_slug(handle) {
            return Err(Error::NotFound);
        }
        self.store.visit(handle).await?.ok_or(Error::NotFound)
    }

    /// `from` tells people without an account apart, and is not kept.
    pub async fn welcome(&self, from: &str, handle: &str) -> Result<Welcome, Error> {
        let ledger = self.store.ledger(self.visit(from, handle).await?, Utc::now(), false).await?;
        Ok(Welcome { name: ledger.page.name.clone(), offers: ledger.open().map(Shown::new).collect() })
    }

    pub async fn free(&self, from: &str, handle: &str, slug: &str, range: Range) -> Result<Free, Error> {
        let range = range.checked()?;
        let (visit, now) = (self.visit(from, handle).await?, Utc::now());
        let ledger = self.store.ledger(visit, now, true).await?;
        let offer = ledger.offer(slug)?;
        Ok(Free { name: ledger.page.name.clone(), offer: Shown::new(offer), slots: ledger.free(offer, None, now, range)?, mail: self.mails })
    }

    /// Fails with `Stale` when the time is no longer free. Asking again with the same key gives the same booking.
    pub async fn book(&self, from: &str, handle: &str, slug: &str, request: Request) -> Result<Ticket, Error> {
        if !is_key(&request.key) {
            return Err(Error::Invalid);
        }
        let visitor = request.visitor.checked().map_err(|_| Error::Invalid)?;
        let visit = self.visit(from, handle).await?;
        self.counter.tries.take(from.to_owned())?;
        let turn = self.counter.turn(visit.workspace_id()).lock().await;
        let now = Utc::now();
        let mut ledger = self.store.ledger(visit, now, true).await?;
        if let Some((same, id)) = self.store.visit_with(&request.key).await? {
            let booking = self.store.booking(same, id).await?.filter(|_| same.workspace_id() == visit.workspace_id());
            return Ok(ledger.ticket(&booking.ok_or(Error::Stale)?, self.mails));
        }
        let offer = ledger.offer(slug)?;
        if !ledger.is_free(offer, None, now, request.start)? {
            return Err(Error::Stale);
        }
        let ahead = ledger.bookings.iter().filter(|booking| booking.counts() && booking.start > now && booking.visitor.email == visitor.email);
        if ahead.count() >= MOST_AHEAD {
            return Err(Error::TooMany);
        }
        // Only what really takes time counts, or strangers could close the page for everyone.
        self.counter.pages.take(visit.workspace_id())?;
        let status = if offer.confirm { Status::Pending } else { Status::Accepted };
        let mut booking = Booking {
            id: Uuid::new_v4(),
            offer_id: Some(offer.id),
            title: offer.title.clone(),
            visitor,
            status,
            reason: Text::default(),
            start: request.start,
            end: request.start + TimeDelta::minutes(offer.minutes.into()),
            event_id: None,
            undelivered: false,
            answer: None,
            said: Text::default(),
        };
        let event = if offer.confirm { None } else { Some(ledger.event_for(offer, &booking)?) };
        booking.event_id = event.as_ref().map(|event| event.id);
        self.store.enter(visit, Entry { booking: &booking, key: Some(&request.key), event: event.as_ref(), gone: None, by_guest: true }).await?;
        drop(turn);
        ledger.events.extend(event);
        self.spread(visit).await;
        Ok(ledger.ticket(&booking, self.mails))
    }

    async fn guest_cancels(&self, visit: Visit, id: Uuid, why: Text) -> Result<(Ledger, Booking), Error> {
        self.rebook(visit, id, true, |_, booking| {
            if !booking.is_ahead(Utc::now()) {
                return Err(Error::Stale);
            }
            Ok((Booking { status: Status::Cancelled, reason: why.clone(), ..booking.clone() }, None))
        })
        .await
    }

    /// After they said no in their own calendar.
    pub(crate) async fn cancel_for_guest(&self, visit: Visit, id: Uuid, why: Text) -> Result<(), Error> {
        self.guest_cancels(visit, id, reason(why)?).await.map(drop)
    }

    /// What someone with the secret of a booking may do with it.
    pub async fn wish(&self, from: &str, key: &str, wish: Wish) -> Result<Reply, Error> {
        self.counter.looks.take(from.to_owned())?;
        if !is_key(key) {
            return Err(Error::NotFound);
        }
        let (visit, id) = self.store.visit_with(key).await?.ok_or(Error::NotFound)?;
        let own = |ledger: &Ledger, booking: &Booking| ledger.open().find(|offer| Some(offer.id) == booking.offer_id).cloned().ok_or(Error::NotFound);
        let done = match wish {
            Wish::Show | Wish::Slots { .. } => {
                let now = Utc::now();
                let ledger = self.store.ledger(visit, now, matches!(wish, Wish::Slots { .. })).await?;
                let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
                if let Wish::Slots { from, to } = wish {
                    let slots = ledger.free(&own(&ledger, &booking)?, Some(&booking), now, Range { from, to }.checked()?)?;
                    return Ok(Reply::Slots { slots });
                }
                (ledger, booking)
            }
            Wish::Move { start } => {
                self.counter.tries.take(from.to_owned())?;
                self.rebook(visit, id, true, |ledger, booking| {
                    let (now, offer) = (Utc::now(), own(ledger, booking)?);
                    if !booking.is_ahead(now) || !ledger.is_free(&offer, Some(booking), now, start)? {
                        return Err(Error::Stale);
                    }
                    let mut next = Booking { start, end: start + TimeDelta::minutes(offer.minutes.into()), ..booking.clone() };
                    // The user agreed to another time.
                    if offer.confirm {
                        next.status = Status::Pending;
                        next.event_id = None;
                        return Ok((next, None));
                    }
                    let event = match ledger.event_of(booking) {
                        Some(event) => {
                            let tz = if let When::Timed { tz, .. } = &event.details.when { tz.as_str() } else { "UTC" };
                            let details = Details { when: when(&next, tz)?, ..event.details.clone() };
                            // A date of a series cannot be meant.
                            Event { details, rule: None, exceptions: vec![], ..event.clone() }
                        }
                        None => ledger.event_for(&offer, &next)?,
                    };
                    next.event_id = Some(event.id);
                    next.status = Status::Accepted;
                    Ok((next, Some(event)))
                })
                .await?
            }
            Wish::Cancel { reason: why } => {
                self.guest_cancels(visit, id, reason(why)?).await?
            }
        };
        Ok(Reply::Ticket(Box::new(done.0.ticket(&done.1, self.mails))))
    }
}

/// What a new page starts with.
pub fn first_schedule(tz: &str, name: &Text) -> Schedule {
    let mut weekly: [Vec<Hours>; 7] = Default::default();
    weekly[..5].fill(vec![WORKDAY]);
    Schedule { id: Uuid::new_v4(), name: name.clone(), tz: tz.to_owned(), weekly, days: Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hour_that_comes_twice_stays_the_right_one() {
        let visitor = Visitor { name: "Gast".into(), email: "gast@example.com".into(), notes: "".into(), tz: "UTC".into(), lang: Default::default() };
        for hour in 22..28 {
            let start = "2026-10-24T00:00:00Z".parse::<DateTime<Utc>>().unwrap() + TimeDelta::hours(hour);
            let booking = Booking {
                id: Uuid::nil(), offer_id: None, title: "".into(), visitor: visitor.clone(), status: Status::Accepted, reason: "".into(), start, end: start + TimeDelta::hours(1), event_id: None, undelivered: false, answer: None, said: "".into(),
            };
            assert_eq!(domain::moments(&when(&booking, "Europe/Berlin").unwrap()), Some((booking.start, booking.end)), "{hour}");
        }
    }

    #[test]
    fn links_are_not_shown_to_everyone() {
        assert!(["https://a", "zoom.us/j/123?pwd=x", "meet.google.com/abc"].into_iter().all(is_link));
        assert!(!["Raum 3/4", "Hauptstr.", "3/4"].into_iter().flat_map(str::split_whitespace).any(is_link));
    }
}
