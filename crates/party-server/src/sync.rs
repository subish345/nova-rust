//! Time primitives shared by server and native clients. All inputs use milliseconds.
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(crate) struct Clock {
    epoch: u64,
    since: Instant,
}

impl Clock {
    pub(crate) fn start() -> Self {
        Self {
            epoch: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            since: Instant::now(),
        }
    }

    pub(crate) fn now(&self) -> u64 {
        self.epoch + self.since.elapsed().as_millis() as u64
    }
}

pub fn playhead(position: u64, anchor: u64, playing: bool, now: u64, duration: Option<u64>) -> u64 {
    if !playing {
        return position;
    }
    position
        .saturating_add(now.saturating_sub(anchor))
        .min(duration.unwrap_or(u64::MAX))
}

/// One estimate per connection. Feed responses in order of arrival, regardless
/// of ping order. The local timestamps must use the same monotonic time base.
#[derive(Default)]
pub struct ClockEstimate {
    best: Option<(u64, i128)>,
}

impl ClockEstimate {
    pub fn sample(&mut self, sent: u64, received: u64, server: u64) -> bool {
        let Some(round_trip) = received.checked_sub(sent) else {
            return false;
        };
        if self.best.is_some_and(|(best, _)| best <= round_trip) {
            return false;
        }
        self.best = Some((
            round_trip,
            server as i128 - sent as i128 - round_trip as i128 / 2,
        ));
        true
    }

    pub fn server_now(&self, local: u64) -> Option<u64> {
        let offset = self.best?.1;
        Some((local as i128 + offset).clamp(0, u64::MAX as i128) as u64)
    }
}

/// Check queue staleness even on duplicate heartbeat frames.
#[derive(Default)]
pub struct Replica {
    playback_seq: Option<u64>,
    queue_seq: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Decision {
    pub apply_playback: bool,
    pub request_queue: bool,
}

impl Replica {
    pub fn receive_queue(&mut self, seq: u64) -> bool {
        if self.queue_seq.is_some_and(|last| seq < last) {
            return false;
        }
        self.queue_seq = Some(seq);
        true
    }

    pub fn receive_state(&mut self, seq: u64, queue_seq: u64) -> Decision {
        let apply = self.playback_seq.is_none_or(|last| seq > last);
        if apply {
            self.playback_seq = Some(seq);
        }
        Decision {
            apply_playback: apply,
            request_queue: self.queue_seq.is_none_or(|last| queue_seq > last),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_monotonic() {
        let clock = Clock::start();
        let before = clock.now();
        std::thread::sleep(std::time::Duration::from_millis(3));
        assert!(clock.now() > before);
    }

    #[test]
    fn smallest_round_trip_wins() {
        let mut estimate = ClockEstimate::default();
        assert_eq!(None, estimate.server_now(15));
        assert!(!estimate.sample(60, 59, 40));
        assert!(estimate.sample(100, 140, 125));
        assert_eq!(Some(180), estimate.server_now(175));
        assert!(estimate.sample(170, 180, 154));
        assert!(!estimate.sample(190, 201, 230));
        assert_eq!(Some(189), estimate.server_now(210));
    }

    #[test]
    fn duplicate_state_can_still_request_queue() {
        let mut replica = Replica::default();
        assert!(replica.receive_state(0, 0).apply_playback);
        assert!(replica.receive_queue(0));
        assert!(replica.receive_state(2, 1).apply_playback);
        assert_eq!(
            replica.receive_state(2, 1),
            Decision {
                apply_playback: false,
                request_queue: true
            }
        );
        assert!(replica.receive_queue(1));
        assert!(!replica.receive_queue(0));
        assert_eq!(
            replica.receive_state(1, 0),
            Decision {
                apply_playback: false,
                request_queue: false
            }
        );
    }

    #[test]
    fn lead_and_song_bounds() {
        assert_eq!(playhead(200, 350, true, 20, None), 200);
        assert_eq!(playhead(200, 350, true, 475, None), 325);
        assert_eq!(playhead(200, 350, true, 475, Some(300)), 300);
        assert_eq!(playhead(200, 350, false, 475, None), 200);
    }
}
