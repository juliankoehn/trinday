use std::collections::BTreeSet;

use serde::Serialize;

use crate::event::{Details, Event, Exception, Lock, Task};
use crate::guests;
use crate::recur::Series;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Merged {
    /// Empty when the event is gone.
    pub event: Option<Event>,
    /// Both sides changed the same thing. `event` then holds the user's version of it.
    pub conflict: bool,
}

/// Brings an edit made on `base` onto `theirs`, the version that exists now.
pub fn merge(base: Option<&Event>, mine: Option<&Event>, theirs: Option<&Event>) -> Merged {
    let done = |event: Option<&Event>, conflict| Merged { event: event.cloned(), conflict };
    match (mine, theirs) {
        (None, None) => done(None, false),
        (Some(_), None) if base.is_some() && same(base, mine) => done(None, false),
        // Answers mean nothing once the event is called off.
        (Some(mine), None) if base.is_some() && mine.locked.is_some() => done(None, false),
        (Some(_), None) => done(mine, base.is_some()),
        (None, Some(_)) => done(None, !same(base, theirs)),
        (Some(mine), Some(theirs)) => match base {
            _ if same(Some(mine), Some(theirs)) => done(Some(theirs), false),
            Some(base) if theirs.locked == Some(Lock::Invitation) => {
                let mut conflict = false;
                let mut event = guests::answers(base, mine, theirs);
                event.details.color = pick(&base.details.color, &mine.details.color, &theirs.details.color, &mut conflict);
                Merged { event: Some(event), conflict }
            }
            Some(base) => fields(base, mine, theirs),
            None => Merged { event: Some(Event { version: theirs.version, ..mine.clone() }), conflict: true },
        },
    }
}

fn same(a: Option<&Event>, b: Option<&Event>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => *a == Event { version: a.version, ..b.clone() },
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn fields(base: &Event, mine: &Event, theirs: &Event) -> Merged {
    let mut conflict = false;
    let mut event = theirs.clone();
    event.calendar_id = pick(&base.calendar_id, &mine.calendar_id, &theirs.calendar_id, &mut conflict);
    event.details = details(&base.details, &mine.details, &theirs.details, &mut conflict);
    event.task = match (&base.task, &mine.task, &theirs.task) {
        (Some(b), Some(m), Some(t)) => Some(Task {
            done: pick(&b.done, &m.done, &t.done, &mut conflict),
            planned: pick(&b.planned, &m.planned, &t.planned, &mut conflict),
            due: pick(&b.due, &m.due, &t.due, &mut conflict),
            minutes: pick(&b.minutes, &m.minutes, &t.minutes, &mut conflict),
        }),
        (b, m, t) => pick(b, m, t, &mut conflict),
    };

    let schedule = |e: &Event| (e.details.when.clone(), e.rule.clone());
    let carried = match (schedule(mine) == schedule(base), schedule(theirs) == schedule(base)) {
        (true, true) => Some((theirs, exceptions(base, mine, theirs, &mut conflict))),
        (true, false) => carry(base, mine, theirs).map(|exceptions| (theirs, exceptions)),
        (false, true) => carry(base, theirs, mine).map(|exceptions| (mine, exceptions)),
        (false, false) => None,
    };
    if let Some((lead, exceptions)) = carried {
        ((event.details.when, event.rule), event.exceptions) = (schedule(lead), exceptions);
    } else {
        let series = |e: &Event| (schedule(e), e.exceptions.clone());
        ((event.details.when, event.rule), event.exceptions) = pick(&series(base), &series(mine), &series(theirs), &mut conflict);
    }
    event.call = pick(&base.call, &mine.call, &theirs.call, &mut conflict).filter(|_| event.details.location.expose().is_empty());
    if schedule(&event) != schedule(theirs) {
        guests::ask_again(&mut event);
    }
    Merged { event: Some(event), conflict }
}

fn details(b: &Details, m: &Details, t: &Details, conflict: &mut bool) -> Details {
    Details {
        title: pick(&b.title, &m.title, &t.title, conflict),
        location: pick(&b.location, &m.location, &t.location, conflict),
        notes: pick(&b.notes, &m.notes, &t.notes, conflict),
        reminders: pick(&b.reminders, &m.reminders, &t.reminders, conflict),
        color: pick(&b.color, &m.color, &t.color, conflict),
        free: pick(&b.free, &m.free, &t.free, conflict),
        private: pick(&b.private, &m.private, &t.private, conflict),
        guests: guests::merge(&b.guests, &m.guests, &t.guests, conflict),
        answer: t.answer,
        when: t.when.clone(),
    }
}

/// The dates that `other` changed, brought to the new schedule of `lead`. Empty when one has no counterpart there.
fn carry(base: &Event, other: &Event, lead: &Event) -> Option<Vec<Exception>> {
    let find = |event: &Event, original: &str| event.exceptions.iter().find(|e| e.original == original).cloned();
    let mut out = lead.exceptions.clone();
    for before in &base.exceptions {
        find(other, &before.original)?;
    }
    for changed in &other.exceptions {
        let before = find(base, &changed.original);
        if before.as_ref() == Some(changed) {
            continue;
        }
        let when = &lead.details.when;
        let day = base.details.when.parse_key(&changed.original).ok()?.date();
        let start = day.and_time(when.start().time());
        Series::new(when, lead.rule.as_deref()?).ok()?.find(start).ok()?;
        if changed.details.as_ref().is_some_and(|own| std::mem::discriminant(&own.when) != std::mem::discriminant(when)) {
            return None;
        }
        let original = when.key(start);
        // Both changed this date.
        if find(lead, &original).is_some() {
            return None;
        }
        let mut details = changed.details.clone();
        // Someone answered only for this date: it moves with the others.
        if let Some(own) = details.as_mut().filter(|own| own.when == base.details.when.starting(day.and_time(base.details.when.start().time())))
            && own.when != when.starting(start)
        {
            own.when = when.starting(start);
            guests::reopen(&mut own.guests);
        }
        out.push(Exception { original, details });
    }
    out.sort_by(|a, b| a.original.cmp(&b.original));
    Some(out)
}

fn exceptions(base: &Event, mine: &Event, theirs: &Event, conflict: &mut bool) -> Vec<Exception> {
    let find = |event: &Event, original: &str| event.exceptions.iter().find(|e| e.original == original).cloned();
    let all = [base, mine, theirs].into_iter().flat_map(|e| &e.exceptions);
    let dates: BTreeSet<&str> = all.map(|e| e.original.as_str()).collect();
    let mut both = |date: &str| {
        let sides = (find(base, date), find(mine, date), find(theirs, date));
        // Answers arrive at any time and must not count as the same change.
        // One that is new on a side is compared with what the series says about the date.
        let full = |side: &Option<Exception>, event: &Event| match side {
            Some(exception) => exception.details.clone(),
            None if sides.0.is_none() => guests::regular(event, date),
            None => None,
        };
        if let (Some(b), Some(m), Some(t)) = (full(&sides.0, base), full(&sides.1, mine), full(&sides.2, theirs))
            && !(b.guests.is_empty() && t.guests.is_empty())
        {
            let when = pick(&b.when, &m.when, &t.when, conflict);
            let moved = when != t.when;
            let mut merged = Details { when, ..details(&b, &m, &t, conflict) };
            if moved {
                guests::reopen(&mut merged.guests);
            }
            return Some(Exception { original: date.to_owned(), details: Some(merged) });
        }
        pick(&sides.0, &sides.1, &sides.2, conflict)
    };
    dates.into_iter().filter_map(&mut both).collect()
}

pub(crate) fn pick<T: Clone + PartialEq>(base: &T, mine: &T, theirs: &T, conflict: &mut bool) -> T {
    if mine == base {
        return theirs.clone();
    }
    *conflict |= theirs != base && theirs != mine;
    mine.clone()
}
