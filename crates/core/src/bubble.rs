use std::time::{Duration, Instant};

const TOGETHER: Duration = Duration::from_millis(400);
const GOES_ON: Duration = Duration::from_millis(1500);

#[derive(Debug, Default)]
pub struct Bubble {
    volume: Option<Instant>,
    window: Option<Instant>,
    taken: Option<Instant>,
}
impl Bubble {
    pub fn volume(&mut self, now: Instant) -> bool {
        self.volume = Some(now);
        self.take(now)
    }
    pub fn window(&mut self, now: Instant) -> bool {
        self.window = Some(now);
        self.take(now)
    }
    fn take(&mut self, now: Instant) -> bool {
        let within = |t: Option<Instant>, d| t.is_some_and(|t| now.saturating_duration_since(t) <= d);
        let ours = within(self.volume, TOGETHER) && within(self.window, TOGETHER) || within(self.taken, GOES_ON);
        if ours {
            self.taken = Some(now);
        }
        ours
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn whichever_comes_first() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && b.window(at(t, 40)));
        let mut b = Bubble::default();
        assert!(!b.window(t) && b.volume(at(t, 40)));
    }
    #[test]
    fn one_without_the_other() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && !b.volume(at(t, 100)));
        assert!(!b.window(at(t, 2000)) && !b.window(at(t, 2100)));
    }
    #[test]
    fn a_gesture_that_goes_on() {
        let t = Instant::now();
        let mut b = Bubble::default();
        b.window(t);
        assert!((0..20).all(|i| b.volume(at(t, 20 + i * 300))));
        assert!(b.window(at(t, 6500)));
        assert!(!b.window(at(t, 8500)), "that is something else");
    }
}
