//! What each plan includes. Everything else asks for a feature or a limit, never for the name of a plan.

use serde::{Deserialize, Serialize};

use crate::booking::Offer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plan {
    Personal,
    Pro,
    Team,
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
    /// Calendars that take part in copying events. None is without a limit.
    pub synced_calendars: Option<u16>,
    pub offers: Option<u16>,
}

impl Plan {
    pub const fn set(self) -> Set {
        match self {
            Self::Personal => Set { buffers: false, travel: false, questions: false, teams: false, synced_calendars: Some(2), offers: Some(1) },
            Self::Pro => Set { teams: false, ..Set::FULL },
            Self::Team => Set::FULL,
        }
    }
}

impl Set {
    /// Also what a server without billing gives everyone.
    pub const FULL: Set = Set { buffers: true, travel: true, questions: true, teams: true, synced_calendars: None, offers: None };

    /// The best of both, for people with a plan of their own who are in a team as well.
    pub fn and(self, other: Set) -> Set {
        let most = |a: Option<u16>, b: Option<u16>| Some(a?.max(b?));
        Set {
            buffers: self.buffers || other.buffers,
            travel: self.travel || other.travel,
            questions: self.questions || other.questions,
            teams: self.teams || other.teams,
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
}
