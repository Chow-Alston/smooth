use crate::date::{minutes, Date, DAY};
use serde::{Deserialize, Serialize};

pub const WEEK: u8 = 0b111_1111;
pub const WORKDAYS: u8 = 0b001_1111;
pub const WEEKEND: u8 = 0b110_0000;
const LATE: i64 = 600;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    pub minutes: i64,
    pub days: u8,
    pub label: String,
    pub on: bool,
    pub since: i64,
}

impl Alarm {
    pub fn once(&self) -> bool {
        self.days & WEEK == 0
    }
    pub fn next(&self, after: i64) -> Option<i64> {
        if !self.on {
            return None;
        }
        let after = if self.once() { self.since } else { after.max(self.since) };
        let day = Date::of(after);
        (0..=7).map(|i| day.add(i)).filter(|d| self.once() || self.days >> d.weekday() & 1 == 1).map(|d| d.at(self.minutes)).find(|t| *t > after)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub at: i64,
    pub label: String,
    pub late: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarms {
    pub list: Vec<Alarm>,
    pub seen: i64,
}

impl Alarms {
    pub fn next(&self, now: i64) -> Option<(i64, &Alarm)> {
        self.list.iter().filter_map(|a| Some((a.next(now)?, a))).filter(|(t, _)| *t > now).min_by_key(|(t, _)| *t)
    }
    pub fn pass(&mut self, now: i64) -> (std::ops::Range<i64>, Vec<Due>) {
        let from = self.seen.clamp(now - DAY, now);
        let mut due = vec![];
        for a in &mut self.list {
            let Some(at) = a.next(from).filter(|t| *t <= now) else { continue };
            if a.once() {
                a.on = false;
            }
            due.push(Due { at, label: a.label.clone(), late: now - at > LATE });
        }
        self.seen = now;
        (from.max(now - LATE)..now, due)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Remind {
    #[default]
    Usual,
    Never,
    Before(i64),
}

impl Remind {
    pub fn before(self, start: i64, usual: i64) -> Option<i64> {
        match self {
            Remind::Never => None,
            Remind::Before(m) => Some(m),
            Remind::Usual => (usual >= 0 && minutes(start) != 0).then_some(usual),
        }
    }
    pub fn at(self, start: i64, usual: i64) -> Option<i64> {
        self.before(start, usual).map(|m| start - m * 60)
    }
}

pub fn falls(at: i64, span: &std::ops::Range<i64>) -> bool {
    at > span.start && at <= span.end
}

#[cfg(test)]
mod tests {
    use super::*;
    const THURSDAY: Date = Date { y: 2026, m: 12, d: 24 };
    fn alarm(minutes: i64, days: u8, since: i64) -> Alarm {
        Alarm { minutes, days, label: "x".into(), on: true, since }
    }
    #[test]
    fn rings_next() {
        let noon = THURSDAY.at(720);
        assert_eq!(alarm(780, 0, noon).next(noon), Some(THURSDAY.at(780)));
        assert_eq!(alarm(450, 0, noon).next(noon), Some(THURSDAY.add(1).at(450)));
        assert_eq!(alarm(720, 0, noon).next(noon), Some(THURSDAY.add(1).at(720)));
        assert_eq!(alarm(450, WORKDAYS, noon).next(THURSDAY.add(1).at(600)), Some(THURSDAY.add(4).at(450)));
        assert_eq!(alarm(450, WEEKEND, noon).next(noon), Some(THURSDAY.add(2).at(450)));
        assert_eq!(alarm(450, 1 << 3, noon).next(noon), Some(THURSDAY.add(7).at(450)));
        assert_eq!(Alarm { on: false, ..alarm(780, WEEK, noon) }.next(noon), None);
    }
    #[test]
    fn rings_once_and_only_once() {
        let set = THURSDAY.at(420);
        let mut a = Alarms { list: vec![alarm(450, 0, set), alarm(450, WEEK, set)], seen: set };
        assert!(a.pass(THURSDAY.at(449)).1.is_empty());
        let due = a.pass(THURSDAY.at(450)).1;
        assert_eq!(due.len(), 2);
        assert!(due.iter().all(|d| d.at == THURSDAY.at(450) && !d.late));
        assert!(!a.list[0].on && a.list[1].on);
        assert!(a.pass(THURSDAY.at(450) + 1).1.is_empty());
        assert_eq!(a.next(THURSDAY.at(451)).map(|n| n.0), Some(THURSDAY.add(1).at(450)));
    }
    #[test]
    fn asleep_or_wrong_clock() {
        let set = THURSDAY.at(420);
        let mut a = Alarms { list: vec![alarm(450, WEEK, set)], seen: set };
        assert!(a.pass(THURSDAY.at(600)).1[0].late);
        assert!(a.pass(THURSDAY.at(500)).1.is_empty());
        let mut old = Alarms { list: vec![alarm(450, WEEK, 0)], seen: 0 };
        assert_eq!(old.pass(THURSDAY.at(455)).1.len(), 1);
        assert_eq!(old.pass(THURSDAY.add(30).at(100)).1.len(), 1);
    }
    #[test]
    fn reminders() {
        let start = THURSDAY.at(900);
        assert_eq!(Remind::Usual.at(start, 10), Some(THURSDAY.at(890)));
        assert_eq!((Remind::Usual.at(start, -1), Remind::Never.at(start, 10)), (None, None));
        assert_eq!(Remind::Usual.at(THURSDAY.at(0), 10), None);
        assert_eq!(Remind::Before(-540).at(THURSDAY.at(0), 10), Some(THURSDAY.at(540)));
        let mut a = Alarms { list: vec![], seen: THURSDAY.at(889) };
        let (span, _) = a.pass(THURSDAY.at(890));
        assert!(falls(THURSDAY.at(890), &span) && !falls(THURSDAY.at(889), &span) && !falls(THURSDAY.at(891), &span));
        assert!(!falls(THURSDAY.at(890), &a.pass(THURSDAY.at(891)).0));
    }
}
