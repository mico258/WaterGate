use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Closed,
    Open { since: Instant },
    HalfOpen,
}

#[derive(Debug)]
pub struct CircuitBreaker {
    failure_threshold: usize,
    window: Duration,
    open_for: Duration,
    state: State,
    failures: VecDeque<Instant>,
}

impl CircuitBreaker {
    pub fn new(failure_threshold: usize, window: Duration, open_for: Duration) -> Self {
        Self {
            failure_threshold,
            window,
            open_for,
            state: State::Closed,
            failures: VecDeque::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn allow(&mut self, now: Instant) -> bool {
        match self.state {
            State::Closed => true,
            State::HalfOpen => false,
            State::Open { since } if now.duration_since(since) >= self.open_for => {
                self.state = State::HalfOpen;
                true
            }
            State::Open { .. } => false,
        }
    }

    pub fn on_success(&mut self) {
        if self.state == State::HalfOpen {
            self.state = State::Closed;
            self.failures.clear();
        }
    }

    pub fn on_failure(&mut self, now: Instant) {
        match self.state {
            State::Closed => {
                self.failures.push_back(now);
                self.prune(now);
                if self.failures.len() >= self.failure_threshold {
                    self.open(now);
                }
            }
            State::HalfOpen => self.open(now),
            State::Open { .. } => {}
        }
    }

    fn open(&mut self, now: Instant) {
        self.state = State::Open { since: now };
        self.failures.clear();
    }

    fn prune(&mut self, now: Instant) {
        while let Some(oldest) = self.failures.front() {
            if now.duration_since(*oldest) > self.window {
                self.failures.pop_front();
            } else {
                break;
            }
        }
    }
}

pub fn counts_as_failure(status: u16) -> bool {
    status == 429 || (500..600).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(30);
    const OPEN_FOR: Duration = Duration::from_secs(30);

    fn breaker() -> CircuitBreaker {
        CircuitBreaker::new(3, WINDOW, OPEN_FOR)
    }

    #[test]
    fn stays_closed_below_threshold() {
        let now = Instant::now();
        let mut breaker = breaker();

        breaker.on_failure(now);
        breaker.on_failure(now);

        assert_eq!(breaker.state(), State::Closed);
        assert!(breaker.allow(now));
    }

    #[test]
    fn opens_at_threshold_and_rejects_calls() {
        let now = Instant::now();
        let mut breaker = breaker();

        for _ in 0..3 {
            breaker.on_failure(now);
        }

        assert_eq!(breaker.state(), State::Open { since: now });
        assert!(!breaker.allow(now));
    }

    #[test]
    fn failures_outside_the_window_do_not_open() {
        let start = Instant::now();
        let mut breaker = breaker();

        breaker.on_failure(start);
        breaker.on_failure(start);
        breaker.on_failure(start + WINDOW + Duration::from_secs(1));

        assert_eq!(breaker.state(), State::Closed);
    }

    #[test]
    fn half_open_admits_one_probe_after_open_duration() {
        let start = Instant::now();
        let mut breaker = breaker();
        for _ in 0..3 {
            breaker.on_failure(start);
        }

        assert!(!breaker.allow(start + OPEN_FOR - Duration::from_millis(1)));
        assert!(breaker.allow(start + OPEN_FOR));
        assert_eq!(breaker.state(), State::HalfOpen);
        assert!(!breaker.allow(start + OPEN_FOR));
    }

    #[test]
    fn successful_probe_closes_the_breaker() {
        let start = Instant::now();
        let mut breaker = breaker();
        for _ in 0..3 {
            breaker.on_failure(start);
        }
        breaker.allow(start + OPEN_FOR);

        breaker.on_success();

        assert_eq!(breaker.state(), State::Closed);
        assert!(breaker.allow(start + OPEN_FOR));
    }

    #[test]
    fn failed_probe_reopens_the_breaker() {
        let start = Instant::now();
        let mut breaker = breaker();
        for _ in 0..3 {
            breaker.on_failure(start);
        }
        let probe_at = start + OPEN_FOR;
        breaker.allow(probe_at);

        breaker.on_failure(probe_at);

        assert_eq!(breaker.state(), State::Open { since: probe_at });
        assert!(!breaker.allow(probe_at));
    }

    #[test]
    fn classifies_rate_limits_and_server_errors_as_failures() {
        assert!(counts_as_failure(429));
        assert!(counts_as_failure(500));
        assert!(counts_as_failure(503));
        assert!(!counts_as_failure(200));
        assert!(!counts_as_failure(400));
        assert!(!counts_as_failure(401));
    }
}
