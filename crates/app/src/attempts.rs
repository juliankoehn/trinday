//! How often someone may try something.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::Error;

const SPAN: Duration = Duration::from_secs(600);

/// Only in memory. A restart forgives everyone, which is rare enough.
pub struct Attempts<K> {
    most: u32,
    all: Mutex<HashMap<K, (Instant, u32)>>,
}

impl<K: Eq + Hash> Attempts<K> {
    /// `most` tries within ten minutes.
    pub fn new(most: u32) -> Self {
        Self { most, all: Mutex::default() }
    }

    pub fn take(&self, who: K) -> Result<(), Error> {
        self.take_at(who, Instant::now())
    }

    fn take_at(&self, who: K, now: Instant) -> Result<(), Error> {
        let mut all = self.all.lock().unwrap();
        // Looking at everyone each time would cost more than what this protects.
        if !all.contains_key(&who) {
            all.retain(|_, (since, _)| now.duration_since(*since) < SPAN);
        }
        let entry = all.entry(who).or_insert((now, 0));
        if now.duration_since(entry.0) >= SPAN {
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
        assert_eq!(attempts.take_at("one", start + SPAN / 2), Err(Error::TooMany));
        assert_eq!(attempts.take_at("other", start), Ok(()));
        assert_eq!(attempts.take_at("one", start + SPAN), Ok(()));
    }
}
