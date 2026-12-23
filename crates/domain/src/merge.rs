use std::collections::BTreeSet;

use serde::Serialize;

use crate::event::{Event, Exception, Task};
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
        (Some(_), None) => done(mine, base.is_some()),
        (None, Some(_)) => done(None, !same(base, theirs)),
        (Some(mine), Some(theirs)) => match base {
            _ if same(Some(mine), Some(theirs)) => done(Some(theirs), false),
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
    let (b, m, t) = (&base.details, &mine.details, &theirs.details);

    let mut event = theirs.clone();
    event.calendar_id = pick(&base.calendar_id, &mine.calendar_id, &theirs.calendar_id, &mut conflict);
    event.details.title = pick(&b.title, &m.title, &t.title, &mut conflict);
    event.details.location = pick(&b.location, &m.location, &t.location, &mut conflict);
    event.details.notes = pick(&b.notes, &m.notes, &t.notes, &mut conflict);
    event.details.reminders = pick(&b.reminders, &m.reminders, &t.reminders, &mut conflict);
    event.details.color = pick(&b.color, &m.color, &t.color, &mut conflict);
    event.details.free = pick(&b.free, &m.free, &t.free, &mut conflict);
    event.details.private = pick(&b.private, &m.private, &t.private, &mut conflict);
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
    Merged { event: Some(event), conflict }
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
        out.push(Exception { original, details: changed.details.clone() });
    }
    out.sort_by(|a, b| a.original.cmp(&b.original));
    Some(out)
}

fn exceptions(base: &Event, mine: &Event, theirs: &Event, conflict: &mut bool) -> Vec<Exception> {
    let find = |event: &Event, original: &str| event.exceptions.iter().find(|e| e.original == original).cloned();
    let all = [base, mine, theirs].into_iter().flat_map(|e| &e.exceptions);
    let dates: BTreeSet<&str> = all.map(|e| e.original.as_str()).collect();
    dates.into_iter().filter_map(|date| pick(&find(base, date), &find(mine, date), &find(theirs, date), conflict)).collect()
}

fn pick<T: Clone + PartialEq>(base: &T, mine: &T, theirs: &T, conflict: &mut bool) -> T {
    if mine == base {
        return theirs.clone();
    }
    *conflict |= theirs != base && theirs != mine;
    mine.clone()
}
