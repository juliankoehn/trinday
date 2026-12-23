//! How often someone may try to connect an account.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::Error;

const LIMIT: u32 = 10;
const SPAN: Duration = Duration::from_secs(600);

/// Only in memory. A restart forgives everyone, which is rare enough.
#[derive(Default)]
pub struct Attempts(Mutex<HashMap<Uuid, (Instant, u32)>>);

impl Attempts {
    pub fn take(&self, user: Uuid) -> Result<(), Error> {
        self.take_at(user, Instant::now())
    }

    fn take_at(&self, user: Uuid, now: Instant) -> Result<(), Error> {
        let mut all = self.0.lock().unwrap();
        all.retain(|_, (since, _)| now.duration_since(*since) < SPAN);
        let (_, count) = all.entry(user).or_insert((now, 0));
        if *count == LIMIT {
            return Err(Error::TooMany);
        }
        *count += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_one_person_for_a_while_and_nobody_else() {
        let (attempts, start) = (Attempts::default(), Instant::now());
        let (one, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!((0..LIMIT).all(|_| attempts.take_at(one, start).is_ok()));
        assert_eq!(attempts.take_at(one, start + SPAN / 2), Err(Error::TooMany));
        assert_eq!(attempts.take_at(other, start), Ok(()));
        assert_eq!(attempts.take_at(one, start + SPAN), Ok(()));
    }
}
