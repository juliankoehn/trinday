//! Appointments that several people of a team have together. One of them leads: with them lies the booking of the guest. Each of
//! the others has a booking of their own that names it, so their time is taken, and that follows whatever happens to it.

use chrono::{DateTime, Utc};
use domain::{Details, Event, Offer, Text, Visitor, When};
use tokio::sync::MutexGuard;
use uuid::Uuid;

use crate::booking::{Booking, By, Entry, Fellow, Ledger, Reach, Status, Visit, when, with_companions};
use crate::sync::Provider;
use crate::turns::{Able, Shared, is_fixed};
use crate::{Error, Identity, Service, Store, Versioned};

/// What changes for one of them, until it is written together with the rest.
pub(crate) struct Step {
    pub visit: Visit,
    pub booking: Booking,
    pub key: Option<String>,
    pub event: Option<Event>,
    pub gone: Option<Versioned>,
    pub by: By,
}
impl Step {
    pub(crate) fn entry(&self) -> (Visit, Entry<'_>) {
        (self.visit, Entry { booking: &self.booking, key: self.key.as_deref(), event: self.event.as_ref(), gone: self.gone, by: self.by })
    }
    /// For someone who is there from now on.
    pub(crate) fn joining(able: &Able, offer: &Offer, lead: &Booking, by: By) -> Result<Self, Error> {
        let mut booking = Booking {
            id: Uuid::new_v4(),
            lead_id: Some(lead.id),
            host_name: able.name.clone(),
            event_id: None,
            // The one of whoever leads makes the link, and the others get it from there.
            call: None,
            undelivered: false,
            answer: None,
            said: Text::default(),
            companions: vec![],
            ..lead.clone()
        };
        let event = if booking.status == Status::Accepted { Some(able.ledger.event_for(offer, &booking)?) } else { None };
        booking.event_id = event.as_ref().map(|event| event.id);
        // Nobody ever has this secret. The guest has the one of whoever leads.
        let key = Some(format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()));
        Ok(Self { visit: able.visit, booking, key, event, gone: None, by })
    }
    /// For someone who is no longer there, while it goes on without them.
    pub(crate) fn leaving(visit: Visit, ledger: &Ledger, own: &Booking, passed_to: Text, by: By) -> Self {
        let gone = ledger.event_of(own).filter(|_| !is_fixed(ledger, own)).map(|event| Versioned { id: event.id, version: event.version });
        Self { visit, booking: Booking { status: Status::Cancelled, event_id: None, passed_to, ..own.clone() }, key: None, event: None, gone, by }
    }
    /// For someone who stays. Nothing when they have it as `lead` says already. `place` is where it takes place, as far as that
    /// is known.
    fn following(visit: Visit, ledger: &Ledger, own: &Booking, lead: &Booking, place: Option<&Text>, by: By) -> Result<Option<Self>, Error> {
        let (held, fixed) = (ledger.event_of(own), is_fixed(ledger, own));
        let brought = &lead.visitor.companions;
        let visitor = Visitor { companions: brought.clone(), ..own.visitor.clone() };
        let mut next = Booking { status: lead.status, reason: lead.reason.clone(), start: lead.start, end: lead.end, visitor, ..own.clone() };
        let same = (own.status, own.start, own.end, &own.visitor.companions) == (next.status, next.start, next.end, brought);
        if lead.status != Status::Accepted {
            next.event_id = None;
            let gone = held.filter(|_| !fixed).map(|event| Versioned { id: event.id, version: event.version });
            return Ok((!same).then_some(Self { visit, booking: next, key: None, event: None, gone, by }));
        }
        let event = match held {
            // They have guests, details or more dates in it that must not get lost. The mail says when it is.
            Some(_) if fixed => None,
            Some(event) => {
                let words = |place: &Text| place.expose().split_whitespace().collect::<Vec<_>>().join(" ");
                // Some providers tidy up what they get. Writing it again would never end.
                let place = place.filter(|place| words(place) != words(&event.details.location)).unwrap_or(&event.details.location);
                if same && *place == event.details.location && domain::moments(&event.details.when) == Some((next.start, next.end)) {
                    return Ok(None);
                }
                let tz = if let When::Timed { tz, .. } = &event.details.when { tz.as_str() } else { "UTC" };
                let notes = if own.visitor.companions == *brought { event.details.notes.clone() } else { with_companions(&event.details.notes, &own.visitor, brought) };
                let details = Details { when: when(&next, tz)?, location: place.clone(), notes, ..event.details.clone() };
                Some(Event { details, ..event.clone() })
            }
            None if same => None,
            None => {
                let shown = Booking { place: place.unwrap_or(&own.place).clone(), ..next.clone() };
                // Without a calendar they still have the booking, and the mail about it.
                ledger.offer_beside(own).and_then(|offer| ledger.event_for(&offer, &shown).ok())
            }
        };
        if same && event.is_none() {
            return Ok(None);
        }
        next.event_id = event.as_ref().map(|event| event.id).or(held.map(|event| event.id));
        Ok(Some(Self { visit, booking: next, key: None, event, gone: None, by }))
    }
}

/// When people can meet. With nobody who is always there, `slots` are the times of each of them.
pub(crate) struct Meeting<'a> {
    pub slots: Vec<DateTime<Utc>>,
    pub reach: Reach,
    /// Of those always there: who leads, and the others.
    pub lead: Option<&'a Able>,
    pub beside: Vec<&'a Able>,
    /// Those who take turns and can at one of the times.
    pub turning: Vec<Uuid>,
}

/// `each` says when someone can, as whoever leads or not, and with the times it is about. It says nothing about someone who cannot be
/// booked at all. Then there is nothing when nobody can be found who would do.
pub(crate) fn meet<'a>(ables: &'a [Able], each: impl Fn(&Able, bool, Option<&[DateTime<Utc>]>) -> Result<Option<(Reach, Vec<DateTime<Utc>>)>, Error>) -> Result<Option<Meeting<'a>>, Error> {
    let (fixed, others): (Vec<&Able>, Vec<&Able>) = ables.iter().partition(|able| able.always);
    let (mut lead, mut reach, mut times) = (None, None::<Reach>, None);
    for able in &fixed {
        if let Some((far, slots)) = each(able, true, None)? {
            (lead, reach, times) = (Some(*able), Some(far), Some(slots));
            break;
        }
    }
    if lead.is_none() && !fixed.is_empty() {
        return Ok(None);
    }
    let beside: Vec<&Able> = fixed.into_iter().filter(|able| lead.is_some_and(|lead| lead.host.id != able.host.id)).collect();
    for able in &beside {
        let Some((far, slots)) = each(able, false, times.as_deref())? else { return Ok(None) };
        // It has to be fine for all of them.
        (reach, times) = (reach.max(Some(far)), Some(slots));
    }
    if others.is_empty() {
        return Ok(times.map(|slots| Meeting { slots, reach: reach.unwrap_or(Reach::Fine), lead, beside, turning: vec![] }));
    }
    let (mut nearest, mut slots, mut turning) = (None::<Reach>, std::collections::BTreeSet::new(), vec![]);
    for able in others {
        let Some((far, own)) = each(able, lead.is_none(), times.as_deref())? else { continue };
        nearest = Some(nearest.map_or(far, |before| before.min(far)));
        if !own.is_empty() {
            turning.push(able.host.id);
        }
        slots.extend(own);
    }
    let Some(nearest) = nearest else { return Ok(None) };
    Ok(Some(Meeting { slots: slots.into_iter().collect(), reach: reach.map_or(nearest, |reach| reach.max(nearest)), lead, beside, turning }))
}

/// Someone takes the place of another one next to whoever leads.
pub(crate) struct Swap<'a> {
    /// The booking of whoever goes.
    pub out: Uuid,
    pub able: &'a Able,
    pub shared: &'a Shared,
}

pub(crate) fn by_for(by: By, actor: Option<Uuid>, user: Uuid) -> By {
    match by {
        By::Guest => By::Guest,
        _ if actor == Some(user) => By::Host,
        _ => By::Team,
    }
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Keeps everyone else away from the calendars of all who are there.
    pub(crate) async fn hold(&self, visit: Visit, lead: Uuid) -> Result<(Vec<MutexGuard<'_, ()>>, Vec<Fellow>), Error> {
        let mut known = self.store.party(lead).await?;
        loop {
            let turns = self.counter.all_turns(known.iter().map(|fellow| fellow.visit.workspace_id()).chain([visit.workspace_id()])).await;
            let now = self.store.party(lead).await?;
            if now.iter().all(|fellow| known.iter().any(|before| before.visit.workspace_id() == fellow.visit.workspace_id())) {
                return Ok((turns, now));
            }
            // Someone else came to it while we waited.
            known = now;
        }
    }

    /// What has to change for the others so that they have it like whoever leads. `event` is the one of the latter.
    pub(crate) async fn bring_along(&self, fellows: &[Fellow], lead: &Booking, event: Option<&Event>, by: By, actor: Option<Uuid>) -> Result<Vec<Step>, Error> {
        let mut steps = vec![];
        for fellow in fellows {
            let ledger = self.store.ledger(fellow.visit, Utc::now(), false).await?;
            let Some(own) = self.store.booking(fellow.visit, fellow.id).await? else { continue };
            let by = by_for(by, actor, fellow.visit.user_id());
            steps.extend(Step::following(fellow.visit, &ledger, &own, lead, event.map(|event| &event.details.location), by)?);
        }
        Ok(steps)
    }

    /// Brings the others to what whoever leads has in the calendar by now. It changes only what is different, so it can run any time.
    pub(crate) async fn align(&self, visit: Visit, id: Uuid) -> Result<(), Error> {
        // Those of a single person have no name of a host.
        let Some(own) = self.store.booking(visit, id).await?.filter(|booking| !booking.host_name.expose().is_empty()) else { return Ok(()) };
        let (visit, lead) = match own.lead_id {
            Some(lead) => match self.store.visit_about(lead).await? {
                Some(visit) => (visit, lead),
                None => return Ok(()),
            },
            None => (visit, id),
        };
        let (turns, fellows) = self.hold(visit, lead).await?;
        let Some(booking) = self.store.booking(visit, lead).await?.filter(|_| !fellows.is_empty()) else { return Ok(()) };
        // What is over for all of them stays as it was.
        let mut ahead = booking.end > Utc::now();
        for fellow in &fellows {
            ahead = ahead || self.store.booking(fellow.visit, fellow.id).await?.is_some_and(|own| own.counts() && own.end > Utc::now());
        }
        if !ahead {
            return Ok(());
        }
        // An event that was deleted may come back for a while. The mail of whoever leads waits for that.
        if own.lead_id.is_some() && !booking.counts() {
            return Ok(());
        }
        let ledger = self.store.ledger(visit, Utc::now(), false).await?;
        let steps = self.bring_along(&fellows, &booking, ledger.event_of(&booking), By::Team, None).await?;
        self.write(&steps).await?;
        drop(turns);
        self.spread_all(steps.iter().map(|step| step.visit)).await;
        Ok(())
    }

    /// Before an account goes: whatever it still leads is off for the others, who would keep it for good.
    pub(crate) async fn let_go(&self, visit: Visit) -> Result<Vec<Visit>, Error> {
        let mut freed = vec![];
        let ledger = self.store.ledger(visit, Utc::now(), false).await?;
        for booking in ledger.bookings.iter().filter(|booking| booking.lead_id.is_none() && !booking.host_name.expose().is_empty()) {
            let fellows = self.store.party(booking.id).await?;
            let off = Booking { status: Status::Cancelled, ..booking.clone() };
            for turn in 0..5 {
                tokio::time::sleep(std::time::Duration::from_millis(20 * turn)).await;
                let steps = self.bring_along(&fellows, &off, None, By::Team, None).await?;
                match self.write(&steps).await {
                    // A sync may touch the same booking at this moment.
                    Err(Error::Stale) if turn < 4 => continue,
                    done => done?,
                }
                freed.extend(steps.iter().map(|step| step.visit));
                break;
            }
        }
        Ok(freed)
    }

    pub(crate) async fn write(&self, steps: &[Step]) -> Result<(), Error> {
        self.store.enter(&steps.iter().map(Step::entry).collect::<Vec<_>>()).await
    }
    pub(crate) async fn spread_all(&self, visits: impl Iterator<Item = Visit>) {
        for visit in visits {
            self.spread(visit).await;
        }
    }

    /// The names of all who are there, whoever leads first.
    pub(crate) async fn names(&self, lead: Uuid, first: Text) -> Result<Text, Error> {
        let all: Vec<String> = [first].into_iter().chain(self.store.party(lead).await?.into_iter().map(|fellow| fellow.name)).map(|name| name.expose().to_owned()).collect();
        Ok(all.join(", ").as_str().into())
    }
}
