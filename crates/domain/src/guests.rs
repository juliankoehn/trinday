//! Who takes part in an event and what they answered. The provider writes to them, never the app.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::event::{Details, Error, Event, Exception, Lock, Text};
use crate::merge::pick;

const MOST: usize = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    #[default]
    Open,
    Accepted,
    Tentative,
    Declined,
}

/// Neither the organizer nor the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guest {
    /// In lower case, so it can be compared.
    pub email: Text,
    #[serde(default)]
    pub name: Text,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub answer: Answer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub email: Text,
    #[serde(default)]
    pub name: Text,
}

/// Whose account an event is in.
#[derive(Clone)]
pub struct Owner {
    /// For times that name no zone.
    pub tz: String,
    /// In lower case. The first one with an `@` sends invitations.
    pub addresses: Vec<String>,
    /// Tells the copies made for this user from those of others.
    pub mark: String,
    /// All calendars of this user, also those of other accounts.
    pub calendars: Vec<uuid::Uuid>,
}

/// In lower case only.
pub fn valid_email(email: &str) -> bool {
    let plain = |c: char| !c.is_control() && !c.is_whitespace() && !"\"<>,;:\\".contains(c);
    let parts = email.split_once('@').is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'));
    parts && email.len() <= 254 && email.chars().all(plain) && email == email.to_lowercase()
}
/// Quotes cannot be written into a parameter.
pub(crate) fn plain_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control() && *c != '"').take(200).collect::<String>().trim().to_owned()
}

pub(crate) fn validate(guests: &[Guest]) -> Result<(), Error> {
    let unique: BTreeSet<_> = guests.iter().map(|guest| guest.email.expose()).collect();
    let fine = |guest: &Guest| valid_email(guest.email.expose()) && plain_name(guest.name.expose()) == guest.name.expose();
    if guests.len() <= MOST && unique.len() == guests.len() && guests.iter().all(fine) { Ok(()) } else { Err(Error::InvalidGuest) }
}

pub fn has_guests(event: &Event) -> bool {
    dates(event).any(|details| !details.guests.is_empty())
}
fn dates(event: &Event) -> impl Iterator<Item = &Details> {
    event.exceptions.iter().filter_map(|e| e.details.as_ref()).chain([&event.details])
}
fn dates_mut(event: &mut Event) -> impl Iterator<Item = &mut Details> {
    event.exceptions.iter_mut().filter_map(|e| e.details.as_mut()).chain([&mut event.details])
}
fn find<'a>(guests: &'a [Guest], email: &Text) -> Option<&'a Guest> {
    guests.iter().find(|guest| guest.email == *email)
}

/// What the event says about one of its dates. Empty if it is cancelled.
fn at<'a>(event: &'a Event, original: &str) -> Option<&'a Details> {
    event.exceptions.iter().find(|e| e.original == original).map_or(Some(&event.details), |e| e.details.as_ref())
}

/// One date of a series as the series itself plans it.
pub(crate) fn regular(event: &Event, original: &str) -> Option<Details> {
    event.rule.as_ref()?;
    let when = &event.details.when;
    Some(Details { when: when.starting(when.parse_key(original).ok()?), ..event.details.clone() })
}

/// Answers an invitation, for one date of a series or for all of them.
pub fn respond(event: &Event, original: Option<&str>, answer: Answer) -> Result<Event, Error> {
    if event.locked != Some(Lock::Invitation) {
        return Err(Error::InvalidGuest);
    }
    let mut next = event.clone();
    let set = |details: &mut Details| {
        if details.answer.is_some() {
            details.answer = Some(answer);
        }
    };
    let Some(original) = original.filter(|_| event.rule.is_some()) else {
        dates_mut(&mut next).for_each(set);
        return Ok(next);
    };
    if let Some(known) = next.exceptions.iter_mut().find(|e| e.original == original) {
        set(known.details.as_mut().ok_or(Error::UnknownOccurrence)?);
        return Ok(next);
    }
    let when = &event.details.when;
    let start = when.parse_key(original)?;
    crate::recur::Series::new(when, event.rule.as_deref().unwrap_or_default())?.find(start)?;
    let mut details = Details { when: when.starting(start), ..event.details.clone() };
    set(&mut details);
    next.exceptions.push(Exception { original: original.to_owned(), details: Some(details) });
    next.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
    Ok(next)
}

/// Whether nothing changed but the user's own answers and what exists only here.
pub fn only_answers(old: &Event, new: &Event) -> bool {
    let same = |a: &Details, b: &Details| {
        let plain = |details: &Details| Details { answer: None, color: None, ..details.clone() };
        a.answer.is_some() == b.answer.is_some() && plain(a) == plain(b)
    };
    let whole = |event: &Event| (event.calendar_id, event.rule.clone(), event.task.clone(), event.organizer.clone());
    let kept = |e: &Exception| {
        if let Some(known) = old.exceptions.iter().find(|known| known.original == e.original) {
            return match (&known.details, &e.details) {
                (Some(a), Some(b)) => same(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
        }
        let Ok(start) = old.details.when.parse_key(&e.original) else { return false };
        let was = Details { when: old.details.when.starting(start), ..old.details.clone() };
        e.details.as_ref().is_some_and(|details| same(&was, details))
    };
    whole(old) == whole(new)
        && same(&old.details, &new.details)
        && new.exceptions.iter().all(kept)
        && old.exceptions.iter().all(|e| new.exceptions.iter().any(|other| other.original == e.original))
}

/// Takes what only a provider can know from the event as it was. Users can ask a guest again, but not answer for them.
pub fn settle(old: Option<&Event>, new: &mut Event) {
    new.organizer = old.and_then(|old| old.organizer.clone());
    let known = |original: Option<&str>, email: &Text| {
        let old = old?;
        let details = original.map_or(Some(&old.details), |original| at(old, original))?;
        find(&details.guests, email).map(|guest| guest.answer)
    };
    let settle = |details: &mut Details, original: Option<&str>| {
        for guest in &mut details.guests {
            if known(original, &guest.email) != Some(guest.answer) {
                guest.answer = if guest.answer == Answer::Open { Answer::Open } else { known(original, &guest.email).unwrap_or_default() };
            }
        }
        if new.locked != Some(Lock::Invitation) {
            details.answer = None;
        }
    };
    settle(&mut new.details, None);
    for exception in &mut new.exceptions {
        if let Some(details) = &mut exception.details {
            settle(details, Some(&exception.original));
        }
    }
}

/// Everyone has to answer again.
pub(crate) fn ask_again(event: &mut Event) {
    dates_mut(event).for_each(|details| reopen(&mut details.guests));
}
pub(crate) fn reopen(guests: &mut [Guest]) {
    guests.iter_mut().for_each(|guest| guest.answer = Answer::Open);
}

/// The event as its organizer planned it.
pub fn without_answers(event: &Event) -> Event {
    let mut plain = event.clone();
    ask_again(&mut plain);
    dates_mut(&mut plain).for_each(|details| details.answer = None);
    plain
}

/// Makes the change from `old` to `new` on another date, which can have guests of its own.
pub(crate) fn carry_over(old: &[Guest], new: &[Guest], target: &mut Vec<Guest>) {
    target.retain(|guest| find(old, &guest.email).is_none() || find(new, &guest.email).is_some());
    for guest in new {
        let before = find(old, &guest.email);
        match target.iter_mut().find(|known| known.email == guest.email) {
            Some(known) => {
                if before.is_none_or(|before| before.optional != guest.optional) {
                    known.optional = guest.optional;
                }
            }
            None if before.is_none() => target.push(guest.clone()),
            None => {}
        }
    }
}

/// Answers come from `theirs`. Two people can change the list at the same time.
pub(crate) fn merge(base: &[Guest], mine: &[Guest], theirs: &[Guest], conflict: &mut bool) -> Vec<Guest> {
    let mut out: Vec<Guest> = vec![];
    for guest in theirs {
        match (find(base, &guest.email), find(mine, &guest.email)) {
            (Some(_), None) => {}
            (Some(before), Some(own)) => out.push(Guest {
                name: pick(&before.name, &own.name, &guest.name, conflict),
                optional: pick(&before.optional, &own.optional, &guest.optional, conflict),
                ..guest.clone()
            }),
            _ => out.push(guest.clone()),
        }
    }
    let added = mine.iter().filter(|guest| find(base, &guest.email).is_none() && find(theirs, &guest.email).is_none());
    out.extend(added.cloned());
    out
}

/// Brings the user's answers to an invitation as it is now. One given for another time does not count.
pub(crate) fn answers(base: &Event, mine: &Event, theirs: &Event) -> Event {
    let mut event = theirs.clone();
    let schedule = |event: &Event| (event.details.when.clone(), event.rule.clone());
    let same = schedule(base) == schedule(theirs);
    if same && mine.details.answer != base.details.answer {
        event.details.answer = event.details.answer.and(mine.details.answer);
    }
    for own in &mine.exceptions {
        let (Some(details), Some(before)) = (&own.details, at(base, &own.original)) else { continue };
        if details.answer == before.answer {
            continue;
        }
        match event.exceptions.iter_mut().find(|e| e.original == own.original) {
            Some(Exception { details: Some(there), .. }) if there.when == details.when => there.answer = there.answer.and(details.answer),
            Some(_) => {}
            None if same => {
                let answer = event.details.answer.and(details.answer);
                let now = Details { when: details.when.clone(), answer, ..event.details.clone() };
                event.exceptions.push(Exception { original: own.original.clone(), details: Some(now) });
            }
            None => {}
        }
    }
    event.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
    event
}
