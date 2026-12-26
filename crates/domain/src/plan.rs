//! What each plan includes. Everything else asks for a feature or a limit, never for the name of a plan.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::Offer;

/// Each has everything the one before it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plan {
    Personal,
    Pro,
    Team,
}

/// How often someone pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interval {
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Feature {
    Buffers,
    Travel,
    Questions,
    Teams,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Set {
    pub buffers: bool,
    pub travel: bool,
    pub questions: bool,
    pub teams: bool,
    /// A look of their own for the booking page.
    pub brand: bool,
    /// Calendars that take part in copying events. None is without a limit.
    pub synced_calendars: Option<u16>,
    pub offers: Option<u16>,
}

impl Plan {
    pub const fn set(self) -> Set {
        match self {
            Self::Personal => Set { buffers: false, travel: false, questions: false, teams: false, brand: false, synced_calendars: Some(2), offers: Some(1) },
            Self::Pro => Set { teams: false, ..Set::FULL },
            Self::Team => Set::FULL,
        }
    }

    /// The price in cents without VAT, for each person.
    pub const fn cents(self, interval: Interval) -> u32 {
        match (self, interval) {
            (Self::Personal, _) => 0,
            (Self::Pro, Interval::Month) => 6_00,
            (Self::Pro, Interval::Year) => 60_00,
            (Self::Team, Interval::Month) => 12_00,
            (Self::Team, Interval::Year) => 12_000,
        }
    }
}

impl Set {
    /// Also what a server without billing gives everyone.
    pub const FULL: Set = Set { buffers: true, travel: true, questions: true, teams: true, brand: true, synced_calendars: None, offers: None };

    /// The best of both, for people with a plan of their own who are in a team as well.
    pub fn and(self, other: Set) -> Set {
        let most = |a: Option<u16>, b: Option<u16>| Some(a?.max(b?));
        Set {
            buffers: self.buffers || other.buffers,
            travel: self.travel || other.travel,
            questions: self.questions || other.questions,
            teams: self.teams || other.teams,
            brand: self.brand || other.brand,
            synced_calendars: most(self.synced_calendars, other.synced_calendars),
            offers: most(self.offers, other.offers),
        }
    }

    pub fn has(&self, feature: Feature) -> bool {
        match feature {
            Feature::Buffers => self.buffers,
            Feature::Travel => self.travel,
            Feature::Questions => self.questions,
            Feature::Teams => self.teams,
        }
    }

    /// What the offer uses that is not included.
    pub fn missing(&self, offer: &Offer) -> Vec<Feature> {
        [
            (Feature::Buffers, offer.before > 0 || offer.after > 0),
            (Feature::Travel, offer.travel.is_some()),
            (Feature::Questions, !offer.questions.is_empty()),
        ]
        .into_iter()
        .filter(|(feature, used)| *used && !self.has(*feature))
        .map(|(feature, _)| feature)
        .collect()
    }

    /// Those guests can book. The others pause until there is a plan again. `chosen` is the one the user wants to keep, and without
    /// a choice that can stay it is the first. One without a calendar cannot be booked, so it takes no room.
    pub fn open_offers(&self, offers: &[Offer], chosen: Option<Uuid>) -> HashSet<Uuid> {
        let mut fit: Vec<Uuid> = offers.iter().filter(|offer| offer.active && offer.calendar_id.is_some() && self.missing(offer).is_empty()).map(|offer| offer.id).collect();
        fit.sort_by_key(|id| Some(*id) != chosen);
        fit.truncate(self.offers.map_or(usize::MAX, Into::into));
        fit.into_iter().collect()
    }

    /// The same for copies, each from one calendar to another. What counts are the calendars, so two can copy to each other.
    pub fn open_copies(&self, copies: &[(Uuid, Uuid)], chosen: Option<(Uuid, Uuid)>) -> HashSet<(Uuid, Uuid)> {
        let Some(most) = self.synced_calendars else { return copies.iter().copied().collect() };
        let mut ordered = copies.to_vec();
        ordered.sort_by_key(|copy| Some(*copy) != chosen);
        let mut calendars = HashSet::new();
        for (from, to) in &ordered {
            let more = usize::from(!calendars.contains(from)) + usize::from(!calendars.contains(to));
            if calendars.len() + more <= most.into() {
                calendars.extend([*from, *to]);
            }
        }
        ordered.into_iter().filter(|(from, to)| calendars.contains(from) && calendars.contains(to)).collect()
    }
}
