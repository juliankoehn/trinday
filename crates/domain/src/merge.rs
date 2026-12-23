use std::collections::BTreeSet;

use serde::Serialize;

use crate::event::{Event, Exception, Task};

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
    if schedule(mine) == schedule(base) && schedule(theirs) == schedule(base) {
        event.exceptions = exceptions(base, mine, theirs, &mut conflict);
    } else {
        // Exceptions belong to the dates of one schedule, so they cannot move to another one.
        let series = |e: &Event| (schedule(e), e.exceptions.clone());
        ((event.details.when, event.rule), event.exceptions) = pick(&series(base), &series(mine), &series(theirs), &mut conflict);
    }
    Merged { event: Some(event), conflict }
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
