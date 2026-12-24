//! Roughly how long it takes from one address to another. Only the postal codes are looked at, and nobody else is asked.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, TimeDelta, Utc};
use domain::Text;

/// Where an address is. The same words are the same house, the same code only the same area.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// The first letter of the country and the postal code.
    code: String,
    at: (f64, f64),
    address: String,
}

static CODES: LazyLock<HashMap<&str, (f64, f64)>> = LazyLock::new(|| {
    let line = |line: &'static str| {
        let mut parts = line.split(' ');
        Some((parts.next()?, (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)))
    };
    include_str!("postcodes.txt").lines().filter(|text| !text.starts_with('#')).filter_map(line).collect()
});

const NAMES: [(char, &[&str]); 3] = [
    ('D', &["deutschland", "germany", "allemagne"]),
    ('A', &["österreich", "austria", "autriche"]),
    ('C', &["schweiz", "switzerland", "suisse", "svizzera"]),
];
/// Neighbours and others whose codes look like ours.
const ELSEWHERE: [&str; 34] = [
    "france", "frankreich", "italy", "italien", "italia", "spain", "spanien", "españa", "usa", "states", "staaten", "denmark", "dänemark", "danmark", "belgium", "belgien", "belgique", "belgië", "netherlands",
    "niederlande", "nederland", "luxembourg", "luxemburg", "liechtenstein", "hungary", "ungarn", "slovenia", "slowenien", "norway", "norwegen", "norge", "finland", "finnland", "türkei",
];

/// Needs a postal code in front of the town. Codes of four digits exist in several countries: without a name or
/// a letter in front, `near` decides.
pub fn locate(address: &Text, near: Option<&Spot>) -> Option<Spot> {
    let text = address.expose().trim().to_lowercase();
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || ",;()".contains(c)).filter(|word| !word.is_empty()).collect();
    if words.iter().any(|word| ELSEWHERE.contains(word)) {
        return None;
    }
    let named = NAMES.iter().find(|(_, names)| words.iter().any(|word| names.contains(word))).map(|(country, _)| *country);
    let read = |two: &[&str]| {
        if !two[1].starts_with(char::is_alphabetic) {
            return None;
        }
        let (country, digits) = match two[0].split_once('-') {
            Some(("d" | "de", digits)) => (Some('D'), digits),
            Some(("a" | "at", digits)) => (Some('A'), digits),
            Some(("ch", digits)) => (Some('C'), digits),
            Some(_) => return None,
            None => (named, two[0]),
        };
        let country = match digits.len() {
            5 => country.unwrap_or('D'),
            4 => country.or_else(|| near?.code.chars().next())?,
            _ => return None,
        };
        let code = format!("{country}{digits}");
        CODES.get(code.as_str()).map(|at| Spot { code, at: *at, address: words.join(" ") })
    };
    // A house number comes first, if anything does.
    words.windows(2).rev().find_map(read)
}

impl Spot {
    /// Without saying whether it is the very same address as another one, which strangers could use to guess where the user is.
    pub fn vague(self) -> Self {
        Self { address: String::new(), ..self }
    }
}

/// Rather too long than too short: nobody knows the traffic, and the way is only as good as the postal codes.
pub fn drive(from: &Spot, to: &Spot) -> TimeDelta {
    if from.address == to.address && !from.address.is_empty() {
        return TimeDelta::zero();
    }
    let (lat, lng) = ((from.at.0 - to.at.0).to_radians(), (from.at.1 - to.at.1).to_radians());
    let half = (lat / 2.0).sin().powi(2) + from.at.0.to_radians().cos() * to.at.0.to_radians().cos() * (lng / 2.0).sin().powi(2);
    // Roads are longer than the straight line.
    let km = 1.3 * 2.0 * 6371.0 * half.sqrt().asin();
    // Through the town, on country roads, and on the motorway.
    let hours = km.min(20.0) / 40.0 + (km - 20.0).clamp(0.0, 80.0) / 90.0 + (km - 100.0).max(0.0) / 110.0;
    let minutes = (hours * 60.0 + 5.0).max(10.0);
    #[allow(clippy::cast_possible_truncation)]
    TimeDelta::minutes((minutes / 5.0).ceil() as i64 * 5)
}

/// Something that takes the user's time, and where.
#[derive(Debug)]
pub struct Stop {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub spot: Option<Spot>,
    /// Whether the way there and back counts for everything around it.
    pub trip: bool,
}

/// What decides whether the user gets from one place to the next.
pub struct Ways<'a> {
    pub home: &'a Spot,
    pub stops: &'a [Stop],
    /// Whether two moments are on the same day for the user. They spend the nights at home.
    pub same_day: &'a dyn Fn(DateTime<Utc>, DateTime<Utc>) -> bool,
    pub now: DateTime<Utc>,
}
impl Ways<'_> {
    /// `there` is where it takes place, if the way counts, and the longest way to it. Both times include the breaks around it.
    pub fn reaches(&self, there: Option<(&Spot, TimeDelta)>, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
        let here = there.map_or(self.home, |(spot, _)| spot);
        let blink = TimeDelta::seconds(1);
        let place = |stop: &Stop, near: bool| stop.spot.clone().filter(|_| near).unwrap_or_else(|| self.home.clone());
        let there_from = |stop: &Stop| drive(&place(stop, (self.same_day)(stop.end - blink, start)), here);
        let on_from = |stop: &Stop| drive(here, &place(stop, (self.same_day)(end - blink, stop.start)));
        // Of several at the same moment the farthest counts.
        let before = self.stops.iter().filter(|stop| stop.end <= start).max_by_key(|stop| (stop.end, stop.trip, there_from(stop)));
        let after = self.stops.iter().filter(|stop| stop.start >= end).min_by_key(|stop| (stop.start, Reverse((stop.trip, on_from(stop)))));
        // Something short in between, like a call, does not bring the user back from a trip.
        let trips = self.stops.iter().filter(|stop| stop.trip);
        if trips.clone().any(|stop| stop.end <= start && stop.end + there_from(stop) > start) || trips.clone().any(|stop| stop.start >= end && end + on_from(stop) > stop.start) {
            return false;
        }
        let from = before.map_or_else(|| self.home.clone(), |stop| place(stop, (self.same_day)(stop.end - blink, start)));
        let way = drive(&from, here);
        if there.is_some_and(|(_, most)| {
            let from_home = drive(self.home, here);
            // After something far away the user can go home first.
            let by_home = from_home <= most && before.is_none_or(|stop| stop.end + drive(&from, self.home) + from_home <= start);
            (way > most && !by_home) || self.now + way > start
        }) {
            return false;
        }
        let counts = |stop: &&Stop| there.is_some() || stop.trip;
        before.filter(counts).is_none_or(|stop| stop.end + way <= start)
            && after.filter(counts).is_none_or(|stop| end + on_from(stop) <= stop.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(text: &str) -> Option<Spot> {
        locate(&text.into(), None)
    }
    fn minutes(from: &str, to: &str) -> i64 {
        drive(&spot(from).unwrap(), &spot(to).unwrap()).num_minutes()
    }

    #[test]
    fn finds_the_postal_code() {
        for (text, code) in [
            ("Holstenbrücke 12345, 24103 Kiel", "D24103"),
            ("Am Kai 1\n24103 Kiel\nDeutschland", "D24103"),
            ("Praxis (D-20095 Hamburg)", "D20095"),
            ("Ring 1, A-1010 Wien", "A1010"),
            ("Ring 1, 1010 Wien, Österreich", "A1010"),
            ("Bahnhofstrasse 1, CH-8001 Zürich", "C8001"),
            ("Quai 1, 1200 Genève, Suisse", "C1200"),
        ] {
            assert_eq!(spot(text).map(|spot| spot.code).as_deref(), Some(code), "{text}");
        }
        for text in ["", "Büro", "Raum 24103", "0431 24103", "99999 Nirgendwo", "1010 Wien", "13001 Marseille, Frankreich", "F-13001 Marseille", "https://meet.jit.si/24103"] {
            assert_eq!(spot(text), None, "{text}");
        }
        assert_eq!(locate(&"Ring 2, 1010 Wien".into(), spot("A-1020 Wien").as_ref()).unwrap().code, "A1010");
    }

    #[test]
    fn every_code_can_be_read() {
        let lines = include_str!("postcodes.txt").lines().filter(|line| !line.starts_with('#')).count();
        assert_eq!((CODES.len(), lines), (16_673, 16_673));
        assert!(CODES.values().all(|(lat, lng)| (45.0..56.0).contains(lat) && (5.0..18.0).contains(lng)));
    }

    #[test]
    fn guesses_are_careful_but_not_absurd() {
        // By car without traffic: about 75, 350, 185 and 20 minutes.
        assert!((85..=110).contains(&minutes("20095 Hamburg", "24103 Kiel")));
        assert!((350..=430).contains(&minutes("10115 Berlin", "80331 München")));
        assert!((180..=230).contains(&minutes("20095 Hamburg", "10115 Berlin")));
        assert!((10..=35).contains(&minutes("20095 Hamburg", "22765 Hamburg")));
        assert_eq!(minutes("Kai 1, 24103 Kiel", "Kai 2, 24103 Kiel"), 10);
        assert_eq!(minutes("Kai 1, 24103 Kiel", "kai 1,\n24103  Kiel"), 0);
        let kai = spot("Kai 1, 24103 Kiel").unwrap();
        assert_eq!(drive(&kai, &kai.clone().vague()).num_minutes(), 10);
        assert_eq!(drive(&kai.clone().vague(), &kai.vague()).num_minutes(), 10);
    }

    #[test]
    fn the_stop_before_decides_where_the_way_starts() {
        let at = |clock: &str| format!("2026-06-10T{clock}:00Z").parse::<DateTime<Utc>>().unwrap();
        let (home, kiel) = (spot("20095 Hamburg").unwrap(), spot("24103 Kiel").unwrap());
        let stop = |start, end, spot: Option<&Spot>, trip| Stop { start: at(start), end: at(end), spot: spot.cloned(), trip };
        let reaches = |stops: &[Stop], there: Option<(&Spot, i64)>, start, end, now| {
            Ways { home: &home, stops, same_day: &|a, b| a.date_naive() == b.date_naive(), now: at(now) }.reaches(there.map(|(spot, most)| (spot, TimeDelta::minutes(most))), at(start), at(end))
        };
        let there = Some((&kiel, 120));
        assert!(reaches(&[], there, "10:00", "11:00", "00:00"));
        assert!(!reaches(&[], Some((&kiel, 60)), "10:00", "11:00", "00:00"), "too far");
        assert!(!reaches(&[], there, "10:00", "11:00", "09:00"), "nobody gets there from now on");
        let home_before = [stop("08:00", "09:00", None, false)];
        assert!(!reaches(&home_before, there, "10:00", "11:00", "00:00") && reaches(&home_before, there, "11:00", "12:00", "00:00"));
        let kiel_before = [stop("08:00", "09:00", Some(&kiel), false)];
        assert!(reaches(&kiel_before, there, "09:00", "10:00", "00:00"), "already there");
        assert!(reaches(&kiel_before, Some((&kiel, 5)), "09:00", "10:00", "00:00"));
        let home_after = [stop("12:00", "13:00", None, false)];
        assert!(!reaches(&home_after, there, "10:00", "11:00", "00:00") && reaches(&home_after, there, "09:00", "10:00", "00:00"));
        // An appointment without a way does not care, unless the one next to it was booked with one.
        assert!(reaches(&kiel_before, None, "09:00", "10:00", "00:00"));
        let trip = [stop("08:00", "09:00", Some(&kiel), true)];
        assert!(!reaches(&trip, None, "09:00", "10:00", "00:00") && reaches(&trip, None, "11:00", "12:00", "00:00"));
        assert!(!reaches(&trip, None, "07:00", "07:30", "00:00") && reaches(&trip, None, "05:00", "06:00", "00:00"));
        let between = [stop("08:00", "09:00", Some(&kiel), true), stop("11:00", "12:00", None, false)];
        assert!(reaches(&between, None, "12:00", "13:00", "00:00"));
        // A call, or a copy of the appointment in another calendar, does not end the trip.
        for (start, end) in [("08:00", "09:00"), ("09:00", "09:15")] {
            for stops in [[stop("08:00", "09:00", Some(&kiel), true), stop(start, end, None, false)], [stop(start, end, None, false), stop("08:00", "09:00", Some(&kiel), true)]] {
                assert!(!reaches(&stops, None, "09:15", "10:00", "00:00") && reaches(&stops, None, "11:00", "12:00", "00:00"));
            }
        }
        for stops in [[stop("12:00", "13:00", Some(&kiel), true), stop("12:00", "13:00", None, false)], [stop("12:00", "13:00", None, false), stop("12:00", "13:00", Some(&kiel), true)]] {
            assert!(!reaches(&stops, None, "10:00", "11:00", "00:00") && reaches(&stops, None, "09:00", "10:00", "00:00"));
        }
        // Far away in the morning, but home again long before.
        let (munich, near) = (spot("80331 München").unwrap(), spot("22765 Hamburg").unwrap());
        let far = [stop("08:00", "09:00", Some(&munich), false)];
        assert!(!reaches(&far, Some((&near, 90)), "12:00", "13:00", "00:00") && reaches(&far, Some((&near, 90)), "20:00", "21:00", "00:00"));
        assert!(!reaches(&far, Some((&kiel, 60)), "20:00", "21:00", "00:00"));
    }
}
