//! Discord's clock. A computer's own may run some seconds behind or ahead of
//! it, and a time Discord gives is only as old as Discord's clock says: a
//! voice channel whose session started "in nine seconds" would stand at 0:00.

use std::{
    sync::atomic::{AtomicI64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use chrono::DateTime;
use reqwest::header::{DATE, HeaderMap};

/// How far Discord's clock is ahead of this computer's, in milliseconds.
static AHEAD: AtomicI64 = AtomicI64::new(0);

/// What an answer's time can be off by, since it counts whole seconds and
/// takes a moment to arrive: a smaller change is no news.
const LOOSE: i64 = 1_500;

fn here() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Reads Discord's time from an answer of its API.
pub(crate) fn heard(headers: &HeaderMap) {
    let sent = headers
        .get(DATE)
        .and_then(|date| date.to_str().ok())
        .and_then(|date| DateTime::parse_from_rfc2822(date).ok());
    if let Some(sent) = sent {
        let ahead = settled(
            AHEAD.load(Ordering::Relaxed),
            sent.timestamp_millis(),
            here(),
        );
        AHEAD.store(ahead, Ordering::Relaxed);
    }
}

/// How far ahead Discord's clock is, by an answer it sent at `sent` that came
/// at `here`; `known` stays unless this differs for real, so that a clock on
/// screen doesn't jump with each answer.
fn settled(known: i64, sent: i64, here: i64) -> i64 {
    // The whole second it names is half a second old on average.
    let ahead = sent + 500 - here;
    if (ahead - known).abs() > LOOSE {
        ahead
    } else {
        known
    }
}

/// Now by Discord's clock, in Unix milliseconds.
pub fn now_ms() -> u64 {
    u64::try_from(here() + AHEAD.load(Ordering::Relaxed)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_how_far_off_this_computer_is_and_holds_it_steady() {
        // Nine seconds behind Discord.
        let ahead = settled(0, 109_000, 100_200);
        assert_eq!(ahead, 9_300);
        // The next answers come a little sooner or later.
        assert_eq!(settled(ahead, 119_000, 110_900), ahead);
        assert_eq!(settled(ahead, 129_000, 119_100), ahead);
        // Windows set its clock right.
        assert_eq!(settled(ahead, 139_000, 139_400), 100);
        // One that is right stays untouched.
        assert_eq!(settled(0, 100_000, 100_900), 0);
    }
}
