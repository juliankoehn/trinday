//! Appointments a team offers together. Its members take them in turns.
//! What makes someone busy never leaves the part of this that works out their free times.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use chrono::{DateTime, Datelike, TimeDelta, Utc};
use domain::share::{self, Counted, Host, MOST_HOSTS, Moving, Period, Taken, Turn, Who};
use domain::{Call, Choices, Lang, Offer, PlaceKind, Schedule, Text, Visitor};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::{Booking, By, Door, Entry, Fellow, Free, Ledger, MOST_AHEAD, Range, Reach, Shown, Status, Ticket, Visit, Welcome, agree, moved, reason};
use crate::sync::{Provider, maker_of};
use crate::together::{Meeting, Step, Swap, by_for, meet};
use crate::team::{Role, Seat, Team};
use crate::travel::{Spot, locate};
use crate::{Access, Error, Identity, Service, Store, Versioned};

/// An offer of a team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shared {
    pub offer: Offer,
    pub who: Who,
    /// Since when each of them takes part. Only the store writes it.
    #[serde(skip)]
    pub since: BTreeMap<Uuid, DateTime<Utc>>,
    /// Whose offer it is. Not part of what is saved either.
    #[serde(skip)]
    pub team: Uuid,
}

/// How a team looks to its guests.
#[derive(Debug, Clone)]
pub struct Face {
    pub team: Uuid,
    pub name: Text,
    /// Empty without a page.
    pub handle: String,
    /// What the team calls the user.
    pub person: Text,
}

/// What a member lets a team use, as far as it works right now.
#[derive(Debug, Clone)]
pub struct Standing {
    pub face: Face,
    pub schedule_id: Option<Uuid>,
    /// Empty when it takes no changes.
    pub calendar_id: Option<Uuid>,
    /// Of that calendar, if it makes video calls there. Empty for one of our own.
    pub provider: Option<String>,
    /// We no longer know what is in one of their accounts.
    pub signed_out: bool,
}
impl Standing {
    /// The offer as it is with this member. Without a calendar nobody can book it.
    pub fn bind(&self, shared: &Shared) -> Offer {
        let able = shared.offer.places.iter().filter_map(|place| place.kind.call()).all(|call| self.provider.as_deref() == Some(maker_of(call)));
        let offer = self.bind_beside(shared);
        Offer { calendar_id: offer.calendar_id.filter(|_| able), ..offer }
    }
    /// The same for someone who is there next to whoever leads. The link of a call comes from the latter.
    fn bind_beside(&self, Shared { offer, who, .. }: &Shared) -> Offer {
        let schedule = who.schedule_id.or(self.schedule_id);
        Offer { schedule_id: schedule.unwrap_or_default(), calendar_id: self.calendar_id.filter(|_| schedule.is_some() && !self.signed_out), ..offer.clone() }
    }
}

/// A member, with what someone from outside needs to book them.
pub struct Person {
    pub id: Uuid,
    pub name: Text,
    /// When they joined, or could first be booked if that was later.
    pub since: DateTime<Utc>,
    /// Only once they chose what the team may use.
    pub visit: Option<Visit>,
}

pub struct Shop {
    pub name: Text,
    pub offers: Vec<Shared>,
    /// Who joined first comes first.
    pub people: Vec<Person>,
}

/// A booking the team gave to someone. Those that are off are not among them.
pub struct Given {
    pub id: Uuid,
    pub host: Uuid,
    pub offer: Option<Uuid>,
    pub start: DateTime<Utc>,
    pub at: DateTime<Utc>,
    /// The booking this one follows. Together they are one appointment.
    pub lead: Option<Uuid>,
    pub email: Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamPage {
    pub handle: String,
    /// Of mail to members who chose none.
    #[serde(default)]
    pub lang: Lang,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    Hours,
    Calendar,
    /// They have to sign in to an account again.
    SignIn,
}

#[derive(Debug, Serialize)]
pub struct Colleague {
    pub id: Uuid,
    pub name: Text,
    pub you: bool,
    /// Why nobody can book them. Only for administrators and themselves.
    pub problems: Vec<Problem>,
    /// What their calendar can make links for. Seen by the same people.
    pub calls: Vec<Call>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chosen {
    pub schedule_id: Option<Uuid>,
    pub calendar_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamBooking {
    #[serde(flatten)]
    pub booking: Booking,
    pub host_id: Uuid,
    pub host: Text,
    /// Who else is there.
    pub mates: Vec<Mate>,
}

/// Someone else at the same appointment, with the booking they have for it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mate {
    pub id: Uuid,
    pub host_id: Uuid,
    pub host: Text,
}

#[derive(Debug, Serialize)]
pub struct TeamSetup {
    pub team: Team,
    pub page: Option<TeamPage>,
    pub schedules: Vec<Schedule>,
    pub offers: Vec<Shared>,
    pub people: Vec<Colleague>,
    /// What whoever asks lets the team use.
    pub seat: Chosen,
    /// All of them for administrators, otherwise only the own ones.
    pub bookings: Vec<TeamBooking>,
    pub mail: bool,
    /// Nobody new can book, because the team has no plan.
    pub paused: bool,
    /// When that will be so.
    pub until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Command {
    SavePage { page: TeamPage },
    SaveSchedule { schedule: Schedule },
    DeleteSchedule { id: Uuid },
    SaveOffer {
        shared: Box<Shared>,
        /// What was changed. Fails with `Refused` when someone else changed it since.
        #[serde(default)]
        was: Option<Box<Shared>>,
    },
    DeleteOffer { id: Uuid },
    /// What whoever asks lets the team use.
    Sit { schedule_id: Option<Uuid>, calendar_id: Option<Uuid> },
    Accept { id: Uuid },
    Decline { id: Uuid, #[serde(default)] reason: Text },
    Cancel { id: Uuid, #[serde(default)] reason: Text },
    /// To someone who is free then.
    HandOver { id: Uuid, to: Uuid },
}

/// What happens to a booking of someone who goes.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Settle {
    /// Without a name it goes to whoever's turn it is.
    HandOver { id: Uuid, #[serde(default)] to: Option<Uuid> },
    Cancel { id: Uuid },
    /// The others who are there do it without them.
    GoOn { id: Uuid },
}
impl Settle {
    fn id(&self) -> Uuid {
        let (Self::HandOver { id, .. } | Self::Cancel { id } | Self::GoOn { id }) = self;
        *id
    }
}

#[derive(Debug, Serialize)]
pub struct Taker {
    pub id: Uuid,
    pub name: Text,
}

/// Who could take over a booking.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Takers {
    pub id: Uuid,
    /// Everyone who is free then. Only for administrators.
    pub people: Vec<Taker>,
    /// Whether someone who takes part in the offer is free.
    pub someone: bool,
    /// Whoever has it changed the event, so only they can take it apart.
    pub fixed: bool,
    /// Whether the others who are there can do it without whoever has it.
    pub goes_on: bool,
}

/// An offer that is not saved yet.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamSketch {
    pub shared: Shared,
    pub range: Range,
}

pub trait TurnStore: Send + Sync + 'static {
    /// `workspace` is the own one of whoever asks.
    fn team_setup(&self, seat: Seat, workspace: Uuid) -> impl Future<Output = Result<TeamSetup, Error>> + Send;
    /// Only the commands about the setup. Fails like `set_up` does, and with `Stale` when the role is no longer true.
    fn set_team_up(&self, seat: Seat, workspace: Uuid, command: &Command) -> impl Future<Output = Result<(), Error>> + Send;
    fn shop(&self, team: Uuid) -> impl Future<Output = Result<Shop, Error>> + Send;
    /// Those that start after `since`.
    fn given(&self, team: Uuid, since: Option<DateTime<Utc>>) -> impl Future<Output = Result<Vec<Given>, Error>> + Send;
    /// Who has a booking of the team.
    fn holder(&self, team: Uuid, booking: Uuid) -> impl Future<Output = Result<Option<Visit>, Error>> + Send;
    /// Gives a booking to someone else, with its secret. Whoever had it keeps a note, and `left` says who took it from them.
    /// Completely or not at all. Without a `key` the kept one goes along.
    fn pass(&self, from: Visit, to: Visit, key: Option<&str>, entry: Entry<'_>, left: By) -> impl Future<Output = Result<(), Error>> + Send;
    /// The bookings of the team that someone still has ahead.
    fn open_of(&self, team: Uuid, user: Uuid) -> impl Future<Output = Result<Vec<Uuid>, Error>> + Send;
    /// Who looks after the team once `user` is gone. Nothing when nobody is left.
    fn heir(&self, team: Uuid, user: Uuid) -> impl Future<Output = Result<Option<Visit>, Error>> + Send;
}

/// Most bookings settled at once.
const MOST_SETTLED: usize = 500;

/// A booking on its way to someone else.
struct Gift<'a> {
    from: Visit,
    booking: &'a Booking,
    next: Booking,
    key: Option<&'a str>,
    by: By,
    left: By,
    /// Also when the event was changed by hand.
    anyway: bool,
}

/// Someone who takes part in an offer.
struct Part {
    host: Host,
    visit: Visit,
    name: Text,
    /// Is there every time instead of taking turns.
    always: bool,
}
/// The same with all that decides when they are free.
pub(crate) struct Able {
    pub host: Host,
    pub visit: Visit,
    pub name: Text,
    pub always: bool,
    pub ledger: Ledger,
}
impl Able {
    /// The same for someone who is there next to whoever leads.
    pub(crate) fn beside(&self, shared: &Shared) -> Option<Offer> {
        Some(self.ledger.seats.iter().find(|seat| seat.face.team == shared.team)?.bind_beside(shared)).filter(|offer| offer.calendar_id.is_some())
    }
    fn offer_as(&self, shared: &Shared, leads: bool) -> Option<Offer> {
        if leads { self.offer(shared) } else { self.beside(shared) }
    }
    /// Nothing when they cannot be booked at all.
    pub(crate) fn offer(&self, shared: &Shared) -> Option<Offer> {
        let seat = self.ledger.seats.iter().find(|seat| seat.face.team == shared.team)?;
        Some(seat.bind(shared)).filter(|offer| offer.calendar_id.is_some())
    }
}

impl Shop {
    fn offer(&self, slug: &str) -> Result<&Shared, Error> {
        self.offers.iter().find(|shared| shared.offer.active && shared.offer.slug == slug).ok_or(Error::NotFound)
    }
    /// Who takes part, in the order that decides when nothing else does. Those who are there every time come first.
    fn hosts(&self, shared: &Shared) -> Vec<Part> {
        let mut all: Vec<Part> = self.people.iter().filter_map(|person| self.host(shared, person, shared.who.turn(person.id)?)).collect();
        all.sort_by_key(|part| !part.always);
        all.truncate(MOST_HOSTS);
        all
    }
    fn host(&self, shared: &Shared, person: &Person, turn: Turn) -> Option<Part> {
        // Who left and came back starts anew.
        let since = shared.since.get(&person.id).map_or(person.since, |since| *since.max(&person.since));
        let host = Host { id: person.id, priority: turn.priority, share: turn.share, since };
        Some(Part { host, visit: person.visit?, name: person.name.clone(), always: turn.always })
    }
    /// Whether everyone who has to be there can be booked: all who are there every time, and one of the others if there are any.
    fn is_complete(&self, shared: &Shared) -> bool {
        let (always, turning): (Vec<_>, Vec<_>) = self.people.iter().filter_map(|person| Some((shared.who.turn(person.id)?.always, person.visit.is_some()))).partition(|(always, _)| *always);
        always.iter().all(|(_, seated)| *seated) && (turning.is_empty() || turning.iter().any(|(_, seated)| *seated))
    }
}

/// Without knowing the places, guests would get no times. `hours` are those that replace the ones of each person.
fn ways_known(shared: &Shared, hours: Option<&Schedule>) -> bool {
    let mut places = shared.offer.places.iter().filter(|place| place.kind == PlaceKind::Address);
    if shared.offer.travel.is_none() {
        return true;
    }
    match hours {
        Some(hours) => locate(&hours.home, None).is_some_and(|home| places.all(|place| locate(&place.text, Some(&home)).is_some())),
        // A code of four digits is read with the home of each of them.
        None => {
            let near: Vec<Option<Spot>> = [None, Some("1010 Wien, Österreich"), Some("8001 Zürich, Schweiz")].map(|near| near.and_then(|near| locate(&near.into(), None))).into();
            places.all(|place| near.iter().any(|near| locate(&place.text, near.as_ref()).is_some()))
        }
    }
}

/// Whether a booking at `start` waits for one given before.
fn counts(shared: &Shared, one: &Given, start: DateTime<Utc>, now: DateTime<Utc>, tz: &str) -> bool {
    let month = |at| {
        let day = domain::wall_clock(at, tz).0.date();
        (day.year(), day.month())
    };
    let ours = shared.who.counted == Counted::Team || one.offer == Some(shared.offer.id);
    ours && match shared.who.period {
        Period::Recent => one.start > now - TimeDelta::days(30),
        Period::Month => month(one.start) == month(start),
        Period::All => true,
    }
}

/// The offer as it was booked. Its rules are for guests: the team may also give away what starts soon or is no longer offered.
fn as_booked(shared: &Shared, booking: &Booking) -> Shared {
    let minutes = (booking.end - booking.start).num_minutes().clamp(1, u16::MAX.into()) as u16;
    let offer = Offer { active: true, minutes, lengths: vec![], step: 1, notice: 0, ahead: u16::MAX, first_day: None, last_day: None, per_day: None, per_week: None, ..shared.offer.clone() };
    Shared { offer, ..shared.clone() }
}

/// The booking with the place its event has by now. The guest was told that one.
fn as_held(ledger: &Ledger, booking: &Booking) -> Booking {
    match ledger.event_of(booking).map(|event| &event.details.location) {
        // That of a video call belongs to the event.
        Some(place) if booking.call.is_none() && *place != booking.place => {
            // With something added it is still what the guest wrote.
            let place_by_guest = booking.place_by_guest && place.expose().contains(booking.place.expose());
            Booking { place: place.clone(), place_by_guest, ..booking.clone() }
        },
        _ => booking.clone(),
    }
}

pub(crate) fn is_fixed(ledger: &Ledger, booking: &Booking) -> bool {
    ledger.event_of(booking).is_some_and(|event| event.locked.is_some() || event.rule.is_some())
}

/// Whether someone who is there too can take the lead. Their own event goes then, so nothing of theirs may be in it.
fn can_lead(able: &Able, lead: Uuid) -> bool {
    !able.ledger.bookings.iter().any(|own| own.lead_id == Some(lead) && is_fixed(&able.ledger, own))
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    async fn at_the_table(&self, token: &str, workspace: Uuid, team: Uuid) -> Result<Seat, Error> {
        let access = self.authorize(token, workspace).await?;
        self.seat(access, team).await
    }

    pub async fn team_setup(&self, token: &str, workspace: Uuid, team: Uuid) -> Result<TeamSetup, Error> {
        let seat = self.at_the_table(token, workspace, team).await?;
        self.laid_table(seat, workspace).await
    }

    async fn laid_table(&self, seat: Seat, workspace: Uuid) -> Result<TeamSetup, Error> {
        let setup = TeamSetup { mail: self.mails, ..self.store.team_setup(seat, workspace).await? };
        if !self.plans {
            return Ok(setup);
        }
        let term = self.store.team_term(seat.team_id()).await?;
        Ok(TeamSetup { paused: !term.plan.set().teams, until: term.until, ..setup })
    }

    pub async fn manage_team_booking(&self, token: &str, workspace: Uuid, team: Uuid, mut command: Command) -> Result<TeamSetup, Error> {
        let seat = self.at_the_table(token, workspace, team).await?;
        let own = matches!(command, Command::Sit { .. } | Command::Accept { .. } | Command::Decline { .. } | Command::Cancel { .. });
        if seat.role() != Role::Admin && !own {
            return Err(Error::Refused);
        }
        match &mut command {
            Command::SavePage { page } if !(3..=40).contains(&page.handle.len()) || !domain::valid_slug(&page.handle) => return Err(Error::Invalid),
            Command::SaveSchedule { schedule } => schedule.validate().map_err(|_| Error::Invalid)?,
            Command::SaveOffer { shared, .. } => {
                // These are up to each member.
                shared.offer.schedule_id = Uuid::nil();
                shared.offer.calendar_id = None;
                if shared.offer.validate().is_err() || !shared.who.is_valid() {
                    return Err(Error::Invalid);
                }
                self.may_offer_together(seat, &shared.offer).await?;
                if shared.offer.travel.is_some() {
                    // Trying many addresses would tell where the others are.
                    self.counter.spots.take(seat.user_id().to_string())?;
                    let hours = self.store.team_setup(seat, workspace).await?.schedules;
                    if !ways_known(shared, hours.iter().find(|hours| Some(hours.id) == shared.who.schedule_id)) {
                        return Err(Error::Invalid);
                    }
                }
            }
            _ => {}
        }
        if let Command::SaveSchedule { schedule } = &command {
            let offers = self.store.team_setup(seat, workspace).await?.offers;
            if !offers.iter().filter(|shared| shared.who.schedule_id == Some(schedule.id)).all(|shared| ways_known(shared, Some(schedule))) {
                return Err(Error::Invalid);
            }
        }
        if let Command::HandOver { id, to } = &command {
            let holder = self.store.holder(team, *id).await?.ok_or(Error::NotFound)?;
            self.hand(team, holder, *id, Some(*to), seat.user_id()).await?;
            return self.laid_table(seat, workspace).await;
        }
        let decision = match &command {
            Command::Accept { id } => Some((*id, Status::Accepted, Text::default())),
            Command::Decline { id, reason: why } => Some((*id, Status::Declined, reason(why.clone())?)),
            Command::Cancel { id, reason: why } => Some((*id, Status::Cancelled, reason(why.clone())?)),
            _ => None,
        };
        match decision {
            Some((id, status, why)) => {
                let holder = self.store.holder(team, id).await?;
                let own = holder.is_some_and(|holder| holder.user_id() == seat.user_id());
                if seat.role() != Role::Admin && !own {
                    return Err(Error::Refused);
                }
                self.decide(holder.ok_or(Error::NotFound)?, id, status, why, if own { By::Host } else { By::Team }, seat.user_id()).await?;
            }
            None => self.store.set_team_up(seat, workspace, &command).await?,
        }
        self.laid_table(seat, workspace).await
    }

    /// What visitors would see of an offer that is not saved yet. Ways only count for whoever asks: with an address
    /// of their choice they could find out where the others are.
    pub async fn team_preview(&self, token: &str, workspace: Uuid, team: Uuid, TeamSketch { mut shared, range }: TeamSketch) -> Result<Free, Error> {
        let seat = self.at_the_table(token, workspace, team).await?;
        if seat.role() != Role::Admin {
            return Err(Error::Refused);
        }
        (shared.offer.active, shared.team) = (true, team);
        if shared.offer.validate().is_err() || !shared.who.is_valid() {
            return Err(Error::Invalid);
        }
        let shop = self.store.shop(team).await?;
        self.shared_times(&shop, &shared, &range, Utc::now(), Some(seat.user_id())).await
    }

    pub(crate) async fn team_welcome(&self, team: Uuid) -> Result<Welcome, Error> {
        let shop = self.store.shop(team).await?;
        if !self.is_team_open(team).await? {
            return Ok(Welcome { offers: vec![], brand: None, name: shop.name });
        }
        Ok(Welcome { offers: shop.offers.iter().filter(|shared| shared.offer.active).map(|shared| Shown::new(&shared.offer)).collect(), brand: self.shown_brand(Door::Team(team)).await?, name: shop.name })
    }

    pub(crate) async fn team_free(&self, team: Uuid, slug: &str, range: &Range, now: DateTime<Utc>) -> Result<Free, Error> {
        let shop = self.store.shop(team).await?;
        let shared = shop.offer(slug)?;
        if !self.is_team_open(team).await? {
            return Ok(self.nobody_there(shop.name.clone(), &shared.offer));
        }
        Ok(Free { brand: self.shown_brand(Door::Team(team)).await?, ..self.shared_times(&shop, shared, range, now, None).await? })
    }

    /// Everyone who takes part, with all that decides when they are free.
    async fn ables(&self, shop: &Shop, shared: &Shared, now: DateTime<Utc>) -> Result<Vec<Able>, Error> {
        self.seated(shop.hosts(shared), now).await
    }
    async fn seated(&self, parts: Vec<Part>, now: DateTime<Utc>) -> Result<Vec<Able>, Error> {
        let mut all = vec![];
        for Part { host, visit, name, always } in parts {
            all.push(Able { host, visit, name, always, ledger: self.store.ledger(visit, now, true).await? });
        }
        Ok(all)
    }

    /// When enough of them are free. Nobody learns who.
    async fn shared_times(&self, shop: &Shop, shared: &Shared, asked: &Range, now: DateTime<Utc>, asks: Option<Uuid>) -> Result<Free, Error> {
        let minutes = shared.offer.length(asked.minutes).map_err(|_| Error::Invalid)?;
        let range = asked.checked()?;
        let mut ables = if shop.is_complete(shared) { self.ables(shop, shared, now).await? } else { vec![] };
        for able in &mut ables {
            // The breaks of a draft also count around what is booked already.
            let Some(offer) = able.beside(shared) else { continue };
            for saved in able.ledger.shared.iter_mut().filter(|saved| saved.id == offer.id) {
                *saved = offer.clone();
            }
        }
        let meeting = meet(&ables, |able, leads, among| {
            let Some(mut offer) = able.offer_as(shared, leads) else { return Ok(None) };
            if asks.is_some_and(|asks| asks != able.host.id) {
                offer.travel = None;
            }
            let (reach, there) = able.ledger.reach(&offer, asked.place, &asked.detail)?;
            let found = if reach == Reach::Unknown { vec![] } else { able.ledger.free_among(&offer, minutes, there.as_ref(), None, now, range, among)? };
            Ok(Some((if reach == Reach::Far && !found.is_empty() { Reach::Fine } else { reach }, found)))
        })?;
        let nobody = meeting.is_none();
        let (slots, reach) = meeting.map_or((vec![], Reach::Fine), |meeting| (meeting.slots, meeting.reach));
        Ok(Free { name: shop.name.clone(), brand: None, offer: Shown::new(&shared.offer), slots, mail: self.mails, reach, nobody, privacy: self.privacy.clone() })
    }

    /// Whose turn it is among those who are free. `except` is a booking that moves or changes hands.
    fn whose_turn(&self, shared: &Shared, ables: &[Able], free: &[Uuid], start: DateTime<Utc>, except: Option<Uuid>, given: &[Given]) -> Option<Uuid> {
        let now = Utc::now();
        // One zone for all of them, or the month would depend on whose turn it is.
        let tz = ables.iter().find_map(|able| {
            let offer = able.beside(shared)?;
            able.ledger.schedules.iter().find(|schedule| schedule.id == offer.schedule_id).map(|schedule| schedule.tz.clone())
        });
        let tz = tz.unwrap_or_else(|| "UTC".into());
        let taken: Vec<Taken> = given.iter().filter(|one| except.is_none_or(|except| one.id != except && one.lead != Some(except)) && counts(shared, one, start, now, &tz)).map(|one| Taken { host: one.host, at: one.at }).collect();
        let hosts: Vec<Host> = ables.iter().filter(|able| !able.always).map(|able| able.host).collect();
        share::next(&hosts, free, &taken)
    }

    /// All that can matter for the limits and for whose turn it is.
    async fn all_given(&self, team: Uuid, shared: &Shared, start: DateTime<Utc>) -> Result<Vec<Given>, Error> {
        let since = match shared.who.period {
            Period::All => None,
            Period::Recent => Some(Utc::now() - TimeDelta::days(31)),
            Period::Month => Some(Utc::now().min(start) - TimeDelta::days(33)),
        };
        self.store.given(team, since).await
    }

    pub(crate) async fn book_team(&self, team: Uuid, slug: &str, key: &str, start: DateTime<Utc>, mut visitor: Visitor, choices: &Choices) -> Result<Ticket, Error> {
        let shop = self.store.shop(team).await?;
        let shared = shop.offer(slug)?;
        // From here on nobody else gives away the time of any of them, also not on their own page or with another team.
        let turns = self.counter.all_turns(shop.hosts(shared).iter().map(|part| part.visit.workspace_id()).chain([team])).await;
        let now = Utc::now();
        if let Some((visit, id)) = self.store.visit_with(key).await? {
            let ledger = self.store.ledger(visit, now, true).await?;
            let booking = self.store.booking(visit, id).await?.filter(|booking| booking.team_id == Some(team));
            return self.ticket(visit, &ledger, &booking.ok_or(Error::Stale)?).await;
        }
        if !self.is_team_open(team).await? {
            return Err(Error::Stale);
        }
        let agreed = agree(&shared.offer, choices, &mut visitor)?;
        let ables = if shop.is_complete(shared) { self.ables(&shop, shared, now).await? } else { vec![] };
        let end = start.checked_add_signed(TimeDelta::minutes(1)).ok_or(Error::Stale)?;
        let meeting = meet(&ables, |able, leads, among| {
            let Some(offer) = able.offer_as(shared, leads) else { return Ok(None) };
            let (reach, there) = able.ledger.reach(&offer, choices.place, &choices.detail)?;
            match reach {
                Reach::Unasked => Err(Error::Invalid),
                Reach::Unknown => Ok(Some((reach, vec![]))),
                _ => Ok(Some((reach, able.ledger.free_among(&offer, agreed.minutes, there.as_ref(), None, now, (start, end), among)?))),
            }
        })?;
        let meeting = meeting.filter(|meeting| meeting.slots.contains(&start)).ok_or(Error::Stale)?;
        let given = self.all_given(team, shared, start).await?;
        let ahead: Vec<_> = given.iter().filter(|one| one.lead.is_none() && one.start > now && one.email == visitor.email).collect();
        let same = ahead.iter().filter(|one| one.offer == Some(shared.offer.id)).count();
        if ahead.len() >= MOST_AHEAD || shared.offer.per_guest.is_some_and(|most| same >= most.into()) {
            return Err(Error::Refused);
        }
        self.counter.pages.take(team)?;
        let (host, beside) = self.those_who_come(shared, &ables, &meeting, start, None, &given)?;
        let offer = host.offer(shared).ok_or(Error::Stale)?;
        let mut booking = Booking { team_id: Some(team), host_name: host.name.clone(), ..Booking::new(&offer, visitor, agreed, start) };
        let event = if offer.confirm { None } else { Some(host.ledger.event_for(&offer, &booking)?) };
        booking.event_id = event.as_ref().map(|event| event.id);
        let mut steps = vec![Step { visit: host.visit, booking: booking.clone(), key: Some(key.to_owned()), event, gone: None, by: By::Guest }];
        for able in beside {
            steps.push(Step::joining(able, &able.beside(shared).ok_or(Error::Stale)?, &booking, By::Guest)?);
        }
        match self.write(&steps).await {
            // Someone just left the team, or took their calendar away.
            Err(Error::NotFound) => return Err(Error::Stale),
            done => done?,
        }
        drop(turns);
        self.spread_all(steps.iter().map(|step| step.visit)).await;
        let ledger = self.store.ledger(host.visit, now, false).await?;
        self.ticket(host.visit, &ledger, &booking).await
    }

    /// Whoever leads, and who else is there: all who always are, and the one whose turn it is.
    fn those_who_come<'a>(&self, shared: &Shared, ables: &'a [Able], meeting: &Meeting<'a>, start: DateTime<Utc>, except: Option<Uuid>, given: &[Given]) -> Result<(&'a Able, Vec<&'a Able>), Error> {
        let turning = if ables.iter().all(|able| able.always) {
            None
        } else {
            let chosen = self.whose_turn(shared, ables, &meeting.turning, start, except, given).ok_or(Error::Stale)?;
            Some(ables.iter().find(|able| able.host.id == chosen).ok_or(Error::Stale)?)
        };
        match meeting.lead {
            Some(lead) => Ok((lead, meeting.beside.iter().copied().chain(turning).collect())),
            None => Ok((turning.ok_or(Error::Stale)?, vec![])),
        }
    }

    /// Those of a team who could take a booking of theirs, and the booking itself. Whoever has it comes with them.
    async fn takers<'a>(&self, shop: &'a Shop, visit: Visit, booking: &Booking) -> Result<(&'a Shared, Vec<Able>), Error> {
        let shared = shop.offers.iter().find(|shared| shared.offer.active && Some(shared.offer.id) == booking.offer_id).ok_or(Error::NotFound)?;
        let own = shared.who.turn(visit.user_id());
        // Someone who is always there has nobody to change with.
        if shared.who.moving != Moving::Always && own.is_none_or(|turn| !turn.always) {
            let turning = shop.hosts(shared).into_iter().filter(|part| !part.always).collect();
            return Ok((shared, self.seated(turning, Utc::now()).await?));
        }
        // Also when they no longer take new ones.
        let holder = shop.people.iter().find(|person| person.visit.is_some_and(|own| own.workspace_id() == visit.workspace_id()));
        let holder = holder.and_then(|person| shop.host(shared, person, Turn { always: false, ..shared.who.turn(person.id).unwrap_or_else(|| Turn::usual(person.id)) }));
        Ok((shared, self.seated(holder.into_iter().collect(), Utc::now()).await?))
    }

    /// When they can have a booking of the team, as whoever leads it or not. What they have of it already counts as free. Nothing for
    /// someone who cannot be booked.
    fn free_for(&self, able: &Able, shared: &Shared, booking: &Booking, range: (DateTime<Utc>, DateTime<Utc>), leads: bool, among: Option<&[DateTime<Utc>]>) -> Result<Option<Vec<DateTime<Utc>>>, Error> {
        let Some(offer) = able.offer_as(shared, leads) else { return Ok(None) };
        let lead = booking.lead_id.unwrap_or(booking.id);
        let own = able.ledger.bookings.iter().find(|one| one.counts() && (one.id == lead || one.lead_id == Some(lead)));
        let there = able.ledger.spot_of(own.unwrap_or(booking), &offer);
        able.ledger.free_among(&offer, booking.minutes(&offer), there.as_ref(), own, Utc::now(), range, among).map(Some)
    }

    /// Those who have a booking together, whoever leads first, and those who could take the place of the one by turns, who comes along
    /// with them. Nobody when whoever leads cannot be booked any more.
    async fn circle<'a>(&self, shop: &Shop, shared: &Shared, visit: Visit, fellows: &'a [Fellow]) -> Result<(Vec<Able>, Option<&'a Fellow>), Error> {
        let turning = fellows.iter().find(|fellow| {
            let known = shop.people.iter().any(|person| person.id == fellow.visit.user_id() && person.visit.is_some());
            known && shared.who.moving != Moving::Always && !shared.who.turn(fellow.visit.user_id()).is_some_and(|turn| turn.always)
        });
        let is_turning = |id| turning.is_some_and(|fellow| fellow.visit.user_id() == id);
        let mut parts = vec![];
        for person in &shop.people {
            let inside = person.id == visit.user_id() || fellows.iter().any(|fellow| fellow.visit.user_id() == person.id);
            let turn = shared.who.turn(person.id);
            let always = inside && !is_turning(person.id);
            let could = turning.is_some() && turn.is_some_and(|turn| !turn.always);
            if always || is_turning(person.id) || could {
                parts.extend(shop.host(shared, person, Turn { always, ..turn.unwrap_or_else(|| Turn::usual(person.id)) }));
            }
        }
        parts.sort_by_key(|part| (part.host.id != visit.user_id(), !part.always));
        let ables = self.seated(parts, Utc::now()).await?;
        let leads = ables.first().is_some_and(|able| able.host.id == visit.user_id() && able.offer(shared).is_some());
        Ok((if leads { ables } else { vec![] }, turning))
    }

    pub(crate) async fn team_slots(&self, team: Uuid, visit: Visit, id: Uuid, range: (DateTime<Utc>, DateTime<Utc>)) -> Result<Vec<DateTime<Utc>>, Error> {
        let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
        let shop = self.store.shop(team).await?;
        let (shared, ables) = self.takers(&shop, visit, &booking).await?;
        let fellows = self.store.party(id).await?;
        if !fellows.is_empty() {
            let (ables, _) = self.circle(&shop, shared, visit, &fellows).await?;
            return Ok(self.meeting_for(&ables, shared, &booking, range)?.map_or(vec![], |meeting| meeting.slots));
        }
        let mut slots = BTreeSet::new();
        for able in &ables {
            slots.extend(self.free_for(able, shared, &booking, range, true, None)?.unwrap_or_default());
        }
        Ok(slots.into_iter().collect())
    }

    fn meeting_for<'a>(&self, ables: &'a [Able], shared: &Shared, booking: &Booking, range: (DateTime<Utc>, DateTime<Utc>)) -> Result<Option<Meeting<'a>>, Error> {
        meet(ables, |able, leads, among| Ok(self.free_for(able, shared, booking, range, leads, among)?.map(|slots| (Reach::Fine, slots))))
    }

    /// Moves it for all who are there. The one by turns may be another one afterwards, if the rules say so. The caller keeps everyone
    /// else away.
    async fn move_all(&self, shop: &Shop, shared: &Shared, visit: Visit, booking: &Booking, fellows: &[Fellow], start: DateTime<Utc>) -> Result<(Ledger, Booking, Vec<Visit>), Error> {
        let (ables, turning) = self.circle(shop, shared, visit, fellows).await?;
        let end = start.checked_add_signed(TimeDelta::minutes(1)).ok_or(Error::Stale)?;
        let meeting = self.meeting_for(&ables, shared, booking, (start, end))?.filter(|meeting| meeting.slots.contains(&start)).ok_or(Error::Stale)?;
        let swap = match turning {
            Some(fellow) => {
                let now = fellow.visit.user_id();
                let stays = meeting.turning.contains(&now) && shared.who.moving != Moving::Anew;
                let given = self.all_given(shared.team, shared, start).await?;
                let next = if stays { Some(now) } else { self.whose_turn(shared, &ables, &meeting.turning, start, Some(booking.id), &given) };
                let next = next.ok_or(Error::Stale)?;
                ables.iter().find(|able| able.host.id == next && next != now).map(|able| Swap { out: fellow.id, able, shared })
            }
            None => None,
        };
        match self.rebook_within(visit, booking.id, By::Guest, None, swap, |ledger, booking| moved(ledger, booking, start)).await {
            // Whoever takes it just left the team.
            Err(Error::NotFound) => Err(Error::Stale),
            done => done,
        }
    }

    /// Gives it to someone else when the rules say so. Nothing when it stays with whoever has it.
    pub(crate) async fn team_move(&self, team: Uuid, visit: Visit, id: Uuid, start: DateTime<Utc>, key: &str) -> Result<Option<(Ledger, Booking)>, Error> {
        let shop = self.store.shop(team).await?;
        let everyone = shop.people.iter().filter_map(|person| person.visit).map(|visit| visit.workspace_id());
        let there = self.store.party(id).await?.into_iter().map(|fellow| fellow.visit.workspace_id());
        let turns = self.counter.all_turns(everyone.chain(there).chain([team, visit.workspace_id()])).await;
        let booking = self.store.booking(visit, id).await?.ok_or(Error::NotFound)?;
        let fellows = self.store.party(id).await?;
        if !fellows.is_empty() {
            let shared = shop.offers.iter().find(|shared| shared.offer.active && Some(shared.offer.id) == booking.offer_id).ok_or(Error::NotFound)?;
            let (ledger, next, touched) = self.move_all(&shop, shared, visit, &booking, &fellows, start).await?;
            drop(turns);
            self.spread_all(touched.into_iter()).await;
            return Ok(Some((ledger, next)));
        }
        let (shared, mut ables) = self.takers(&shop, visit, &booking).await?;
        let now = Utc::now();
        let end = start.checked_add_signed(TimeDelta::minutes(1)).ok_or(Error::Stale)?;
        let mut free = vec![];
        for able in &ables {
            if self.free_for(able, shared, &booking, (start, end), true, None)?.is_some_and(|slots| slots.contains(&start)) {
                free.push(able.host.id);
            }
        }
        let holder = ables.iter().find(|able| able.visit.workspace_id() == visit.workspace_id()).map(|able| able.host.id);
        if !booking.is_ahead(now) || free.is_empty() {
            return Err(Error::Stale);
        }
        let stays = holder.is_some_and(|holder| free.contains(&holder)) && shared.who.moving != Moving::Anew;
        let chosen = if stays { holder } else { self.whose_turn(shared, &ables, &free, start, Some(id), &self.all_given(team, shared, start).await?) };
        let chosen = chosen.ok_or(Error::Stale)?;
        if holder == Some(chosen) {
            return Ok(None);
        }
        let place = ables.iter().position(|able| able.host.id == chosen).ok_or(Error::Stale)?;
        let able = ables.swap_remove(place);
        let to = able.visit;
        let offer = able.offer(shared).ok_or(Error::Stale)?;
        let end = start + TimeDelta::minutes(booking.minutes(&offer).into());
        let status = if offer.confirm { Status::Pending } else { Status::Accepted };
        let next = Booking { start, end, status, ..booking.clone() };
        let done = self.give(able, &offer, Gift { from: visit, booking: &booking, next, key: Some(key), by: By::Guest, left: By::Guest, anyway: false }).await?;
        drop(turns);
        self.spread(visit).await;
        self.spread(to).await;
        Ok(Some(done))
    }

    /// The part that is the same whoever decides. The caller keeps everyone else away from both calendars.
    async fn give(&self, mut able: Able, offer: &Offer, Gift { from, booking, mut next, key, by, left, anyway }: Gift<'_>) -> Result<(Ledger, Booking), Error> {
        let before = self.store.ledger(from, Utc::now(), true).await?;
        // Whoever changed it has guests, details or more dates in it that must not get lost.
        let fixed = is_fixed(&before, booking);
        if fixed && !anyway {
            return Err(Error::Refused);
        }
        (next.host_name, next.answer) = (able.name.clone(), None);
        Booking { place: next.place, place_by_guest: next.place_by_guest, .. } = as_held(&before, booking);
        let event = if next.status == Status::Accepted { Some(able.ledger.event_for(offer, &next)?) } else { None };
        next.event_id = event.as_ref().map(|event| event.id);
        let gone = before.event_of(booking).filter(|_| !fixed).map(|event| Versioned { id: event.id, version: event.version });
        let _letter = self.counter.letter(booking.id).lock().await;
        match self.store.pass(from, able.visit, key, Entry { booking: &next, key: None, event: event.as_ref(), gone, by }, left).await {
            Err(Error::NotFound) => return Err(Error::Stale),
            done => done?,
        }
        able.ledger.events.extend(event);
        Ok((able.ledger, next))
    }

    /// Gives a booking away at the same time, to someone who is free then. `actor` hears nothing about what they did.
    async fn hand(&self, team: Uuid, from: Visit, id: Uuid, to: Option<Uuid>, actor: Uuid) -> Result<(), Error> {
        let shop = self.store.shop(team).await?;
        let everyone = shop.people.iter().filter_map(|person| person.visit).map(|visit| visit.workspace_id());
        let turns = self.counter.all_turns(everyone.chain([team, from.workspace_id()])).await;
        let lead = self.store.booking(from, id).await?.and_then(|booking| booking.lead_id);
        let given = self.hand_within(&shop, team, from, id, to, actor, false).await?.ok_or(Error::Stale)?;
        drop(turns);
        if let Some(lead) = lead {
            self.knows_beside(lead, actor).await?;
        }
        self.spread(from).await;
        self.spread(given).await;
        Ok(())
    }

    /// The same for a caller who keeps everyone else away. Says who has it now, or nothing when nobody can take it.
    #[allow(clippy::too_many_arguments)]
    async fn hand_within(&self, shop: &Shop, team: Uuid, from: Visit, id: Uuid, to: Option<Uuid>, actor: Uuid, anyway: bool) -> Result<Option<Visit>, Error> {
        let booking = self.store.booking(from, id).await?.filter(|booking| booking.team_id == Some(team)).ok_or(Error::NotFound)?;
        if !booking.is_ahead(Utc::now()) {
            return Ok(None);
        }
        let booking = as_held(&self.store.ledger(from, Utc::now(), true).await?, &booking);
        let Some(shared) = shop.offers.iter().find(|shared| Some(shared.offer.id) == booking.offer_id) else { return Ok(None) };
        let shared = &as_booked(shared, &booking);
        let turn = |person: &Person| match to {
            Some(to) => (to == person.id).then(|| Turn::usual(to)),
            // Those who are always there take no turns.
            None => shared.who.turn(person.id).filter(|turn| !turn.always),
        };
        let lead = booking.lead_id.unwrap_or(id);
        let there = self.all_there(from, lead, booking.lead_id.is_some()).await?;
        let others = shop.people.iter().filter(|person| !there.contains(&person.id));
        let mut ables = self.seated(others.filter_map(|person| shop.host(shared, person, turn(person)?)).collect(), Utc::now()).await?;
        let mut free = vec![];
        for able in &ables {
            if self.is_free_for(able, shared, &booking)? {
                free.push(able.host.id);
            }
        }
        let given = self.all_given(team, shared, booking.start).await?;
        let Some(chosen) = self.whose_turn(shared, &ables, &free, booking.start, Some(lead), &given) else { return Ok(None) };
        let place = ables.iter().position(|able| able.host.id == chosen).ok_or(Error::Stale)?;
        let able = ables.swap_remove(place);
        let visit = able.visit;
        let offer = able.offer_as(shared, booking.lead_id.is_none()).ok_or(Error::Stale)?;
        let by = if to == Some(actor) { By::Host } else { By::Team };
        let left = if from.user_id() == actor { By::Host } else { By::Team };
        self.give(able, &offer, Gift { from, next: booking.clone(), booking: &booking, key: None, by, left, anyway }).await?;
        Ok(Some(visit))
    }

    /// Everyone who has an appointment of the team together with `from`.
    async fn all_there(&self, from: Visit, lead: Uuid, follows: bool) -> Result<BTreeSet<Uuid>, Error> {
        let leads = if follows { self.store.visit_about(lead).await? } else { None };
        Ok(self.store.party(lead).await?.iter().map(|fellow| fellow.visit).chain(leads).chain([from]).map(|visit| visit.user_id()).collect())
    }

    /// Lets the others go on without one of them. Whoever leads gives that to the first who can. Says who has something new by that, and
    /// nothing when there is nobody. The caller keeps everyone else away.
    async fn go_on(&self, shop: &Shop, team: Uuid, from: Visit, id: Uuid, actor: Uuid, anyway: bool) -> Result<Option<Visit>, Error> {
        let booking = self.store.booking(from, id).await?.filter(|booking| booking.team_id == Some(team)).ok_or(Error::NotFound)?;
        if !booking.is_ahead(Utc::now()) {
            return Ok(None);
        }
        let left = by_for(By::Team, Some(actor), from.user_id());
        if booking.lead_id.is_some() {
            let ledger = self.store.ledger(from, Utc::now(), false).await?;
            self.write(&[Step::leaving(from, &ledger, &booking, Text::default(), left)]).await?;
            return Ok(Some(from));
        }
        let Some(shared) = shop.offers.iter().find(|shared| Some(shared.offer.id) == booking.offer_id) else { return Ok(None) };
        let shared = &as_booked(shared, &booking);
        for fellow in self.store.party(id).await? {
            let person = shop.people.iter().find(|person| person.id == fellow.visit.user_id());
            let Some(part) = person.and_then(|person| shop.host(shared, person, Turn::usual(person.id))) else { continue };
            for able in self.seated(vec![part], Utc::now()).await? {
                let Some(offer) = able.offer(shared).filter(|_| can_lead(&able, id)) else { continue };
                let (visit, by) = (able.visit, by_for(By::Team, Some(actor), able.host.id));
                self.give(able, &offer, Gift { from, next: booking.clone(), booking: &booking, key: None, by, left, anyway }).await?;
                return Ok(Some(visit));
            }
        }
        Ok(None)
    }

    fn is_free_for(&self, able: &Able, shared: &Shared, booking: &Booking) -> Result<bool, Error> {
        let range = (booking.start, booking.start + TimeDelta::minutes(1));
        Ok(self.free_for(able, shared, booking, range, booking.lead_id.is_none(), None)?.is_some_and(|slots| slots.contains(&booking.start)))
    }

    /// Who could take over these bookings. Members only ask about their own, and never learn who it would be.
    pub async fn team_takers(&self, token: &str, workspace: Uuid, team: Uuid, of: Vec<Uuid>) -> Result<Vec<Takers>, Error> {
        let seat = self.at_the_table(token, workspace, team).await?;
        if of.len() > MOST_SETTLED {
            return Err(Error::TooMany);
        }
        self.counter.spots.take(seat.user_id().to_string())?;
        let (now, admin) = (Utc::now(), seat.role() == Role::Admin);
        let shop = self.store.shop(team).await?;
        let mut ables = vec![];
        for person in &shop.people {
            let Some(visit) = person.visit else { continue };
            let host = Host { id: person.id, priority: Default::default(), share: 100, since: person.since };
            ables.push(Able { host, visit, name: person.name.clone(), always: false, ledger: self.store.ledger(visit, now, true).await? });
        }
        let mut all = vec![];
        for id in of {
            let Some(from) = self.store.holder(team, id).await? else { continue };
            if !admin && from.user_id() != seat.user_id() {
                return Err(Error::Refused);
            }
            let Some(booking) = self.store.booking(from, id).await?.filter(|booking| booking.is_ahead(now)) else { continue };
            let read;
            let ledger = match ables.iter().find(|able| able.visit.workspace_id() == from.workspace_id()) {
                Some(able) => &able.ledger,
                None => {
                    read = self.store.ledger(from, now, true).await?;
                    &read
                }
            };
            let (fixed, booking) = (is_fixed(ledger, &booking), as_held(ledger, &booking));
            let mut takers = Takers { id, people: vec![], someone: false, fixed, goes_on: booking.lead_id.is_some() && !fixed };
            let there = self.all_there(from, booking.lead_id.unwrap_or(id), booking.lead_id.is_some()).await?;
            let shared = shop.offers.iter().find(|shared| Some(shared.offer.id) == booking.offer_id).map(|shared| as_booked(shared, &booking));
            if let Some(shared) = shared.filter(|_| !fixed) {
                for able in &ables {
                    if there.contains(&able.host.id) {
                        takers.goes_on |= able.host.id != from.user_id() && able.offer(&shared).is_some() && can_lead(able, id);
                    } else if self.is_free_for(able, &shared, &booking)? {
                        takers.someone |= shared.who.turn(able.host.id).is_some_and(|turn| !turn.always);
                        takers.people.extend(admin.then(|| Taker { id: able.host.id, name: able.name.clone() }));
                    }
                }
            }
            all.push(takers);
        }
        Ok(all)
    }

    /// Does what was chosen for the bookings of someone who goes. What is no longer theirs or ahead needs nothing.
    pub(crate) async fn settle_open(&self, seat: Seat, person: Uuid, open: &[Settle]) -> Result<(), Error> {
        if open.len() > MOST_SETTLED {
            return Err(Error::TooMany);
        }
        let named = open.iter().any(|one| matches!(one, Settle::HandOver { to: Some(_), .. }));
        if named && seat.role() != Role::Admin {
            return Err(Error::Refused);
        }
        // Nothing may be given away or called off when it would not be enough.
        let settled = |id: &Uuid| open.iter().any(|one| one.id() == *id);
        for id in self.store.open_of(seat.team_id(), person).await?.iter().filter(|id| !settled(id)) {
            let Some(from) = self.store.holder(seat.team_id(), *id).await? else { continue };
            let Some(booking) = self.store.booking(from, *id).await? else { continue };
            if !is_fixed(&self.store.ledger(from, Utc::now(), true).await?, &booking) {
                return Err(Error::Stale);
            }
        }
        for one in open {
            let id = one.id();
            let Some(from) = self.store.holder(seat.team_id(), id).await?.filter(|holder| holder.user_id() == person) else { continue };
            let Some(booking) = self.store.booking(from, id).await?.filter(|booking| booking.is_ahead(Utc::now())) else { continue };
            match one {
                Settle::HandOver { to, .. } => self.hand(seat.team_id(), from, id, *to, seat.user_id()).await?,
                Settle::GoOn { .. } => {
                    let shop = self.store.shop(seat.team_id()).await?;
                    let everyone = shop.people.iter().filter_map(|person| person.visit).map(|visit| visit.workspace_id());
                    let turns = self.counter.all_turns(everyone.chain([seat.team_id(), from.workspace_id()])).await;
                    let next = self.go_on(&shop, seat.team_id(), from, id, seat.user_id(), false).await?.ok_or(Error::Stale)?;
                    drop(turns);
                    if let Some(lead) = booking.lead_id {
                        self.knows_beside(lead, seat.user_id()).await?;
                    }
                    self.spread_all([from, next].into_iter()).await;
                }
                Settle::Cancel { .. } => {
                    let status = if booking.status == Status::Pending { Status::Declined } else { Status::Cancelled };
                    let by = if person == seat.user_id() { By::Host } else { By::Team };
                    self.decide(from, id, status, Text::default(), by, seat.user_id()).await?;
                }
            }
        }
        Ok(())
    }

    /// The teams of an account that is about to go, and everyone whose calendar changes with it.
    pub(crate) async fn teams_left_behind(&self, access: Access) -> Result<(Vec<(Uuid, Shop, Visit)>, BTreeSet<Uuid>), Error> {
        let (mut teams, mut touched) = (vec![], BTreeSet::from([access.workspace_id()]));
        for team in self.store.teams(access).await? {
            // Without anyone else the team goes too.
            let Some(heir) = self.store.heir(team.id, access.user_id()).await? else { continue };
            let shop = self.store.shop(team.id).await?;
            touched.extend(shop.people.iter().filter_map(|person| person.visit).map(|visit| visit.workspace_id()).chain([team.id, heir.workspace_id()]));
            teams.push((team.id, shop, heir));
        }
        Ok((teams, touched))
    }

    /// Calls a booking off and gives what is left of it to someone who stays.
    async fn call_off(&self, from: Visit, id: Uuid, heir: Visit, name: Text) -> Result<(), Error> {
        let Some(booking) = self.store.booking(from, id).await? else { return Ok(()) };
        let next = Booking { status: Status::Cancelled, event_id: None, host_name: name, ..booking };
        let _letter = self.counter.letter(id).lock().await;
        self.store.pass(from, heir, None, Entry { booking: &next, key: None, event: None, gone: None, by: By::Team }, By::Host).await
    }

    /// Nothing may keep an account from going, so what nobody can take is called off. Someone else keeps that booking, or the
    /// mail to the guest would go with the account. Says who has something new, and which bookings only lose someone who was there too.
    pub(crate) async fn leave_behind(&self, access: Access, teams: &[(Uuid, Shop, Visit)]) -> Result<(Vec<Visit>, Vec<(Visit, Uuid)>), Error> {
        let (from, mut given, mut followed) = (Visit::to(access.user_id(), access.workspace_id()), vec![], vec![]);
        for (team, shop, heir) in teams {
            for id in self.store.open_of(*team, access.user_id()).await? {
                // What only follows someone else's goes with the account, and the others go on.
                if let Some(lead) = self.store.booking(from, id).await?.and_then(|booking| booking.lead_id) {
                    if let Some(leads) = self.store.visit_about(lead).await? {
                        followed.push((leads, lead));
                    }
                    continue;
                }
                let mut done = Ok(None);
                for turn in 0..5 {
                    // A sync may touch the same booking at this moment.
                    tokio::time::sleep(std::time::Duration::from_millis(20 * turn)).await;
                    done = self.go_on(shop, *team, from, id, access.user_id(), true).await;
                    if matches!(done, Ok(None)) {
                        done = self.hand_within(shop, *team, from, id, None, access.user_id(), true).await;
                    }
                    if done.is_ok() {
                        break;
                    }
                }
                if let Ok(Some(visit)) = done {
                    given.push(visit);
                    continue;
                }
                let name = shop.people.iter().find(|person| person.id == heir.user_id()).map(|person| person.name.clone()).unwrap_or_default();
                let mut done = Ok(());
                for turn in 0..5 {
                    tokio::time::sleep(std::time::Duration::from_millis(20 * turn)).await;
                    done = self.call_off(from, id, *heir, name.clone()).await;
                    if done.is_ok() {
                        break;
                    }
                }
                match done {
                    Ok(()) => given.push(*heir),
                    Err(error) => tracing::warn!(%error, "a booking of a team could not be called off"),
                }
            }
        }
        Ok((given, followed))
    }
}
