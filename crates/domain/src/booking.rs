//! When others may book time with the user. Knows nothing about who asks.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::meeting::Call;
use crate::event::{Error, Event, Text, When, valid_zone};
use crate::guests::valid_email;
use crate::recur::{busy_at, span, to_local, to_utc};

type Moments = (DateTime<Utc>, DateTime<Utc>);
/// From and until, in minutes since midnight. A day ends at 1440.
pub type Hours = [u16; 2];

const DAY: u16 = 24 * 60;

/// The hours the user can be booked in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    pub id: Uuid,
    pub name: Text,
    pub tz: String,
    /// The address the user sets out from during these hours.
    #[serde(default)]
    pub home: Text,
    /// Starts with Monday.
    pub weekly: [Vec<Hours>; 7],
    /// Replaces the hours of single days. Without any the day is off.
    #[serde(default)]
    pub days: BTreeMap<NaiveDate, Vec<Hours>>,
}

/// One kind of appointment others can book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offer {
    pub id: Uuid,
    /// Its part of the public address.
    pub slug: String,
    pub title: Text,
    #[serde(default)]
    pub description: Text,
    /// The visitor picks one when there are several.
    #[serde(default)]
    pub places: Vec<Place>,
    /// How long it takes, unless the visitor picks another of the `lengths`.
    pub minutes: u16,
    /// All there are to pick from. Empty when there is only one.
    #[serde(default)]
    pub lengths: Vec<u16>,
    /// Minutes from one possible start to the next.
    pub step: u16,
    /// Minutes that stay free around it.
    pub before: u16,
    pub after: u16,
    /// The way there and back has to fit in too. Only counts for places the user goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel: Option<Travel>,
    /// Minutes that have to be left until it starts.
    pub notice: u32,
    /// How many days ahead it can be booked.
    pub ahead: u16,
    /// The days of the schedule it can be booked on, both included.
    #[serde(default)]
    pub first_day: Option<NaiveDate>,
    #[serde(default)]
    pub last_day: Option<NaiveDate>,
    #[serde(default)]
    pub per_day: Option<u16>,
    /// Weeks start with Monday.
    #[serde(default)]
    pub per_week: Option<u16>,
    /// Bookings one visitor can have ahead of them.
    #[serde(default)]
    pub per_guest: Option<u16>,
    #[serde(default)]
    pub notes: Ask,
    #[serde(default)]
    pub questions: Vec<Question>,
    /// How many others the visitor may bring. Left out when there are none, so that older versions can read it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub companions: u8,
    /// What the event is called in the calendar of the user. Empty for the usual name.
    #[serde(default)]
    pub event_title: Text,
    /// Shown to whoever booked.
    #[serde(default)]
    pub thanks: Text,
    /// Where they are led afterwards.
    #[serde(default)]
    pub redirect: Text,
    /// Minutes before it starts, when the guest gets a mail. Left out when there are none, so that older versions can read it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<u32>,
    /// What the user wants to say in it.
    #[serde(default, skip_serializing_if = "Text::is_empty")]
    pub reminder_text: Text,
    /// The user has to agree to each booking.
    pub confirm: bool,
    pub active: bool,
    pub schedule_id: Uuid,
    /// Where bookings are written. Empty when that calendar is gone; then nobody can book.
    #[serde(default)]
    pub calendar_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Travel {
    /// The longest way there, in minutes.
    pub most: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    No,
    #[default]
    Optional,
    Required,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Place {
    pub id: Uuid,
    pub kind: PlaceKind,
    /// The address or the link. Empty when the visitor has to say it.
    #[serde(default)]
    pub text: Text,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Address,
    /// Only those who booked get to see the link.
    Online,
    /// The provider of the calendar makes a call for each booking.
    Meet,
    Teams,
    /// The visitor leaves a number.
    Phone,
    /// The visitor says where.
    Guest,
}
impl PlaceKind {
    pub fn call(self) -> Option<Call> {
        match self {
            Self::Meet => Some(Call::Meet),
            Self::Teams => Some(Call::Teams),
            _ => None,
        }
    }
}

/// Something the user wants to know from whoever books.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Question {
    pub id: Uuid,
    pub label: Text,
    #[serde(default)]
    pub hint: Text,
    pub kind: QuestionKind,
    pub required: bool,
    /// To choose from.
    #[serde(default)]
    pub options: Vec<Text>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestionKind {
    Short,
    Long,
    Number,
    Phone,
    Date,
    One,
    Many,
    /// Something to agree to.
    Check,
}

/// A question as it was when it was answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    pub question: Text,
    pub answer: Text,
}

/// What the visitor chose and filled in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choices {
    #[serde(default)]
    pub minutes: Option<u16>,
    #[serde(default)]
    pub place: Option<Uuid>,
    /// The number or address a place asks for.
    #[serde(default)]
    pub detail: Text,
    #[serde(default)]
    pub answers: BTreeMap<Uuid, Vec<Text>>,
    #[serde(default)]
    pub companions: Vec<Companion>,
}

/// Someone the visitor brings. They get an invitation of their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Companion {
    pub name: Text,
    pub email: Text,
}

/// What `Choices` come to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agreed {
    pub minutes: u16,
    pub location: Text,
    pub call: Option<Call>,
    /// A stranger wrote the location, so it must not go into mail to them.
    pub by_guest: bool,
    pub answers: Vec<Answered>,
    pub companions: Vec<Companion>,
}

/// What someone who books says about themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visitor {
    pub name: Text,
    pub email: Text,
    #[serde(default)]
    pub notes: Text,
    pub tz: String,
    /// What they read the page in.
    #[serde(default)]
    pub lang: Lang,
    /// Only what the offer agreed to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<Companion>,
}

/// The tag of a language, such as `de` or `pt-BR`. Whether there are texts for it is decided where they are needed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Lang(String);
impl Lang {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl Default for Lang {
    fn default() -> Self {
        Self("en".into())
    }
}
impl TryFrom<String> for Lang {
    type Error = Error;
    fn try_from(tag: String) -> Result<Self, Error> {
        let fine = tag.len() <= 20 && tag.split('-').all(|part| (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric()));
        if fine { Ok(Self(tag)) } else { Err(Error::TooLong) }
    }
}
impl From<Lang> for String {
    fn from(lang: Lang) -> Self {
        lang.0
    }
}

/// Lower-case letters, digits and single hyphens in between.
pub fn valid_slug(slug: &str) -> bool {
    slug.len() <= 60 && slug.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// More would let strangers send mail to a crowd.
const MOST_COMPANIONS: u8 = 10;

fn is_zero(count: &u8) -> bool {
    *count == 0
}

fn length(text: &Text) -> usize {
    text.expose().trim().chars().count()
}

impl Schedule {
    pub fn validate(&self) -> Result<(), Error> {
        let fine = |hours: &Vec<Hours>| hours.iter().all(|[from, until]| from < until && *until <= DAY) && hours.windows(2).all(|two| two[0][1] < two[1][0]);
        if !valid_zone(&self.tz) {
            return Err(Error::UnknownZone);
        }
        if !(1..=100).contains(&length(&self.name)) || length(&self.home) > 500 || self.home.expose().contains('\0') || self.days.len() > 1000 {
            return Err(Error::TooLong);
        }
        if self.weekly.iter().chain(self.days.values()).all(fine) { Ok(()) } else { Err(Error::InvalidTime) }
    }
}

impl Offer {
    pub fn validate(&self) -> Result<(), Error> {
        if !(1..=200).contains(&length(&self.title)) || length(&self.description) > 2000 || length(&self.event_title) > 200 || length(&self.thanks) > 2000 || length(&self.reminder_text) > 500 || !valid_slug(&self.slug) {
            return Err(Error::TooLong);
        }
        let fine = (5..=DAY).contains(&self.minutes)
            && (5..=DAY).contains(&self.step)
            && self.before.max(self.after) <= 480
            && self.travel.is_none_or(|travel| (5..=600).contains(&travel.most))
            && self.notice <= 60 * 24 * 60
            && (1..=730).contains(&self.ahead)
            && [self.per_day, self.per_week, self.per_guest].iter().all(|most| *most != Some(0))
            && self.first_day.zip(self.last_day).is_none_or(|(first, last)| first <= last)
            && self.reminders.len() <= 5
            && self.reminders.iter().all(|minutes| (15..=30 * 24 * 60).contains(minutes))
            && self.reminders.iter().collect::<BTreeSet<_>>().len() == self.reminders.len()
            && self.companions <= MOST_COMPANIONS
            && self.lengths.len() <= 12
            && self.lengths.iter().all(|minutes| (5..=DAY).contains(minutes))
            && (self.lengths.is_empty() || self.lengths.contains(&self.minutes));
        if !fine {
            return Err(Error::InvalidTime);
        }
        let places = self.places.len() <= 10
            && self.places.iter().all(|place| {
                let own = matches!(place.kind, PlaceKind::Address | PlaceKind::Online);
                // Another word than a link could not be kept from strangers until the user agrees.
                let link = place.kind != PlaceKind::Online || place.text.expose().split_whitespace().any(is_link);
                link && if own { (1..=500).contains(&length(&place.text)) && one_line(place.text.expose()) } else { length(&place.text) == 0 }
            });
        let questions = self.questions.len() <= 30
            // With the answers they have to fit into the notes of an event.
            && self.questions.iter().map(|question| length(&question.label)).sum::<usize>() <= 7000
            && self.questions.iter().all(|question| {
                let options = if matches!(question.kind, QuestionKind::One | QuestionKind::Many) { 1..=50 } else { 0..=0 };
                (1..=500).contains(&length(&question.label)) && length(&question.hint) <= 500 && options.contains(&question.options.len()) && question.options.iter().all(|option| (1..=200).contains(&length(option)))
            });
        let unique = |ids: Vec<Uuid>| ids.iter().collect::<BTreeSet<_>>().len() == ids.len();
        let link = self.redirect.expose();
        let leads = link.is_empty() || link.len() <= 1000 && link.strip_prefix("https://").is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/') && one_line(rest) && !rest.contains(char::is_whitespace));
        let texts = [&self.title, &self.description, &self.event_title, &self.thanks, &self.reminder_text].iter().all(|text| !text.expose().contains('\0'));
        let fine = places && questions && leads && texts && unique(self.places.iter().map(|place| place.id).collect()) && unique(self.questions.iter().map(|question| question.id).collect());
        if fine { Ok(()) } else { Err(Error::TooLong) }
    }

    /// How long it takes for someone who picks `minutes`, or nothing.
    pub fn length(&self, minutes: Option<u16>) -> Result<u16, Error> {
        let minutes = minutes.unwrap_or(self.minutes);
        if minutes == self.minutes || self.lengths.contains(&minutes) { Ok(minutes) } else { Err(Error::InvalidTime) }
    }

    /// Fails when something is missing or not among what the offer has.
    pub fn agree(&self, choices: &Choices) -> Result<Agreed, Error> {
        let minutes = self.length(choices.minutes)?;
        let place = match choices.place {
            Some(id) => Some(self.places.iter().find(|place| place.id == id).ok_or(Error::InvalidGuest)?),
            None if self.places.len() > 1 => return Err(Error::InvalidGuest),
            None => self.places.first(),
        };
        let detail = choices.detail.expose().trim();
        let (location, by_guest) = match place.map(|place| (place.kind, &place.text)) {
            None | Some((PlaceKind::Meet | PlaceKind::Teams, _)) => (Text::default(), false),
            Some((PlaceKind::Address | PlaceKind::Online, text)) => (text.clone(), false),
            Some((PlaceKind::Phone, _)) if is_phone(detail) => (detail.into(), true),
            // A link would make the app offer to join a call of a stranger.
            Some((PlaceKind::Guest, _)) if (1..=500).contains(&detail.chars().count()) && one_line(detail) && !detail.contains("://") => (detail.into(), true),
            Some(_) => return Err(Error::InvalidGuest),
        };
        let call = place.and_then(|place| place.kind.call());
        if choices.answers.keys().any(|id| !self.questions.iter().any(|question| question.id == *id)) {
            return Err(Error::InvalidGuest);
        }
        let mut answers = vec![];
        let mut size = 0;
        for question in &self.questions {
            let given: Vec<&str> = choices.answers.get(&question.id).into_iter().flatten().map(|text| text.expose().trim()).filter(|text| !text.is_empty()).collect();
            if given.is_empty() {
                if question.required { return Err(Error::InvalidGuest) } else { continue }
            }
            if !question.takes(&given) {
                return Err(Error::InvalidGuest);
            }
            let answer = given.join(", ");
            size += answer.chars().count();
            answers.push(Answered { question: question.label.clone(), answer: answer.as_str().into() });
        }
        let companions = Companion::all(&choices.companions)?;
        if companions.len() > self.companions.into() {
            return Err(Error::InvalidGuest);
        }
        size += companions.iter().map(|one| length(&one.name) + length(&one.email) + 3).sum::<usize>();
        // It all has to fit into the notes of an event.
        if size > 10_000 {
            return Err(Error::TooLong);
        }
        Ok(Agreed { minutes, location, call, by_guest, answers, companions })
    }
}

impl Question {
    fn takes(&self, given: &[&str]) -> bool {
        let known = |text: &&str| self.options.iter().any(|option| option.expose().trim() == *text);
        let most = |most: usize| given[0].chars().count() <= most;
        match self.kind {
            QuestionKind::Many => given.iter().all(known) && given.iter().collect::<BTreeSet<_>>().len() == given.len(),
            _ if given.len() != 1 => false,
            QuestionKind::One => known(&given[0]),
            QuestionKind::Short => most(500) && one_line(given[0]),
            QuestionKind::Long => most(4000) && !given[0].contains('\0'),
            QuestionKind::Number => most(40) && given[0].replace(',', ".").parse::<f64>().is_ok_and(f64::is_finite),
            QuestionKind::Phone => is_phone(given[0]),
            QuestionKind::Date => given[0].parse::<NaiveDate>().is_ok(),
            QuestionKind::Check => given[0] == "✓",
        }
    }
}

/// Also without a scheme, as people type it.
pub fn is_link(word: &str) -> bool {
    let host = |host: &str| host.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && end.len() >= 2 && end.bytes().all(|b| b.is_ascii_alphabetic()));
    word.contains("://") || word.split_once('/').is_some_and(|(name, _)| host(name))
}

fn one_line(text: &str) -> bool {
    !text.contains(char::is_control)
}
fn is_phone(text: &str) -> bool {
    text.len() <= 40 && text.bytes().filter(u8::is_ascii_digit).count() >= 5 && text.bytes().all(|b| b.is_ascii_digit() || b"+ ()/-.".contains(&b))
}

/// Both as they are kept.
fn person(name: &Text, email: &Text) -> Result<(Text, Text), Error> {
    let (name, email) = (name.expose().trim(), email.expose().trim().to_lowercase());
    if name.is_empty() || name.chars().any(char::is_control) || !valid_email(&email) {
        return Err(Error::InvalidGuest);
    }
    if name.chars().count() > 100 { Err(Error::TooLong) } else { Ok((name.into(), email.as_str().into())) }
}

impl Companion {
    /// As they are kept, each address once.
    pub fn all(given: &[Self]) -> Result<Vec<Self>, Error> {
        let all = given.iter().take(usize::from(MOST_COMPANIONS) + 1).map(Self::checked).collect::<Result<Vec<_>, _>>()?;
        let mails: BTreeSet<_> = all.iter().map(|one| one.email.expose()).collect();
        if mails.len() != all.len() || all.len() > MOST_COMPANIONS.into() { Err(Error::InvalidGuest) } else { Ok(all) }
    }
    fn checked(&self) -> Result<Self, Error> {
        person(&self.name, &self.email).map(|(name, email)| Self { name, email })
    }
}

impl Visitor {
    /// As it is kept, or why it cannot be.
    pub fn checked(self) -> Result<Self, Error> {
        let (name, email) = person(&self.name, &self.email)?;
        if length(&self.notes) > 2000 || self.notes.expose().contains('\0') {
            return Err(Error::TooLong);
        }
        if !valid_zone(&self.tz) {
            return Err(Error::UnknownZone);
        }
        Ok(Self { name, email, notes: self.notes.expose().trim().into(), ..self })
    }
}

/// What a clock in the zone shows, and the zone. An unknown one counts as UTC.
pub fn wall_clock(at: DateTime<Utc>, tz: &str) -> (chrono::NaiveDateTime, &'static str) {
    let zone = tz.parse::<Tz>().unwrap_or(Tz::UTC);
    (to_local(at, zone), zone.name())
}

/// When a timed event really happens.
pub fn moments(when: &When) -> Option<Moments> {
    span(when).ok().flatten()
}

/// The times an event takes from the user. A whole day counts from midnight to midnight in `tz`.
pub fn taken(event: &Event, tz: &str, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<Moments>, Error> {
    Ok(taken_at(event, tz, from, until)?.into_iter().map(|(times, _)| times).collect())
}

/// The same with where the user is then.
pub fn taken_at(event: &Event, tz: &str, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<(Moments, Text)>, Error> {
    let zone: Tz = tz.parse().map_err(|_| Error::UnknownZone)?;
    let day = TimeDelta::days(1);
    let midnight = |date: NaiveDate| to_utc(date.and_time(NaiveTime::MIN), zone);
    let mut found = vec![];
    for (when, location, _) in busy_at(event, from - day, until + day)? {
        let times = match &when {
            When::AllDay { start, end } => (midnight(*start), midnight(*end)),
            When::Timed { .. } => span(&when)?.ok_or(Error::InvalidTime)?,
        };
        if times.1 > from && times.0 < until {
            found.push((times, location));
        }
    }
    Ok(found)
}

/// Every moment in the range at which the offer can start, in order. `booked` are the starts of its bookings so far.
pub fn slots(offer: &Offer, schedule: &Schedule, busy: &[Moments], booked: &[DateTime<Utc>], now: DateTime<Utc>, range: Moments) -> Result<Vec<DateTime<Utc>>, Error> {
    slots_among(offer, schedule, busy, booked, now, range, None)
}

/// The same, or which of `among` would do. Hours that begin at another minute do not matter then.
pub fn slots_among(offer: &Offer, schedule: &Schedule, busy: &[Moments], booked: &[DateTime<Utc>], now: DateTime<Utc>, (from, to): Moments, among: Option<&[DateTime<Utc>]>) -> Result<Vec<DateTime<Utc>>, Error> {
    let zone: Tz = schedule.tz.parse().map_err(|_| Error::UnknownZone)?;
    let minutes = |n: u16| TimeDelta::minutes(n.into());
    let day_of = |at: DateTime<Utc>| to_local(at, zone).date();
    let earliest = from.max(now + TimeDelta::minutes(offer.notice.into()));
    let mut last_day = day_of(to).min(day_of(now) + TimeDelta::days(offer.ahead.into()));
    if let Some(last) = offer.last_day {
        last_day = last_day.min(last);
    }
    let first_day = offer.first_day.map_or(day_of(earliest), |first| first.max(day_of(earliest)));
    let mut found = vec![];
    if !offer.active {
        return Ok(found);
    }
    for day in first_day.iter_days().take_while(|day| *day <= last_day) {
        let full = |most: Option<u16>, same: &dyn Fn(NaiveDate) -> bool| most.is_some_and(|most| booked.iter().filter(|at| same(day_of(**at))).count() >= most.into());
        if full(offer.per_day, &|other| other == day) || full(offer.per_week, &|other| other.iso_week() == day.iso_week()) {
            continue;
        }
        let hours = schedule.days.get(&day).unwrap_or(&schedule.weekly[day.weekday().num_days_from_monday() as usize]);
        for [open, close] in hours {
            let clock = |n: u16| to_utc(day.and_time(NaiveTime::MIN) + minutes(n), zone);
            let (open, close) = (clock(*open), clock(*close));
            let fits = |start: &DateTime<Utc>| *start >= open && *start + minutes(offer.minutes) <= close;
            let is_free = |start: &DateTime<Utc>| {
                let (first, last) = (*start - minutes(offer.before), *start + minutes(offer.minutes) + minutes(offer.after));
                *start >= earliest && *start < to && !busy.iter().any(|(begin, end)| *begin < last && *end > first)
            };
            match among {
                Some(among) => found.extend(among.iter().copied().filter(fits).filter(is_free)),
                None => found.extend(std::iter::successors(Some(open), |start| Some(*start + minutes(offer.step))).take_while(fits).filter(is_free)),
            }
        }
    }
    Ok(found)
}
