//! Others book time with a user. They learn when the user is free and nothing else.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Agreed, Answer, Answered, Ask, Call, Choices, Companion, Details, Event, Hours, Lang, Offer, Place, PlaceKind, Question, Schedule, Text, Visitor, When, is_link, slots_among, taken, taken_at, valid_slug};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

use crate::attempts::Attempts;
use crate::brand::Brand;
use crate::turns::{Face, Standing};
use crate::together::{Step, Swap, by_for};
use crate::travel::{Spot, Stop, Ways, drive, locate};
use crate::{Access, Error, Identity, Service, Store, Versioned, sync::Provider};

/// The most a visitor can ask for at once.
const LONGEST_LOOK: TimeDelta = TimeDelta::days(45);
/// Bookings one address can have ahead of it with one user.
pub(crate) const MOST_AHEAD: usize = 10;
const WORKDAY: Hours = [9 * 60, 17 * 60];

/// Stands for someone from outside who named a page or holds the secret of a booking. It opens nothing but `BookingStore`,
/// so no calendar can be read with it.
#[derive(Debug, Clone, Copy)]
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
    pub(crate) fn access(&self) -> Access {
        self.0
    }
}

/// Where the address of a page leads.
#[derive(Clone, Copy)]
pub enum Door {
    Person(Visit),
    Team(Uuid),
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
    /// What was agreed on. Once there is an event, its location counts.
    pub place: Text,
    pub place_by_guest: bool,
    /// Instead of a place, until the event has the link.
    pub call: Option<Call>,
    pub answers: Vec<Answered>,
    /// What is known of those the visitor brings and who were written to.
    pub companions: Vec<Reached>,
    /// The team it was booked with. Then the offer is one of theirs.
    pub team_id: Option<Uuid>,
    /// What the team called the user when they got it.
    #[serde(skip)]
    pub host_name: Text,
    /// Someone else of the team has it now, and this is only a note.
    pub passed_to: Text,
    /// Someone else of the team leads this appointment and has the booking of the guest. This one follows it.
    pub lead_id: Option<Uuid>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Reached {
    pub email: Text,
    pub undelivered: bool,
    pub answer: Option<Answer>,
}
/// Someone who is there next to whoever leads, with the booking they have for it.
#[derive(Debug, Clone)]
pub struct Fellow {
    pub id: Uuid,
    pub visit: Visit,
    pub name: Text,
}
impl Status {
    pub(crate) fn counts(self) -> bool {
        matches!(self, Self::Pending | Self::Accepted)
    }
}
impl Booking {
    pub(crate) fn new(offer: &Offer, visitor: Visitor, agreed: Agreed, start: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::new_v4(),
            offer_id: Some(offer.id),
            title: offer.title.clone(),
            visitor,
            status: if offer.confirm { Status::Pending } else { Status::Accepted },
            reason: Text::default(),
            start,
            end: start + TimeDelta::minutes(agreed.minutes.into()),
            event_id: None,
            undelivered: false,
            answer: None,
            said: Text::default(),
            place: agreed.location,
            place_by_guest: agreed.by_guest,
            call: agreed.call,
            answers: agreed.answers,
            companions: vec![],
            team_id: None,
            host_name: Text::default(),
            passed_to: Text::default(),
            lead_id: None,
        }
    }
    /// Stays when it moves. The user can have stretched the event over days, and then the offer counts.
    pub(crate) fn minutes(&self, offer: &Offer) -> u16 {
        u16::try_from((self.end - self.start).num_minutes()).ok().filter(|minutes| (5..=24 * 60).contains(minutes)).unwrap_or(offer.minutes)
    }
    pub(crate) fn counts(&self) -> bool {
        self.status.counts()
    }
    pub(crate) fn is_ahead(&self, now: DateTime<Utc>) -> bool {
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
    /// Whether this server has teams.
    pub teams: bool,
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
    /// What the user lets their teams use.
    pub seats: Vec<Standing>,
    /// The offers of these teams, as they are with this user.
    pub shared: Vec<Offer>,
    /// Offers of the user that take no new bookings without a plan. Those made before can still change.
    pub paused: HashSet<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    /// `tz` and the name `hours` are for the first schedule, which a new page gets.
    SavePage { page: Page, tz: String, hours: Text },
    SaveSchedule { schedule: Schedule },
    DeleteSchedule { id: Uuid },
    SaveOffer {
        offer: Offer,
        /// What was changed. Fails with `Refused` when someone else changed it since.
        #[serde(default)]
        was: Option<Box<Offer>>,
    },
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
    /// Without the links, which only those get who booked.
    places: Vec<Place>,
    minutes: u16,
    lengths: Vec<u16>,
    confirm: bool,
    notes: Ask,
    questions: Vec<Question>,
    companions: u8,
    /// The times depend on the place, so it has to be asked for first.
    travel: bool,
}
impl Shown {
    pub(crate) fn new(offer: &Offer) -> Self {
        let show = |place: &Place| {
            let link = place.kind == PlaceKind::Online || place.text.expose().split_whitespace().any(is_link);
            if link { Place { id: place.id, kind: PlaceKind::Online, text: Text::default() } } else { place.clone() }
        };
        Self {
            slug: offer.slug.clone(),
            title: offer.title.clone(),
            description: offer.description.clone(),
            places: offer.places.iter().map(show).collect(),
            minutes: offer.minutes,
            lengths: offer.lengths.clone(),
            confirm: offer.confirm,
            notes: offer.notes,
            questions: offer.questions.clone(),
            companions: offer.companions,
            travel: offer.travel.is_some(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Welcome {
    pub(crate) name: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) brand: Option<Brand>,
    pub(crate) offers: Vec<Shown>,
}

#[derive(Debug, Serialize)]
pub struct Free {
    pub(crate) name: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) brand: Option<Brand>,
    pub(crate) offer: Shown,
    pub(crate) slots: Vec<DateTime<Utc>>,
    /// Whether whoever books gets a mail.
    pub(crate) mail: bool,
    pub(crate) reach: Reach,
    /// Nobody of the team can be booked right now, whatever the time.
    pub(crate) nobody: bool,
    /// Where it says what happens to what they fill in, by language.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) privacy: BTreeMap<String, String>,
}

/// What the place means for the times.
/// The first of several counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    Fine,
    /// The times are only good once there is a place.
    Unasked,
    /// Nobody knows where the address is, so there are no times.
    Unknown,
    /// Too long a way from where the user usually sets out.
    Far,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Range {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    /// For another length than the usual one.
    #[serde(default)]
    pub minutes: Option<u16>,
    /// What was picked of the places, and the address when the visitor says where.
    #[serde(default)]
    pub place: Option<Uuid>,
    #[serde(default)]
    pub detail: Text,
}
impl Range {
    pub(crate) fn checked(&self) -> Result<(DateTime<Utc>, DateTime<Utc>), Error> {
        if self.from < self.to && self.to - self.from <= LONGEST_LOOK { Ok((self.from, self.to)) } else { Err(Error::Invalid) }
    }
}

/// An offer that is not saved yet.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sketch {
    pub offer: Offer,
    pub range: Range,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// A secret the visitor made up. Without the answer they can ask again and still get only one booking.
    pub key: String,
    pub start: DateTime<Utc>,
    pub visitor: Visitor,
    #[serde(default)]
    pub choices: Choices,
}

/// What someone sees of their own booking.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    id: Uuid,
    /// The user, or the team.
    host: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    brand: Option<Brand>,
    /// Who of the team it is with.
    #[serde(skip_serializing_if = "Option::is_none")]
    with: Option<Text>,
    title: Text,
    location: Text,
    place_by_guest: bool,
    /// Its link is still to come.
    call: Option<Call>,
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
    /// How many others they may bring.
    companions: u8,
    mail: bool,
    /// What the user wants to say to whoever booked, and where to lead them.
    thanks: Text,
    redirect: Text,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Wish {
    Show,
    Slots { from: DateTime<Utc>, to: DateTime<Utc> },
    Move { start: DateTime<Utc> },
    Cancel { #[serde(default)] reason: Text },
    /// Who else comes along from now on.
    Bring { companions: Vec<Companion> },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Reply {
    Ticket(Box<Ticket>),
    Slots { slots: Vec<DateTime<Utc>> },
}

/// Who changed a booking. The user has to hear of what others did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Guest,
    Host,
    /// Someone else of the team.
    Team,
}

/// How a booking and its event change together.
pub struct Entry<'a> {
    pub booking: &'a Booking,
    /// Of a new booking: the secret, of which only the hash may be stored.
    pub key: Option<&'a str>,
    pub event: Option<&'a Event>,
    pub gone: Option<Versioned>,
    pub by: By,
}

pub trait BookingStore: Send + Sync + 'static {
    fn booking_setup(&self, access: Access) -> impl Future<Output = Result<Setup, Error>> + Send;
    /// Only the commands about the setup. Fails with `Stale` when an address is taken, and with `Invalid` for a schedule in use.
    fn set_up(&self, access: Access, command: Command) -> impl Future<Output = Result<(), Error>> + Send;
    fn visit(&self, handle: &str) -> impl Future<Output = Result<Option<Door>, Error>> + Send;
    fn visit_with(&self, key: &str) -> impl Future<Output = Result<Option<(Visit, Uuid)>, Error>> + Send;
    fn ledger(&self, visit: Visit, now: DateTime<Utc>, all: bool) -> impl Future<Output = Result<Ledger, Error>> + Send;
    fn booking(&self, visit: Visit, id: Uuid) -> impl Future<Output = Result<Option<Booking>, Error>> + Send;
    /// All of them completely or not at all.
    fn enter(&self, entries: &[(Visit, Entry<'_>)]) -> impl Future<Output = Result<(), Error>> + Send;
    /// Who else is at the appointment of a booking, in the order they came to it.
    fn party(&self, lead: Uuid) -> impl Future<Output = Result<Vec<Fellow>, Error>> + Send;
}

/// Limits for people without an account.
pub(crate) struct Counter {
    pub(crate) looks: Attempts<String>,
    pub(crate) spots: Attempts<String>,
    pub(crate) tries: Attempts<String>,
    pub(crate) pages: Attempts<Uuid>,
    /// Changes of those a guest brings and everyone new among them, by booking. Each of them means a mail.
    pub(crate) brought: Attempts<Uuid>,
    /// One is held while someone books, so nobody else gets the same time. Few users share one.
    /// Enough as long as one server does all the writing.
    turns: [Mutex<()>; 64],
    /// One is held while a mail about a booking is on its way or while it goes to someone else, so what was told stays right.
    letters: [Mutex<()>; 64],
}
impl Counter {
    /// Take it after the turns, never before.
    pub(crate) fn letter(&self, booking: Uuid) -> &Mutex<()> {
        &self.letters[self.place(booking)]
    }
    pub(crate) fn turn(&self, workspace: Uuid) -> &Mutex<()> {
        &self.turns[self.place(workspace)]
    }
    fn place(&self, workspace: Uuid) -> usize {
        usize::from(workspace.as_bytes()[15]) % self.turns.len()
    }
    /// Those of several at once. Everyone takes them in the same order, so nobody waits forever.
    pub(crate) async fn all_turns(&self, workspaces: impl Iterator<Item = Uuid>) -> Vec<MutexGuard<'_, ()>> {
        let places: BTreeSet<usize> = workspaces.map(|workspace| self.place(workspace)).collect();
        let mut held = vec![];
        for place in places {
            held.push(self.turns[place].lock().await);
        }
        held
    }
}
impl Default for Counter {
    fn default() -> Self {
        Self { looks: Attempts::new(300), spots: Attempts::new(60), tries: Attempts::new(15), pages: Attempts::new(60), brought: Attempts::within(Duration::from_secs(24 * 3600), 30), turns: std::array::from_fn(|_| Mutex::default()), letters: std::array::from_fn(|_| Mutex::default()) }
    }
}

impl Ledger {
    fn open(&self) -> impl Iterator<Item = &Offer> {
        self.offers.iter().filter(|offer| offer.active && offer.calendar_id.is_some())
    }
    fn offer(&self, slug: &str) -> Result<&Offer, Error> {
        self.open().find(|offer| offer.slug == slug).ok_or(Error::NotFound)
    }

    /// What was booked, also with a team.
    pub(crate) fn offer_of(&self, booking: &Booking) -> Option<&Offer> {
        self.offers.iter().chain(&self.shared).find(|offer| Some(offer.id) == booking.offer_id)
    }
    fn open_offer_of(&self, booking: &Booking) -> Option<&Offer> {
        self.offer_of(booking).filter(|offer| offer.active && offer.calendar_id.is_some())
    }
    /// The offer for someone who is there next to whoever leads. Their calendar needs no link of its own.
    pub(crate) fn offer_beside(&self, booking: &Booking) -> Option<Offer> {
        let seat = self.seats.iter().find(|seat| Some(seat.face.team) == booking.team_id)?;
        self.offer_of(booking).map(|offer| Offer { calendar_id: seat.calendar_id.filter(|_| !seat.signed_out), ..offer.clone() })
    }
    fn face_of(&self, booking: &Booking) -> Option<&Face> {
        self.seats.iter().map(|seat| &seat.face).find(|face| Some(face.team) == booking.team_id)
    }

    fn schedule_of(&self, offer: &Offer) -> Result<&Schedule, Error> {
        self.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).ok_or(Error::NotFound)
    }
    /// Where the user sets out from, when the way counts for the offer.
    fn home_of(&self, offer: &Offer) -> Option<Spot> {
        offer.travel.and_then(|_| locate(&self.schedule_of(offer).ok()?.home, None))
    }

    /// Where it would take place, as far as the way there counts.
    pub(crate) fn reach(&self, offer: &Offer, place: Option<Uuid>, detail: &Text) -> Result<(Reach, Option<Spot>), Error> {
        let (Some(travel), Some(home)) = (offer.travel, self.home_of(offer)) else { return Ok((Reach::Fine, None)) };
        let picked = match place {
            // It may be gone since the page was opened.
            Some(id) => Some(offer.places.iter().find(|place| place.id == id).ok_or(Error::Invalid)?),
            None if offer.places.len() == 1 => offer.places.first(),
            None if offer.places.is_empty() => return Ok((Reach::Fine, None)),
            None => None,
        };
        let there = match picked.map(|place| (place.kind, &place.text)) {
            None => return Ok((Reach::Unasked, None)),
            Some((PlaceKind::Online | PlaceKind::Meet | PlaceKind::Teams | PlaceKind::Phone, _)) => return Ok((Reach::Fine, None)),
            Some((PlaceKind::Address, text)) => locate(text, Some(&home)),
            Some((PlaceKind::Guest, _)) if detail.expose().trim().is_empty() => return Ok((Reach::Unasked, None)),
            Some((PlaceKind::Guest, _)) => locate(detail, Some(&home)).map(Spot::vague),
        };
        Ok(match there {
            None => (Reach::Unknown, None),
            Some(spot) if drive(&home, &spot) > TimeDelta::minutes(travel.most.into()) => (Reach::Far, Some(spot)),
            Some(spot) => (Reach::Fine, Some(spot)),
        })
    }

    /// The time the booking takes with the breaks around it.
    fn with_breaks(&self, booking: &Booking) -> (DateTime<Utc>, DateTime<Utc>) {
        let own = self.offer_of(booking);
        let pad = |minutes: fn(&Offer) -> u16| TimeDelta::minutes(own.map_or(0, minutes).into());
        (booking.start - pad(|offer| offer.before), booking.end + pad(|offer| offer.after))
    }

    /// Where the booking takes place now. The user can have changed that in the event.
    pub(crate) fn spot_of(&self, booking: &Booking, offer: &Offer) -> Option<Spot> {
        let home = self.home_of(offer)?;
        locate(self.event_of(booking).map_or(&booking.place, |event| &event.details.location), Some(&home))
    }

    /// The times at which the user gets there and on to what comes next. `there` is where the way leads, if it counts.
    fn reachable(&self, offer: &Offer, minutes: u16, there: Option<&Spot>, except: Option<&Booking>, now: DateTime<Utc>, (from, to): (DateTime<Utc>, DateTime<Utc>), mut slots: Vec<DateTime<Utc>>) -> Vec<DateTime<Utc>> {
        let others = || self.bookings.iter().filter(|booking| booking.counts() && Some(booking.id) != except.map(|booking| booking.id));
        let trip = |booking: &Booking| self.offer_of(booking).and_then(|offer| self.spot_of(booking, offer));
        let Ok(schedule) = self.schedule_of(offer) else { return slots };
        // An offer that takes place at the desk still has to wait until the user is back from another one.
        let home = locate(&schedule.home, None).or_else(|| self.offers.iter().chain(&self.shared).find_map(|offer| self.home_of(offer)));
        let Some(home) = home.filter(|_| there.is_some() || others().any(|booking| trip(booking).is_some())) else { return slots };
        let mut stops: Vec<Stop> = others().map(|booking| {
            let own = trip(booking);
            let spot = own.clone().or_else(|| locate(self.event_of(booking).map_or(&booking.place, |event| &event.details.location), Some(&home)));
            let (start, end) = self.with_breaks(booking);
            Stop { start, end, trip: own.is_some(), spot }
        }).collect();
        let around = TimeDelta::days(2);
        for event in self.events.iter().filter(|event| Some(event.id) != except.and_then(|booking| booking.event_id)) {
            // The date that was booked is there already. The user may have added more to it.
            let booked = others().find(|booking| booking.event_id == Some(event.id)).map(|booking| (booking.start, booking.end));
            let dates = taken_at(event, &schedule.tz, from - around, to + around).unwrap_or_default();
            stops.extend(dates.into_iter().filter(|(times, _)| Some(*times) != booked).map(|((start, end), location)| Stop { start, end, spot: locate(&location, Some(&home)), trip: false }));
        }
        let day = |at: DateTime<Utc>| domain::wall_clock(at, &schedule.tz).0.date();
        let ways = Ways { home: &home, stops: &stops, same_day: &|a, b| day(a) == day(b), now };
        let most = offer.travel.map_or(TimeDelta::zero(), |travel| TimeDelta::minutes(travel.most.into()));
        let pad = |minutes: u16| TimeDelta::minutes(minutes.into());
        slots.retain(|start| ways.reaches(there.map(|spot| (spot, most)), *start - pad(offer.before), *start + pad(minutes) + pad(offer.after)));
        slots
    }

    /// `there` is where the way leads, if it counts. `except` is a booking that moves, so its own time counts as free.
    pub(crate) fn free(&self, offer: &Offer, minutes: u16, there: Option<&Spot>, except: Option<&Booking>, now: DateTime<Utc>, range: (DateTime<Utc>, DateTime<Utc>)) -> Result<Vec<DateTime<Utc>>, Error> {
        self.free_among(offer, minutes, there, except, now, range, None)
    }

    /// The same, or which of the times `among` these.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn free_among(&self, offer: &Offer, minutes: u16, there: Option<&Spot>, except: Option<&Booking>, now: DateTime<Utc>, range: (DateTime<Utc>, DateTime<Utc>), among: Option<&[DateTime<Utc>]>) -> Result<Vec<DateTime<Utc>>, Error> {
        let offer = &Offer { minutes, lengths: vec![], ..offer.clone() };
        // Someone can name any year, and series would be followed until then.
        let range = (range.0.max(now - TimeDelta::days(1)), range.1.min(now + TimeDelta::days(i64::from(offer.ahead) + 2)));
        if range.0 >= range.1 {
            return Ok(vec![]);
        }
        let schedule = self.schedule_of(offer)?;
        let around = TimeDelta::days(2);
        let mut busy = vec![];
        for event in self.events.iter().filter(|event| Some(event.id) != except.and_then(|booking| booking.event_id)) {
            // An event nobody can read must not stop everything.
            busy.extend(taken(event, &schedule.tz, range.0 - around, range.1 + around).unwrap_or_default());
        }
        let mut booked = vec![];
        for booking in self.bookings.iter().filter(|booking| booking.counts() && Some(booking.id) != except.map(|booking| booking.id)) {
            busy.push(self.with_breaks(booking));
            if booking.offer_id == Some(offer.id) {
                booked.push(booking.start);
            }
        }
        let found = slots_among(offer, schedule, &busy, &booked, now, range, among).map_err(|_| Error::Invalid)?;
        Ok(self.reachable(offer, minutes, there, except, now, range, found))
    }

    pub(crate) fn is_free(&self, offer: &Offer, minutes: u16, there: Option<&Spot>, except: Option<&Booking>, now: DateTime<Utc>, start: DateTime<Utc>) -> Result<bool, Error> {
        let Some(end) = start.checked_add_signed(TimeDelta::minutes(1)) else { return Ok(false) };
        Ok(self.free(offer, minutes, there, except, now, (start, end))?.contains(&start))
    }

    pub(crate) fn event_for(&self, offer: &Offer, booking: &Booking) -> Result<Event, Error> {
        let tz = self.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).map_or("UTC", |schedule| schedule.tz.as_str());
        let visitor = &booking.visitor;
        let answers: Vec<String> = booking.answers.iter().map(|one| format!("{}: {}", one.question.expose(), one.answer.expose())).collect();
        let companions = lines_of(&visitor.companions);
        let lines = [visitor.name.expose(), visitor.email.expose()].into_iter().chain(companions.iter().map(String::as_str)).chain([visitor.notes.expose()]).chain(answers.iter().map(String::as_str));
        let notes = harmless(lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"));
        let title = if offer.event_title.expose().trim().is_empty() { "{offer}: {name}" } else { offer.event_title.expose().trim() };
        let details = Details {
            title: title.replace("{offer}", offer.title.expose()).replace("{name}", visitor.name.expose()).as_str().into(),
            location: booking.place.clone(),
            notes: notes.as_str().into(),
            reminders: vec![10],
            color: None,
            free: false,
            private: false,
            guests: vec![],
            answer: None,
            when: when(booking, tz)?,
        };
        let event = Event { id: Uuid::new_v4(), calendar_id: offer.calendar_id.ok_or(Error::NotFound)?, details, rule: None, exceptions: vec![], task: None, locked: None, organizer: None, call: booking.call, version: 0 };
        domain::validate(&event).map_err(|_| Error::Invalid)?;
        Ok(event)
    }

    pub(crate) fn event_of(&self, booking: &Booking) -> Option<&Event> {
        self.events.iter().find(|event| Some(event.id) == booking.event_id)
    }

    pub(crate) fn ticket(&self, booking: &Booking, mail: bool) -> Ticket {
        let offer = self.open_offer_of(booking);
        let face = self.face_of(booking);
        // Also when the team is gone. The page of the user is none of the visitor's business.
        let of_team = !booking.host_name.expose().is_empty();
        let location = match booking.status {
            Status::Accepted => self.event_of(booking).map(|event| event.details.location.clone()),
            // Not a link before the user agreed.
            Status::Pending => Some(booking.place.clone()).filter(|place| booking.place_by_guest || !place.expose().split_whitespace().any(is_link)),
            _ => None,
        };
        let words = |words: fn(&Offer) -> &Text| offer.filter(|_| booking.counts()).map(words).cloned().unwrap_or_default();
        Ticket {
            id: booking.id,
            host: face.map_or(if of_team { &booking.host_name } else { &self.page.name }, |face| &face.name).clone(),
            brand: None,
            with: face.map(|face| face.person.clone()),
            title: booking.title.clone(),
            location: location.unwrap_or_default(),
            place_by_guest: booking.place_by_guest,
            call: match booking.status {
                Status::Accepted => self.event_of(booking).and_then(|event| event.call),
                Status::Pending => booking.call,
                _ => None,
            },
            start: booking.start,
            end: booking.end,
            status: booking.status,
            reason: booking.reason.clone(),
            visitor: booking.visitor.clone(),
            handle: face.map_or(if of_team { "" } else { &self.page.handle }, |face| &face.handle).to_owned(),
            confirm: offer.is_some_and(|offer| offer.confirm),
            companions: offer.map_or(0, |offer| offer.companions),
            // Nothing to book again there.
            slug: offer.filter(|offer| !self.paused.contains(&offer.id)).map(|offer| offer.slug.clone()),
            mail: mail && !booking.undelivered,
            thanks: words(|offer| &offer.thanks),
            redirect: words(|offer| &offer.redirect),
        }
    }
}

/// What the visitor chose, when it is enough to book.
pub(crate) fn agree(offer: &Offer, choices: &Choices, visitor: &mut Visitor) -> Result<Agreed, Error> {
    let mut agreed = offer.agree(choices).map_err(|_| Error::Invalid)?;
    if agreed.companions.iter().any(|one| one.email == visitor.email) {
        return Err(Error::Invalid);
    }
    // Whatever stood there before was not agreed to.
    visitor.companions = std::mem::take(&mut agreed.companions);
    match offer.notes {
        Ask::Required if visitor.notes.expose().is_empty() => return Err(Error::Invalid),
        Ask::No => visitor.notes = Text::default(),
        _ => {}
    }
    Ok(agreed)
}

pub(crate) fn when(booking: &Booking, tz: &str) -> Result<When, Error> {
    let local = |at: DateTime<Utc>| domain::convert(&at.format("%Y-%m-%dT%H:%M").to_string(), "UTC", tz).map_err(|_| Error::Invalid);
    let when = When::timed(&local(booking.start)?, &local(booking.end)?, tz);
    // In the hour that comes twice in autumn, local time can mean another moment.
    match when.ok().filter(|when| domain::moments(when) == Some((booking.start, booking.end))) {
        Some(when) => Ok(when),
        None if tz != "UTC" => self::when(booking, "UTC"),
        None => Err(Error::Invalid),
    }
}

fn lines_of(companions: &[Companion]) -> Vec<String> {
    companions.iter().map(|one| format!("{}, {}", one.name.expose(), one.email.expose())).collect()
}

/// The notes of an event with others than those the `visitor` brought until now. Whatever else stands there stays.
pub(crate) fn with_companions(notes: &Text, visitor: &Visitor, companions: &[Companion]) -> Text {
    let mut lines: Vec<String> = notes.expose().lines().map(str::to_owned).collect();
    let mut place = None;
    for old in lines_of(&visitor.companions) {
        if let Some(at) = lines.iter().position(|line| *line == old || *line == harmless(old.clone())) {
            lines.remove(at);
            place = place.or(Some(at));
        }
    }
    let place = place.or_else(|| lines.iter().position(|line| line == visitor.email.expose()).map(|at| at + 1)).unwrap_or(lines.len());
    // Only what a stranger wrote now. A link of the user stays one.
    lines.splice(place..place, lines_of(companions).into_iter().map(harmless));
    lines.join("\n").as_str().into()
}

/// Otherwise the app would offer to join a call that a stranger wants the user in.
fn harmless(mut notes: String) -> String {
    while domain::meeting(&Text::default(), &notes.as_str().into()).is_some() {
        let Some(at) = notes.to_ascii_lowercase().find("https://") else { break };
        notes.replace_range(at..at + "https://".len(), "");
    }
    notes
}

pub(crate) fn is_key(key: &str) -> bool {
    (43..=100).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// Long enough for an explanation.
pub(crate) fn reason(text: Text) -> Result<Text, Error> {
    if text.expose().chars().count() <= 1000 && !text.expose().contains('\0') { Ok(text.expose().trim().into()) } else { Err(Error::Invalid) }
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub async fn booking_setup(&self, token: &str, workspace_id: Uuid) -> Result<Setup, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.setup(access).await
    }

    async fn setup(&self, access: Access) -> Result<Setup, Error> {
        Ok(Setup { mail: self.mails, teams: self.teams, ..self.store.booking_setup(access).await? })
    }

    pub async fn manage_booking(&self, token: &str, workspace_id: Uuid, command: Command) -> Result<Setup, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let fine = match &command {
            Command::SavePage { page, tz, hours } => {
                let name = page.name.expose().trim().chars().count();
                (3..=40).contains(&page.handle.len()) && valid_slug(&page.handle) && (1..=100).contains(&name) && page.ignored.len() <= 200 && first_schedule(tz, hours).validate().is_ok()
            }
            Command::SaveSchedule { schedule } => schedule.validate().is_ok(),
            Command::SaveOffer { offer, .. } => offer.validate().is_ok(),
            _ => true,
        };
        if !fine {
            return Err(Error::Invalid);
        }
        match command {
            Command::Accept { id } => self.decide(Visit(access), id, Status::Accepted, Text::default(), By::Host, access.user_id).await?,
            Command::Decline { id, reason: why } => self.decide(Visit(access), id, Status::Declined, reason(why)?, By::Host, access.user_id).await?,
            Command::Cancel { id, reason: why } => self.decide(Visit(access), id, Status::Cancelled, reason(why)?, By::Host, access.user_id).await?,
            setup => {
                let _turn = self.counter.turn(workspace_id).lock().await;
                if let Command::SaveOffer { offer, .. } = &setup {
                    self.may_offer(access, offer).await?;
                }
                if !self.ways_known(access, &setup).await? {
                    return Err(Error::Invalid);
                }
                self.store.set_up(access, setup).await?;
            }
        }
        self.tell(workspace_id);
        self.setup(access).await
    }

    /// Without knowing the places, all times would seem reachable, or none.
    async fn ways_known(&self, access: Access, command: &Command) -> Result<bool, Error> {
        let known = |home: &Text, offer: &Offer| {
            locate(home, None).is_some_and(|home| offer.places.iter().filter(|place| place.kind == PlaceKind::Address).all(|place| locate(&place.text, Some(&home)).is_some()))
        };
        Ok(match command {
            Command::SaveOffer { offer, .. } if offer.travel.is_some() => {
                let setup = self.store.booking_setup(access).await?;
                setup.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).is_some_and(|schedule| known(&schedule.home, offer))
            }
            Command::SaveSchedule { schedule } => {
                let setup = self.store.booking_setup(access).await?;
                setup.offers.iter().filter(|offer| offer.schedule_id == schedule.id && offer.travel.is_some()).all(|offer| known(&schedule.home, offer))
            }
            _ => true,
        })
    }

    pub(crate) async fn decide(&self, visit: Visit, id: Uuid, status: Status, reason: Text, by: By, actor: Uuid) -> Result<(), Error> {
        self.rebook(visit, id, by, Some(actor), |ledger, booking| {
            // Whoever leads decides for all of them.
            if booking.lead_id.is_some() {
                return Err(Error::Refused);
            }
            let fits = if status == Status::Cancelled { booking.status == Status::Accepted && booking.end > Utc::now() } else { booking.status == Status::Pending };
            if !fits {
                return Err(Error::Stale);
            }
            if status == Status::Accepted {
                let offer = ledger.offer_of(booking).ok_or(Error::NotFound)?;
                let event = ledger.event_for(offer, booking)?;
                return Ok((Booking { status, event_id: Some(event.id), ..booking.clone() }, Some(event)));
            }
            Ok((Booking { status, reason: reason.clone(), ..booking.clone() }, None))
        })
        .await
        .map(drop)
    }

    /// Changes one booking and its event, also for everyone else who is there. Without an event afterwards the one from before goes.
    pub(crate) async fn rebook(&self, visit: Visit, id: Uuid, by: By, actor: Option<Uuid>, change: impl Fn(&Ledger, &Booking) -> Result<(Booking, Option<Event>), Error>) -> Result<(Ledger, Booking), Error> {
        let (turns, _) = self.hold(visit, id).await?;
        let (ledger, next, touched) = self.rebook_within(visit, id, by, actor, None, change).await?;
        drop(turns);
        self.spread_all(touched.into_iter()).await;
        Ok((ledger, next))
    }

    /// The same for a caller who keeps everyone else away. Says whose calendars changed.
    pub(crate) async fn rebook_within(
        &self,
        visit: Visit,
        id: Uuid,
        by: By,
        actor: Option<Uuid>,
        swap: Option<Swap<'_>>,
        change: impl Fn(&Ledger, &Booking) -> Result<(Booking, Option<Event>), Error>,
    ) -> Result<(Ledger, Booking, Vec<Visit>), Error> {
        for _ in 0..3 {
            let mut ledger = self.store.ledger(visit, Utc::now(), true).await?;
            let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
            // Whoever changed it has guests, details or more dates in it that must not get lost.
            if ledger.event_of(&booking).is_some_and(|event| event.locked.is_some() || event.rule.is_some()) {
                return Err(Error::Refused);
            }
            let (next, event) = change(&ledger, &booking)?;
            let gone = if event.is_none() { ledger.event_of(&booking).map(|event| Versioned { id: event.id, version: event.version }) } else { None };
            let mut fellows = self.store.party(id).await?;
            let mut others = vec![];
            if let Some(Swap { out, able, shared }) = &swap {
                if let Some(at) = fellows.iter().position(|fellow| fellow.id == *out) {
                    let left = fellows.swap_remove(at).visit;
                    let own = self.store.booking(left, *out).await?.ok_or(Error::Stale)?;
                    others.push(Step::leaving(left, &self.store.ledger(left, Utc::now(), false).await?, &own, able.name.clone(), by_for(by, actor, left.user_id())));
                    let offer = able.beside(shared).ok_or(Error::Stale)?;
                    let place = event.as_ref().map_or(&next.place, |event| &event.details.location).clone();
                    others.push(Step::joining(able, &offer, &Booking { place, ..next.clone() }, by_for(by, actor, able.host.id))?);
                }
            }
            others.extend(self.bring_along(&fellows, &next, event.as_ref(), by, actor).await?);
            let mut steps = vec![Step { visit, booking: next.clone(), key: None, event: event.clone(), gone, by }];
            steps.extend(others);
            match self.write(&steps).await {
                // A sync touched the event at this moment.
                Err(Error::Stale) => {}
                done => {
                    done?;
                    if let Some(event) = event {
                        ledger.events.retain(|other| other.id != event.id);
                        ledger.events.push(event);
                    }
                    return Ok((ledger, next, steps.iter().map(|step| step.visit).collect()));
                }
            }
        }
        // Not `Stale`: that would say the booking itself no longer allows it.
        Err(Error::Storage("a booking kept changing"))
    }

    /// After an event was written for someone from outside.
    pub(crate) async fn spread(&self, visit: Visit) {
        self.tell(visit.workspace_id());
        self.renew(visit.0).await;
        self.wake.notify_one();
        self.posting.notify_one();
    }

    pub(crate) async fn visit(&self, from: &str, handle: &str) -> Result<Door, Error> {
        self.counter.looks.take(from.to_owned())?;
        if !valid_slug(handle) {
            return Err(Error::NotFound);
        }
        self.store.visit(handle).await?.ok_or(Error::NotFound)
    }

    /// `from` tells people without an account apart, and is not kept.
    pub async fn welcome(&self, from: &str, handle: &str) -> Result<Welcome, Error> {
        let visit = match self.visit(from, handle).await? {
            Door::Person(visit) => visit,
            Door::Team(team) => return self.team_welcome(team).await,
        };
        let mut ledger = self.store.ledger(visit, Utc::now(), false).await?;
        self.pause(visit, &mut ledger).await?;
        Ok(Welcome { name: ledger.page.name.clone(), brand: self.shown_brand(Door::Person(visit)).await?, offers: ledger.open().filter(|offer| !ledger.paused.contains(&offer.id)).map(Shown::new).collect() })
    }

    pub async fn free(&self, from: &str, handle: &str, slug: &str, range: Range) -> Result<Free, Error> {
        let picked = range.minutes;
        let asked = range.clone();
        let (Range { place, detail, .. }, range) = (range.clone(), range.checked()?);
        if !detail.expose().trim().is_empty() {
            // Trying many addresses would tell where the user is.
            self.counter.spots.take(from.to_owned())?;
        }
        let now = Utc::now();
        let visit = match self.visit(from, handle).await? {
            Door::Person(visit) => visit,
            Door::Team(team) => return self.team_free(team, slug, &asked, now).await,
        };
        let mut ledger = self.store.ledger(visit, now, true).await?;
        self.pause(visit, &mut ledger).await?;
        let brand = self.shown_brand(Door::Person(visit)).await?;
        let offer = ledger.offer(slug)?;
        let minutes = offer.length(picked).map_err(|_| Error::Invalid)?;
        if ledger.paused.contains(&offer.id) {
            return Ok(Free { brand, ..self.nobody_there(ledger.page.name.clone(), offer) });
        }
        Ok(Free { brand, ..self.times(&ledger, offer, minutes, (place, &detail), now, range)? })
    }

    /// Why is none of the guest's business.
    pub(crate) fn nobody_there(&self, name: Text, offer: &Offer) -> Free {
        Free { name, brand: None, offer: Shown::new(offer), slots: vec![], mail: self.mails, reach: Reach::Fine, nobody: true, privacy: self.privacy.clone() }
    }

    fn times(&self, ledger: &Ledger, offer: &Offer, minutes: u16, (place, detail): (Option<Uuid>, &Text), now: DateTime<Utc>, range: (DateTime<Utc>, DateTime<Utc>)) -> Result<Free, Error> {
        let (reach, there) = ledger.reach(offer, place, detail)?;
        let slots = if reach == Reach::Unknown { vec![] } else { ledger.free(offer, minutes, there.as_ref(), None, now, range)? };
        // Someone close by on that day can still come.
        let reach = if reach == Reach::Far && !slots.is_empty() { Reach::Fine } else { reach };
        Ok(Free { name: ledger.page.name.clone(), brand: None, offer: Shown::new(offer), slots, mail: self.mails, reach, nobody: false, privacy: self.privacy.clone() })
    }

    /// What visitors would see of an offer that is not saved yet.
    pub async fn preview(&self, token: &str, workspace_id: Uuid, Sketch { offer, range }: Sketch) -> Result<Free, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let minutes = offer.length(range.minutes).map_err(|_| Error::Invalid)?;
        let (Range { place, detail, .. }, range) = (range.clone(), range.checked()?);
        offer.validate().map_err(|_| Error::Invalid)?;
        let offer = Offer { active: true, ..offer };
        let now = Utc::now();
        let mut ledger = self.store.ledger(Visit(access), now, true).await?;
        // Its breaks also count around what is booked already.
        for saved in ledger.offers.iter_mut().filter(|saved| saved.id == offer.id) {
            *saved = offer.clone();
        }
        self.times(&ledger, &offer, minutes, (place, &detail), now, range)
    }

    /// Fails with `Stale` when the time is no longer free. Asking again with the same key gives the same booking.
    pub async fn book(&self, from: &str, handle: &str, slug: &str, request: Request) -> Result<Ticket, Error> {
        if !is_key(&request.key) {
            return Err(Error::Invalid);
        }
        let mut visitor = request.visitor.checked().map_err(|_| Error::Invalid)?;
        let door = self.visit(from, handle).await?;
        self.counter.tries.take(from.to_owned())?;
        let visit = match door {
            Door::Person(visit) => visit,
            Door::Team(team) => return self.book_team(team, slug, &request.key, request.start, visitor, &request.choices).await,
        };
        let turn = self.counter.turn(visit.workspace_id()).lock().await;
        let now = Utc::now();
        let mut ledger = self.store.ledger(visit, now, true).await?;
        self.pause(visit, &mut ledger).await?;
        if let Some((same, id)) = self.store.visit_with(&request.key).await? {
            let booking = self.store.booking(same, id).await?.filter(|_| same.workspace_id() == visit.workspace_id());
            return self.ticket(visit, &ledger, &booking.ok_or(Error::Stale)?).await;
        }
        let offer = ledger.offer(slug)?;
        if ledger.paused.contains(&offer.id) {
            return Err(Error::Stale);
        }
        let agreed = agree(offer, &request.choices, &mut visitor)?;
        let (reach, there) = ledger.reach(offer, request.choices.place, &request.choices.detail)?;
        if matches!(reach, Reach::Unknown | Reach::Unasked) {
            return Err(Error::Invalid);
        }
        if !ledger.is_free(offer, agreed.minutes, there.as_ref(), None, now, request.start)? {
            return Err(Error::Stale);
        }
        let ahead: Vec<_> = ledger.bookings.iter().filter(|booking| booking.is_ahead(now) && booking.visitor.email == visitor.email).collect();
        let same = ahead.iter().filter(|booking| booking.offer_id == Some(offer.id)).count();
        if ahead.len() >= MOST_AHEAD || offer.per_guest.is_some_and(|most| same >= most.into()) {
            return Err(Error::Refused);
        }
        // Only what really takes time counts, or strangers could close the page for everyone.
        self.counter.pages.take(visit.workspace_id())?;
        let mut booking = Booking::new(offer, visitor, agreed, request.start);
        let event = if offer.confirm { None } else { Some(ledger.event_for(offer, &booking)?) };
        booking.event_id = event.as_ref().map(|event| event.id);
        self.store.enter(&[(visit, Entry { booking: &booking, key: Some(&request.key), event: event.as_ref(), gone: None, by: By::Guest })]).await?;
        drop(turn);
        ledger.events.extend(event);
        self.spread(visit).await;
        self.ticket(visit, &ledger, &booking).await
    }

    /// What the guest sees, with everyone who is there.
    pub(crate) async fn ticket(&self, visit: Visit, ledger: &Ledger, booking: &Booking) -> Result<Ticket, Error> {
        let mut ticket = ledger.ticket(booking, self.mails);
        if let Some(team) = booking.team_id
            && !self.is_team_open(team).await?
        {
            ticket.slug = None;
        }
        // Without the team it was booked with there is no page it belongs to.
        ticket.brand = match booking.team_id {
            Some(team) => self.shown_brand(Door::Team(team)).await?,
            None if booking.host_name.expose().is_empty() => self.shown_brand(Door::Person(visit)).await?,
            None => None,
        };
        if let Some(first) = ticket.with.take() {
            ticket.with = Some(self.names(booking.id, first).await?);
        }
        Ok(ticket)
    }

    async fn guest_moves(&self, visit: Visit, id: Uuid, start: DateTime<Utc>) -> Result<(Ledger, Booking), Error> {
        self.rebook(visit, id, By::Guest, None, |ledger, booking| moved(ledger, booking, start)).await
    }

    async fn guest_cancels(&self, visit: Visit, id: Uuid, why: Text) -> Result<(Ledger, Booking), Error> {
        self.rebook(visit, id, By::Guest, None, |_, booking| {
            if !booking.is_ahead(Utc::now()) {
                return Err(Error::Stale);
            }
            Ok((Booking { status: Status::Cancelled, reason: why.clone(), ..booking.clone() }, None))
        })
        .await
    }

    async fn guest_brings(&self, visit: Visit, id: Uuid, companions: &[Companion]) -> Result<(Ledger, Booking), Error> {
        let companions = Companion::all(companions).map_err(|_| Error::Invalid)?;
        let known = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?.visitor.companions;
        for _ in 0..=companions.iter().filter(|one| !known.iter().any(|before| before.email == one.email)).count() {
            self.counter.brought.take(id)?;
        }
        self.rebook(visit, id, By::Guest, None, |ledger, booking| {
            if !booking.is_ahead(Utc::now()) {
                return Err(Error::Stale);
            }
            let before = &booking.visitor.companions;
            // Someone can always stay at home, also when the user allows fewer by now.
            let fits = companions.len() <= ledger.open_offer_of(booking).map_or(0, |offer| offer.companions.into()) || companions.iter().all(|one| before.contains(one));
            if !fits || companions.iter().any(|one| one.email == booking.visitor.email) {
                return Err(Error::Invalid);
            }
            let event = ledger.event_of(booking).map(|event| {
                let details = Details { notes: with_companions(&event.details.notes, &booking.visitor, &companions), ..event.details.clone() };
                Event { details, ..event.clone() }
            });
            if let Some(event) = &event {
                domain::validate(event).map_err(|_| Error::Invalid)?;
            }
            let next = Booking { visitor: Visitor { companions: companions.clone(), ..booking.visitor.clone() }, ..booking.clone() };
            // Otherwise the user could not accept it later.
            if let (None, Some(offer)) = (&event, ledger.open_offer_of(booking)) {
                ledger.event_for(offer, &next)?;
            }
            Ok((next, event))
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
        let own = |ledger: &Ledger, booking: &Booking| ledger.open_offer_of(booking).cloned().ok_or(Error::NotFound);
        let team = match &wish {
            Wish::Slots { .. } | Wish::Move { .. } => self.store.booking(visit, id).await?.and_then(|booking| booking.team_id),
            _ => None,
        };
        let mut done = match wish {
            Wish::Slots { from, to } if team.is_some() => {
                let range = Range { from, to, ..Range::default() }.checked()?;
                return Ok(Reply::Slots { slots: self.team_slots(team.unwrap_or_default(), visit, id, range).await? });
            }
            Wish::Move { start } if team.is_some() => {
                self.counter.tries.take(from.to_owned())?;
                match self.team_move(team.unwrap_or_default(), visit, id, start, key).await? {
                    // Someone else has it now.
                    Some(done) => done,
                    None => self.guest_moves(visit, id, start).await?,
                }
            }
            Wish::Show | Wish::Slots { .. } => {
                let now = Utc::now();
                let ledger = self.store.ledger(visit, now, matches!(wish, Wish::Slots { .. })).await?;
                let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
                if let Wish::Slots { from, to } = wish {
                    let offer = own(&ledger, &booking)?;
                    let slots = ledger.free(&offer, booking.minutes(&offer), ledger.spot_of(&booking, &offer).as_ref(), Some(&booking), now, Range { from, to, ..Range::default() }.checked()?)?;
                    return Ok(Reply::Slots { slots });
                }
                (ledger, booking)
            }
            Wish::Move { start } => {
                self.counter.tries.take(from.to_owned())?;
                self.guest_moves(visit, id, start).await?
            }
            Wish::Bring { companions } => {
                self.counter.tries.take(from.to_owned())?;
                self.guest_brings(visit, id, &companions).await?
            }
            Wish::Cancel { reason: why } => {
                self.guest_cancels(visit, id, reason(why)?).await?
            }
        };
        if done.1.team_id.is_none() {
            self.pause(visit, &mut done.0).await?;
        }
        Ok(Reply::Ticket(Box::new(self.ticket(visit, &done.0, &done.1).await?)))
    }
}

/// The booking at another time a guest chose, and its event.
pub(crate) fn moved(ledger: &Ledger, booking: &Booking, start: DateTime<Utc>) -> Result<(Booking, Option<Event>), Error> {
    let (now, offer) = (Utc::now(), ledger.open_offer_of(booking).cloned().ok_or(Error::NotFound)?);
    let minutes = booking.minutes(&offer);
    if !booking.is_ahead(now) || !ledger.is_free(&offer, minutes, ledger.spot_of(booking, &offer).as_ref(), Some(booking), now, start)? {
        return Err(Error::Stale);
    }
    let mut next = Booking { start, end: start + TimeDelta::minutes(minutes.into()), ..booking.clone() };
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
}

/// What a new page starts with.
pub fn first_schedule(tz: &str, name: &Text) -> Schedule {
    let mut weekly: [Vec<Hours>; 7] = Default::default();
    weekly[..5].fill(vec![WORKDAY]);
    Schedule { id: Uuid::new_v4(), name: name.clone(), tz: tz.to_owned(), home: Text::default(), weekly, days: Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn others_who_come_along_replace_only_their_own_lines() {
        let one = |name: &str| Companion { name: name.into(), email: format!("{name}@example.com").as_str().into() };
        let visitor = |companions| Visitor { name: "Gast".into(), email: "gast@example.com".into(), notes: "".into(), tz: "UTC".into(), lang: Default::default(), companions };
        let notes = "Gast\ngast@example.com\nkim, kim@example.com\nbo, bo@example.com\nMein Vermerk";
        let change = |notes: &str, old: Vec<Companion>, new: &[Companion]| with_companions(&notes.into(), &visitor(old), new).expose().to_owned();
        assert_eq!(change(notes, vec![one("kim"), one("bo")], &[one("bo"), one("lu")]), "Gast\ngast@example.com\nbo, bo@example.com\nlu, lu@example.com\nMein Vermerk");
        assert_eq!(change("Gast\ngast@example.com\nMein Vermerk", vec![], &[one("lu")]), "Gast\ngast@example.com\nlu, lu@example.com\nMein Vermerk");
        assert_eq!(change("Neu geschrieben", vec![one("kim")], &[]), "Neu geschrieben");
        let link = "https://example.org/a\nhttps://zoom.us/j/123456789";
        assert_eq!(change(link, vec![], &[one("https://zoom.us/j/1 ")]), format!("{link}\nzoom.us/j/1 , zoom.us/j/1 @example.com"), "only the link of the stranger");
    }

    #[test]
    fn the_hour_that_comes_twice_stays_the_right_one() {
        let visitor = Visitor { name: "Gast".into(), email: "gast@example.com".into(), notes: "".into(), tz: "UTC".into(), lang: Default::default(), companions: vec![] };
        for hour in 22..28 {
            let start = "2026-10-24T00:00:00Z".parse::<DateTime<Utc>>().unwrap() + TimeDelta::hours(hour);
            let booking = Booking {
                id: Uuid::nil(), offer_id: None, title: "".into(), visitor: visitor.clone(), status: Status::Accepted, reason: "".into(), start, end: start + TimeDelta::hours(1), event_id: None, undelivered: false, answer: None, said: "".into(), place: "".into(), place_by_guest: false, call: None, answers: vec![], companions: vec![], team_id: None, host_name: "".into(), passed_to: "".into(), lead_id: None,
            };
            assert_eq!(domain::moments(&when(&booking, "Europe/Berlin").unwrap()), Some((booking.start, booking.end)), "{hour}");
        }
    }

    #[test]
    fn strangers_cannot_plant_a_call() {
        for link in ["https://zoom.us/j/123456789", "HTTPS://zoom.us/j/123456789", "hthttps://tps://zoom.us/j/123456789"] {
            let notes = harmless(format!("Gast\nZimmer: {link}"));
            assert!(domain::meeting(&"".into(), &notes.as_str().into()).is_none() && notes.starts_with("Gast\nZimmer: "), "{notes}");
        }
        assert_eq!(harmless("https://example.com".into()), "https://example.com");
    }

    #[test]
    fn links_are_not_shown_to_everyone() {
        assert!(["https://a", "zoom.us/j/123?pwd=x", "meet.google.com/abc"].into_iter().all(is_link));
        assert!(!["Raum 3/4", "Hauptstr.", "3/4"].into_iter().flat_map(str::split_whitespace).any(is_link));
    }
}
