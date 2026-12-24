//! Who of a team gets a booking when several could take it.

use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The first comes before all others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    High,
    #[default]
    Normal,
    Low,
}

/// Someone who takes turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host {
    pub id: Uuid,
    pub priority: Priority,
    /// In percent. Who has twice as much gets twice as many bookings.
    pub share: u16,
    /// Since when they take part.
    pub since: DateTime<Utc>,
}

/// A booking that counts, and when it was given to its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    pub host: Uuid,
    pub at: DateTime<Utc>,
}

/// What someone who takes turns is meant to get.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Turn {
    pub id: Uuid,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default = "full")]
    pub share: u16,
}
fn full() -> u16 {
    100
}

/// Which bookings make someone wait for their next turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Counted {
    #[default]
    Offer,
    Team,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Period {
    /// The last 30 days and everything ahead.
    #[default]
    Recent,
    /// The month the booking is in.
    Month,
    All,
}
/// Who has a booking after the visitor moved it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Moving {
    /// The same person while they can, then someone else.
    #[default]
    Keep,
    Always,
    Anew,
}

/// Who of a team takes the bookings of an offer, and by what rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Who {
    /// Also those who join later. Then `hosts` only says who differs from the usual.
    #[serde(default)]
    pub everyone: bool,
    #[serde(default)]
    pub hosts: Vec<Turn>,
    #[serde(default)]
    pub counted: Counted,
    #[serde(default)]
    pub period: Period,
    #[serde(default)]
    pub moving: Moving,
    /// Hours of the team that replace those of each person.
    #[serde(default)]
    pub schedule_id: Option<Uuid>,
}
/// Free times are worked out for each of them.
pub const MOST_HOSTS: usize = 20;
impl Who {
    pub fn is_valid(&self) -> bool {
        let ids: std::collections::BTreeSet<_> = self.hosts.iter().map(|turn| turn.id).collect();
        ids.len() == self.hosts.len() && (self.everyone || ids.len() <= MOST_HOSTS) && self.hosts.iter().all(|turn| valid_share(turn.share))
    }
    /// Nothing for someone who does not take part.
    pub fn turn(&self, id: Uuid) -> Option<Turn> {
        self.hosts.iter().find(|turn| turn.id == id).copied().or(self.everyone.then_some(Turn { id, priority: Priority::Normal, share: full() }))
    }
}

pub fn valid_share(share: u16) -> bool {
    (10..=500).contains(&share)
}

/// The one of `able` whose turn it is. `hosts` are all who take turns, in the order that decides when nothing else does.
pub fn next(hosts: &[Host], able: &[Uuid], taken: &[Taken]) -> Option<Uuid> {
    let turn = |a: &&Host, b: &&Host| {
        let last = |host: &Host| taken.iter().filter(|one| one.host == host.id).map(|one| one.at).max();
        // Without a booking comes before any time.
        a.priority.cmp(&b.priority).then_with(|| fuller(load(a, hosts, taken), load(b, hosts, taken))).then_with(|| last(a).cmp(&last(b)))
    };
    // The first of equals.
    hosts.iter().filter(|host| able.contains(&host.id)).min_by(turn).map(|host| host.id)
}

/// Bookings for each percent of the share, as a fraction, so that equal is equal.
type Load = (u128, u128);

fn fuller(a: Load, b: Load) -> Ordering {
    (a.0 * b.1).cmp(&(b.0 * a.1))
}

/// Whoever came later is treated as if they had taken their share of what the others got before. Otherwise they
/// would get every booking until they caught up.
fn load(host: &Host, hosts: &[Host], taken: &[Taken]) -> Load {
    let share = u128::from(host.share.max(1));
    let own = taken.iter().filter(|one| one.host == host.id).count() as u128;
    let earlier: Vec<_> = hosts.iter().filter(|other| other.since < host.since).collect();
    let missed = taken.iter().filter(|one| one.at < host.since && earlier.iter().any(|other| other.id == one.host)).count() as u128;
    let shares: u128 = earlier.iter().map(|other| u128::from(other.share.max(1))).sum::<u128>().max(1);
    (own * shares + missed * share, share * shares)
}

/// Those who may still take one, when there is a limit: `counts` says how many each has in the day or week.
pub fn below(most: Option<u16>, able: &[Uuid], counts: impl Fn(Uuid) -> usize) -> Vec<Uuid> {
    able.iter().copied().filter(|id| most.is_none_or(|most| counts(*id) < usize::from(most))).collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const C: Uuid = Uuid::from_u128(3);

    fn at(hours: i64) -> DateTime<Utc> {
        DateTime::UNIX_EPOCH + TimeDelta::hours(hours)
    }
    fn host(id: Uuid) -> Host {
        Host { id, priority: Priority::Normal, share: 100, since: at(0) }
    }
    fn many(host: Uuid, hours: impl IntoIterator<Item = i64>) -> Vec<Taken> {
        hours.into_iter().map(|hour| Taken { host, at: at(hour) }).collect()
    }
    /// Gives out bookings one after the other, and says how many everyone got.
    fn give(hosts: &[Host], mut taken: Vec<Taken>, from: i64, count: i64) -> Vec<usize> {
        let able: Vec<_> = hosts.iter().map(|host| host.id).collect();
        let before = taken.len();
        for hour in from..from + count {
            taken.push(Taken { host: next(hosts, &able, &taken).unwrap(), at: at(hour) });
        }
        able.iter().map(|id| taken[before..].iter().filter(|one| one.host == *id).count()).collect()
    }

    /// Whose turn it is, the first at the front.
    fn order(hosts: &[Host], taken: &[Taken]) -> Vec<Uuid> {
        let mut left: Vec<_> = hosts.iter().map(|host| host.id).collect();
        std::iter::from_fn(|| {
            let id = next(hosts, &left, taken)?;
            left.retain(|other| *other != id);
            Some(id)
        })
        .collect()
    }

    #[test]
    fn everyone_gets_the_same_unless_told_otherwise() {
        assert_eq!(give(&[host(A), host(B), host(C)], vec![], 1, 30), [10, 10, 10]);
        assert_eq!(give(&[Host { share: 200, ..host(A) }, host(B), Host { share: 50, ..host(C) }], vec![], 1, 70), [40, 20, 10]);
    }

    #[test]
    fn a_high_priority_comes_before_everything_else() {
        let hosts = [host(A), Host { priority: Priority::High, share: 10, ..host(B) }, Host { priority: Priority::Low, ..host(C) }];
        let busy = many(B, 1..20);
        assert_eq!(next(&hosts, &[A, B, C], &busy), Some(B));
        assert_eq!(next(&hosts, &[A, C], &busy), Some(A));
        assert_eq!(next(&hosts, &[C], &busy), Some(C));
        assert_eq!(next(&hosts, &[], &busy), None);
    }

    #[test]
    fn with_the_same_load_it_is_who_waited_longest_and_then_the_first() {
        let hosts = [host(A), host(B), host(C)];
        let taken = [many(A, [3]), many(B, [1]), many(C, [2])].concat();
        assert_eq!(order(&hosts, &taken), [B, C, A]);
        assert_eq!(order(&hosts, &[]), [A, B, C]);
        // The load counts before the wait.
        assert_eq!(next(&hosts, &[A, B, C], &[many(A, [1, 2]), many(B, [3]), many(C, [4])].concat()), Some(B));
    }

    #[test]
    fn a_newcomer_starts_level_with_the_others() {
        let before = [many(A, 1..11), many(B, 11..21)].concat();
        let hosts = [host(A), host(B), Host { since: at(30), ..host(C) }];
        assert_eq!(give(&hosts, before.clone(), 40, 30), [10, 10, 10]);
        let half = [host(A), host(B), Host { since: at(30), share: 50, ..host(C) }];
        assert_eq!(give(&half, before, 40, 50), [20, 20, 10]);
        // Also when nobody was there before.
        assert_eq!(give(&[Host { since: at(5), ..host(A) }], vec![], 6, 3), [3]);
    }

    #[test]
    fn bookings_of_people_who_left_count_for_nobody() {
        let hosts = [host(A), host(B)];
        assert_eq!(give(&hosts, many(C, 1..50), 60, 10), [5, 5]);
    }

    #[test]
    fn a_limit_takes_people_out() {
        let count = |id| if id == A { 5 } else { 4 };
        assert_eq!(below(Some(5), &[A, B], count), [B]);
        assert_eq!(below(None, &[A, B], count), [A, B]);
        assert!(below(Some(0), &[A, B], count).is_empty());
    }

    #[test]
    fn everyone_takes_part_unless_only_some_do() {
        let half = Turn { id: A, priority: Priority::High, share: 50 };
        let some = Who { hosts: vec![half], ..Who::default() };
        assert_eq!((some.turn(A), some.turn(B)), (Some(half), None));
        let all = Who { everyone: true, ..some.clone() };
        assert_eq!((all.turn(A), all.turn(B)), (Some(half), Some(Turn { id: B, priority: Priority::Normal, share: 100 })));
        assert!(some.is_valid() && all.is_valid());
        assert!(!Who { hosts: vec![half, half], ..Who::default() }.is_valid(), "nobody twice");
        assert!(!Who { hosts: vec![Turn { share: 5, ..half }], ..Who::default() }.is_valid());
        let many = |count| Who { hosts: (0..count).map(|n| Turn { id: Uuid::from_u128(n), ..half }).collect(), ..Who::default() };
        assert!(many(MOST_HOSTS as u128).is_valid() && !many(MOST_HOSTS as u128 + 1).is_valid());
    }

    #[test]
    fn shares_have_limits() {
        assert!(valid_share(10) && valid_share(500) && !valid_share(9) && !valid_share(501));
    }
}
