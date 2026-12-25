//! What a workspace may use. A server without plans gives everyone everything.

use std::collections::HashSet;

use domain::{Offer, Plan, Set};
use serde::Serialize;
use uuid::Uuid;

use crate::sync::Provider;
use crate::team::Seat;
use crate::{Access, Error, Identity, Service, Store};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Included {
    /// Empty on a server without plans.
    pub plan: Option<Plan>,
    pub set: Set,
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
            return Ok(Included { plan: None, set: Set::FULL });
        }
        let plan = self.store.plan(access).await?;
        Ok(Included { plan: Some(plan), set: plan.set() })
    }

    /// A team needs a plan of its own, whatever its members have.
    pub(crate) async fn may_offer_together(&self, seat: Seat, offer: &Offer) -> Result<(), Error> {
        if !self.plans || !offer.active || self.store.team_plan(seat).await? == Plan::Team { Ok(()) } else { Err(Error::Plan) }
    }

    /// An offer nobody can book is not held against the user. Call it while holding the turn of the workspace.
    pub(crate) async fn may_offer(&self, access: Access, offer: &Offer) -> Result<(), Error> {
        let set = self.includes(access).await?.set;
        if !offer.active || set == Set::FULL {
            return Ok(());
        }
        if !set.missing(offer).is_empty() {
            return Err(Error::Plan);
        }
        if let Some(most) = set.offers {
            let others = self.store.booking_setup(access).await?.offers.iter().filter(|other| other.active && other.id != offer.id).count();
            if others >= most.into() {
                return Err(Error::Plan);
            }
        }
        Ok(())
    }

    /// Whoever has too many already can still take some away. Call it while holding the turn of the workspace.
    pub(crate) async fn may_copy(&self, access: Access, target: Uuid, sources: &[Uuid]) -> Result<(), Error> {
        let Some(most) = self.includes(access).await?.set.synced_calendars else { return Ok(()) };
        let mirrors = self.store.snapshot(access).await?.mirrors;
        let before: HashSet<Uuid> = mirrors.iter().flat_map(|mirror| mirror.sources.iter().copied().chain([mirror.target])).collect();
        let mut after: HashSet<Uuid> = mirrors.iter().filter(|mirror| mirror.target != target).flat_map(|mirror| mirror.sources.iter().copied().chain([mirror.target])).collect();
        if !sources.is_empty() {
            after.extend(sources.iter().copied().chain([target]));
        }
        if after.len() > most.into() && !after.is_subset(&before) { Err(Error::Plan) } else { Ok(()) }
    }
}
