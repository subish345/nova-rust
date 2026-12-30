use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
};

// Use a rolling window for creation and WebSocket limits to avoid double
// bursts at second/minute boundaries. Never evict active IPs on saturation.
#[derive(Default)]
pub(crate) struct Window(VecDeque<u64>);

impl Window {
    fn prune(&mut self, now: u64, window: u64) {
        while self
            .0
            .front()
            .is_some_and(|first| now.saturating_sub(*first) >= window)
        {
            self.0.pop_front();
        }
    }

    pub(crate) fn allow(&mut self, now: u64, window: u64, limit: usize) -> bool {
        self.prune(now, window);
        if self.0.len() >= limit {
            return false;
        }
        self.0.push_back(now);
        true
    }
}

#[derive(Default)]
pub(crate) struct IpLimits(HashMap<IpAddr, Window>);

impl IpLimits {
    pub(crate) fn allow(&mut self, ip: IpAddr, now: u64, per_min: usize, cap: usize) -> bool {
        if self.0.len() >= cap && !self.0.contains_key(&ip) {
            return false;
        }
        self.0.entry(ip).or_default().allow(now, 60_000, per_min)
    }

    pub(crate) fn sweep(&mut self, now: u64) {
        self.0.retain(|_, w| {
            w.prune(now, 60_000);
            !w.0.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhausted_and_full() {
        let mut limits = IpLimits::default();
        let a = [127, 0, 0, 1].into();
        let b = [127, 0, 0, 2].into();
        assert!(limits.allow(a, 59999, 2, 1));
        assert!(limits.allow(a, 60000, 2, 1));
        assert!(!limits.allow(a, 60001, 2, 1));
        assert!(!limits.allow(b, 60001, 2, 1));
        limits.sweep(120000);
        assert!(limits.allow(b, 120000, 2, 1));
    }
}
