//! How often someone may try something.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::Error;

const TEN_MINUTES: Duration = Duration::from_secs(600);
const MOST_PEOPLE: usize = 100_000;

/// Only in memory. A restart forgives everyone, which is rare enough.
pub struct Attempts<K> {
    most: u32,
    span: Duration,
    all: Mutex<(HashMap<K, (Instant, u32)>, Option<Instant>)>,
}

impl<K: Eq + Hash> Attempts<K> {
    /// `most` tries within ten minutes.
    pub fn new(most: u32) -> Self {
        Self::within(TEN_MINUTES, most)
    }
    pub fn within(span: Duration, most: u32) -> Self {
        Self { most, span, all: Mutex::default() }
    }

    pub fn take(&self, who: K) -> Result<(), Error> {
        self.take_at(who, Instant::now())
    }

    /// Without counting.
    pub fn has_room(&self, who: &K) -> bool {
        let guard = self.all.lock().unwrap();
        guard.0.get(who).is_none_or(|(since, count)| *count < self.most || since.elapsed() >= self.span)
    }

    fn take_at(&self, who: K, now: Instant) -> Result<(), Error> {
        let mut guard = self.all.lock().unwrap();
        let (all, swept) = &mut *guard;
        // Looking at everyone each time would cost more than what this protects.
        if swept.is_none_or(|swept| now.duration_since(swept) > self.span / 10) {
            all.retain(|_, (since, _)| now.duration_since(*since) < self.span);
            *swept = Some(now);
        }
        // Someone with that many addresses is not stopped by this anyway, but must not fill the memory.
        if all.len() >= MOST_PEOPLE {
            all.clear();
        }
        let entry = all.entry(who).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.span {
            *entry = (now, 0);
        }
        if entry.1 == self.most {
            return Err(Error::TooMany);
        }
        entry.1 += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_one_person_for_a_while_and_nobody_else() {
        let (attempts, start) = (Attempts::new(10), Instant::now());
        assert!((0..10).all(|_| attempts.take_at("one", start).is_ok()));
        assert_eq!(attempts.take_at("one", start + TEN_MINUTES / 2), Err(Error::TooMany));
        assert!(!attempts.has_room(&"one") && attempts.has_room(&"other"));
        assert_eq!(attempts.take_at("other", start), Ok(()));
        assert_eq!(attempts.take_at("one", start + TEN_MINUTES), Ok(()));
    }
}
