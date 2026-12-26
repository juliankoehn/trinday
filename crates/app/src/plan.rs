//! What a workspace may use. A server without plans gives everyone everything.
//!
//! What goes beyond the plan pauses. It keeps all its settings and works again with the next plan, because nothing but the
//! choice of the user is saved.

use std::collections::HashSet;
use std::future::Future;

use chrono::{DateTime, Utc};
use domain::{Offer, Plan, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::{Ledger, Visit};
use crate::sync::Provider;
use crate::team::Seat;
use crate::{Access, Error, Identity, Service, Store};

/// Events of `source` show up in `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    pub source: Uuid,
    pub target: Uuid,
}

/// What the user wants to keep when only some can stay.
#[derive(Debug, Clone, Copy, Default)]
pub struct Choice {
    pub offer: Option<Uuid>,
    pub copy: Option<Copy>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Paused {
    pub offers: Vec<Uuid>,
    pub copies: Vec<Copy>,
}
impl Paused {
    pub(crate) fn is_empty(&self) -> bool {
        self.offers.is_empty() && self.copies.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Included {
    /// Empty on a server without plans.
    pub plan: Option<Plan>,
    pub set: Set,
    /// When only the free plan is left.
    pub until: Option<DateTime<Utc>>,
    /// Right now.
    pub paused: Paused,
    /// What would pause, or does, with the free plan.
    pub pausing: Paused,
    /// The active offers that need no plan, so one of them can stay.
    pub fits: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    KeepOffer { id: Uuid },
    KeepCopy { source: Uuid, target: Uuid },
}

pub trait PlanStore: Send + Sync + 'static {
    fn choice(&self, access: Access) -> impl Future<Output = Result<Choice, Error>> + Send;
    /// Replaces what is given and leaves the other as it is.
    fn keep(&self, access: Access, choice: Choice) -> impl Future<Output = Result<(), Error>> + Send;
    /// As guests meet them: without a calendar when it cannot be written to.
    fn offers(&self, access: Access) -> impl Future<Output = Result<Vec<Offer>, Error>> + Send;
    /// In the order people see them.
    fn copies(&self, access: Access) -> impl Future<Output = Result<Vec<Copy>, Error>> + Send;
}

fn open_copies(set: Set, copies: &[Copy], chosen: Option<Copy>) -> HashSet<(Uuid, Uuid)> {
    let pair = |copy: &Copy| (copy.source, copy.target);
    set.open_copies(&copies.iter().map(pair).collect::<Vec<_>>(), chosen.as_ref().map(pair))
}

fn paused(set: Set, offers: &[Offer], copies: &[Copy], choice: Choice) -> Paused {
    let (open, going) = (set.open_offers(offers, choice.offer), open_copies(set, copies, choice.copy));
    Paused {
        offers: offers.iter().filter(|offer| offer.active && offer.calendar_id.is_some() && !open.contains(&offer.id)).map(|offer| offer.id).collect(),
        copies: copies.iter().filter(|copy| !going.contains(&(copy.source, copy.target))).copied().collect(),
    }
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    pub fn with_plans(self) -> Self {
        Self { plans: true, ..self }
    }

    pub async fn included(&self, token: &str, workspace_id: Uuid) -> Result<Included, Error> {
        let access = self.authorize(token, workspace_id).await?;
        self.includes(access).await
    }

    async fn includes(&self, access: Access) -> Result<Included, Error> {
        if !self.plans {
            return Ok(Included { plan: None, set: Set::FULL, until: None, paused: Paused::default(), pausing: Paused::default(), fits: vec![] });
        }
        let term = self.store.term(access).await?;
        let (set, free) = (term.plan.set(), Plan::Personal.set());
        let (offers, copies, choice) = (self.store.offers(access).await?, self.store.copies(access).await?, self.store.choice(access).await?);
        let fits = offers.iter().filter(|offer| offer.active && offer.calendar_id.is_some() && free.missing(offer).is_empty()).map(|offer| offer.id).collect();
        Ok(Included { plan: Some(term.plan), set, until: term.until, paused: paused(set, &offers, &copies, choice), pausing: paused(free, &offers, &copies, choice), fits })
    }

    /// Says what goes on without a plan. It can be changed at any time, also before.
    pub async fn choose(&self, token: &str, workspace_id: Uuid, command: Command) -> Result<Included, Error> {
        let access = self.authorize(token, workspace_id).await?;
        let before = self.includes(access).await?;
        if before.plan.is_none() {
            return Err(Error::NotFound);
        }
        let choice = match command {
            Command::KeepOffer { id } => {
                if !before.fits.contains(&id) {
                    return Err(Error::Invalid);
                }
                Choice { offer: Some(id), copy: None }
            }
            Command::KeepCopy { source, target } => {
                let copy = Copy { source, target };
                if !self.store.copies(access).await?.contains(&copy) {
                    return Err(Error::Invalid);
                }
                Choice { offer: None, copy: Some(copy) }
            }
        };
        self.store.keep(access, choice).await?;
        if choice.copy.is_some() {
            self.renew(access).await;
        }
        self.tell(workspace_id);
        self.includes(access).await
    }

    pub(crate) async fn paused_with(&self, access: Access, set: Set) -> Result<Paused, Error> {
        if set == Set::FULL {
            return Ok(Paused::default());
        }
        let (offers, copies) = (self.store.offers(access).await?, self.store.copies(access).await?);
        Ok(paused(set, &offers, &copies, self.store.choice(access).await?))
    }

    /// Marks what guests cannot book right now. What they booked before goes on.
    pub(crate) async fn pause(&self, visit: Visit, ledger: &mut Ledger) -> Result<(), Error> {
        let access = Access { user_id: visit.user_id(), workspace_id: visit.workspace_id() };
        let set = self.set_of(access).await?;
        if set.offers.is_some() || set != (Set { teams: set.teams, ..Set::FULL }) {
            let open = set.open_offers(&ledger.offers, self.store.choice(access).await?.offer);
            ledger.paused = ledger.offers.iter().map(|offer| offer.id).filter(|id| !open.contains(id)).collect();
        }
        Ok(())
    }

    /// The copies that go on. Nothing when all of them do.
    pub(crate) async fn going(&self, access: Access) -> Result<Option<HashSet<(Uuid, Uuid)>>, Error> {
        let set = self.set_of(access).await?;
        if set.synced_calendars.is_none() {
            return Ok(None);
        }
        Ok(Some(open_copies(set, &self.store.copies(access).await?, self.store.choice(access).await?.copy)))
    }

    /// A team needs a plan of its own, whatever its members have.
    pub(crate) async fn may_offer_together(&self, seat: Seat, offer: &Offer) -> Result<(), Error> {
        if !offer.active || self.is_team_open(seat.team_id()).await? { Ok(()) } else { Err(Error::Plan) }
    }

    /// An offer nobody can book is not held against the user, and neither is one that pauses. Call it while holding the turn of
    /// the workspace.
    pub(crate) async fn may_offer(&self, access: Access, offer: &Offer) -> Result<(), Error> {
        let set = self.set_of(access).await?;
        if !offer.active || set == Set::FULL {
            return Ok(());
        }
        if !set.missing(offer).is_empty() {
            return Err(Error::Plan);
        }
        if let Some(most) = set.offers {
            let offers = self.store.offers(access).await?;
            // One that is on already takes no more room, whether it is the one that goes on or not.
            let is_on = offers.iter().any(|known| known.active && known.id == offer.id);
            if !is_on && set.open_offers(&offers, None).len() >= most.into() {
                return Err(Error::Plan);
            }
        }
        Ok(())
    }

    /// Whoever has too many already can still take some away. Call it while holding the turn of the workspace.
    pub(crate) async fn may_copy(&self, access: Access, target: Uuid, sources: &[Uuid]) -> Result<(), Error> {
        let Some(most) = self.set_of(access).await?.synced_calendars else { return Ok(()) };
        let copies = self.store.copies(access).await?;
        let calendars = |copies: &mut dyn Iterator<Item = &Copy>| copies.flat_map(|copy| [copy.source, copy.target]).collect::<HashSet<Uuid>>();
        let before = calendars(&mut copies.iter());
        let mut after = calendars(&mut copies.iter().filter(|copy| copy.target != target));
        if !sources.is_empty() {
            after.extend(sources.iter().copied().chain([target]));
        }
        if after.len() > most.into() && !after.is_subset(&before) { Err(Error::Plan) } else { Ok(()) }
    }
}
