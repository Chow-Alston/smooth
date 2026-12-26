use crate::app::{App, Tick};
use crate::state::*;
use crate::views::topic;
use smooth_core::alarm::{falls, Alarm, Remind};
use smooth_core::config::Island;
use smooth_core::date::{clock, minutes, span, Date};
use smooth_core::i18n::{capital, long_date, tr};
use smooth_core::quickadd;
use smooth_platform::util::{self, sound};
use std::time::{Duration, Instant};

pub const NOTICE: Duration = Duration::from_secs(60);
pub const SNOOZE: i64 = 10;
pub const MORE: i64 = 10;
const RINGS: Duration = Duration::from_secs(300);
const RINGS_IN_GAMES: Duration = Duration::from_secs(30);
const MISSED: Duration = Duration::from_secs(300);
const REMINDER: Duration = Duration::from_secs(24);

pub fn session_name(s: Session) -> &'static str {
    match s {
        Session::Lock => tr("Lock"),
        Session::Sleep => tr("Sleep"),
        Session::SignOut => tr("Sign out"),
        Session::Restart => tr("Restart"),
        Session::ShutDown => tr("Shut down"),
    }
}

impl App {
    fn silent(&self) -> bool {
        self.run.hands_off || self.run.trial
    }
    fn uncover(&mut self) {
        if matches!(self.panel(), Some(What::Start | What::Clips | What::Code | What::Update)) {
            self.close(true);
        }
        self.show_urgent();
    }
    fn show_urgent(&self) {
        if self.game {
            let gone = !self.st.urgent();
            self.screens.iter().for_each(|s| s.vanish(gone));
        }
    }
    fn urgent_changed(&mut self) {
        self.show_urgent();
        self.dirty |= topic::TIMER | topic::PILL | topic::TURN;
    }
    fn missed(&mut self, at: i64, label: &str) {
        let at = self.st.clock(minutes(at));
        self.say(tr("Missed alarm"), format!("{at}  {label}").trim());
    }
    pub fn alarm_act(&mut self, a: Act, monitor: isize) {
        match a {
            Act::AlarmAdd(text) => {
                if self.add_alarm(&text) {
                    self.open(What::Widget(Island::Alarms), Some(monitor), None);
                }
            }
            Act::AlarmOpen(i) => {
                self.st.alarm_open = (self.st.alarm_open != Some(i)).then_some(i);
                self.dirty |= topic::TURN;
            }
            Act::AlarmToggle(i) => self.change_alarm(i, |a| a.on ^= true),
            Act::AlarmDay(i, d) => self.change_alarm(i, |a| (a.days, a.on) = (a.days ^ 1 << d, true)),
            Act::AlarmDelete(i) => {
                if i < self.st.alarms.list.len() {
                    self.st.alarms.list.remove(i);
                }
                self.st.alarm_open = None;
                self.alarms_changed();
            }
            Act::RingStop => {
                self.ring_stop();
            }
            Act::RingSnooze => self.ring_snooze(),
            Act::Later(secs) => {
                self.plan(secs);
                if self.panel() != Some(&What::Widget(Island::Shutdown)) {
                    self.open(What::Widget(Island::Shutdown), Some(monitor), None);
                }
            }
            Act::LaterKind(s) => {
                self.st.later_act = s;
                self.dirty |= topic::TIMER | topic::TURN;
            }
            Act::LaterMore => self.plan_more(),
            Act::LaterStop => self.plan_stop(),
            _ => {}
        }
    }
    pub fn alarms_changed(&mut self) {
        self.unsaved.alarms = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS | topic::TURN;
    }

    pub fn ring_what_is_due(&mut self) {
        let now = self.st.now;
        let (passed, due) = self.st.alarms.pass(now);
        let usual = self.st.cfg.alerts.remind;
        let own = self.st.own.iter().map(|e| (e.start, &e.title, e.remind));
        let feeds = self.st.events.iter().filter(|e| !e.all_day).map(|e| (e.start, &e.title, Remind::Usual));
        let mut soon: Vec<(i64, String)> = own.chain(feeds).filter(|(start, _, r)| r.at(*start, usual).is_some_and(|t| falls(t, &passed))).map(|(start, title, _)| (start, title.clone())).collect();
        soon.sort();
        if due.is_empty() && soon.is_empty() {
            return;
        }
        self.alarms_changed();
        if let Some((start, _)) = soon.first().cloned() {
            let titles: Vec<String> = soon.into_iter().map(|s| s.1).collect();
            self.remind(start, &titles.join(", "));
        }
        let (late, fresh): (Vec<_>, Vec<_>) = due.into_iter().partition(|d| d.late);
        if let Some(d) = late.first() {
            self.missed(d.at, &d.label);
        }
        if let Some(d) = fresh.first() {
            let labels: Vec<&str> = fresh.iter().map(|d| d.label.as_str()).filter(|l| !l.is_empty()).collect();
            self.ring(labels.join(", "), d.at);
        }
    }
    fn remind(&mut self, start: i64, title: &str) {
        let (now, day) = (self.st.now, Date::of(start));
        let all_day = minutes(start) == 0;
        let lead = match day.days() - Date::of(now).days() {
            0 if all_day => tr("Today").to_string(),
            0 if start <= now => tr("now").to_string(),
            0 => tr("in {}").replace("{}", &span(start - now)),
            1 => tr("Tomorrow").to_string(),
            _ => long_date(day),
        };
        let at = if all_day { String::new() } else { format!(", {}", clock(minutes(start), self.st.h24())) };
        self.say(title, &format!("{}{at}", capital(&lead)));
        if let Some(t) = &mut self.st.toast {
            t.note.app = tr("Reminder").into();
            t.to = To::Day(day);
            t.until += REMINDER;
        }
        if !self.silent() {
            sound::remind();
        }
    }
    fn ring(&mut self, label: String, at: i64) {
        let long = if self.game { RINGS_IN_GAMES } else { RINGS };
        self.st.snoozed = None;
        crate::uia::announce(self, &format!("{} {label}", tr("Alarm")));
        self.st.ring = Some(Ring { label, at, until: Instant::now() + long });
        if !self.silent() {
            sound::ring();
        }
        self.uncover();
        self.dirty |= topic::TIMER | topic::PILL | topic::TURN;
    }
    pub fn ring_stop(&mut self) -> Option<Ring> {
        let was = self.st.ring.take();
        sound::stop();
        self.urgent_changed();
        was
    }
    pub fn ring_snooze(&mut self) {
        if let Some(r) = self.ring_stop() {
            self.st.snoozed = Some(Ring { until: Instant::now() + Duration::from_secs(SNOOZE as u64 * 60), at: util::local_now() + SNOOZE * 60, ..r });
        }
    }
    pub fn ring_tick(&mut self) {
        let now = Instant::now();
        if self.st.ring.as_ref().is_some_and(|r| r.until <= now) {
            if let Some(r) = self.ring_stop() {
                self.missed(r.at, &r.label);
            }
        }
        if let Some(r) = self.st.snoozed.take_if(|r| r.until <= now) {
            self.ring(r.label, r.at);
        }
    }

    pub fn add_alarm(&mut self, text: &str) -> bool {
        let Some((minutes, days, label)) = quickadd::alarm(text) else { return false };
        let list = &mut self.st.alarms.list;
        list.push(Alarm { minutes, days, label, on: true, since: util::local_now() });
        list.sort_by_key(|a| a.minutes);
        self.st.alarm_open = None;
        self.alarms_changed();
        true
    }
    pub fn change_alarm(&mut self, i: usize, f: impl FnOnce(&mut Alarm)) {
        if let Some(a) = self.st.alarms.list.get_mut(i) {
            f(a);
            a.since = util::local_now();
        }
        self.alarms_changed();
    }

    pub fn plan(&mut self, secs: i64) {
        self.st.later = Some(Later { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), warned: false });
        self.cancel(Tick::Later);
        self.urgent_changed();
    }
    pub fn plan_more(&mut self) {
        if let Some(l) = &mut self.st.later {
            l.ends = l.ends.max(Instant::now()) + Duration::from_secs(MORE as u64 * 60);
            l.total = l.left().as_secs() as i64;
            l.warned = false;
        }
        self.cancel(Tick::Later);
        self.urgent_changed();
    }
    pub fn plan_stop(&mut self) {
        self.st.later = None;
        self.urgent_changed();
    }
    pub fn plan_tick(&mut self) {
        let act = self.st.later_act;
        let Some(l) = &mut self.st.later else { return };
        let left = l.left();
        if l.ends.elapsed() > MISSED {
            self.plan_stop();
            self.say(tr("The planned moment has passed"), session_name(act));
            return;
        }
        if left.is_zero() && l.warned {
            self.plan_stop();
            if self.silent() {
                self.say(session_name(act), tr("Only a trial: nothing happens"));
            } else {
                self.session(act);
            }
            return;
        }
        if left <= NOTICE && !l.warned {
            l.warned = true;
            if left.is_zero() {
                l.ends = Instant::now() + NOTICE;
            }
            if !self.silent() {
                sound::remind();
            }
            crate::uia::announce(self, session_name(act));
            self.uncover();
            self.dirty |= topic::TURN;
        }
        self.dirty |= topic::TIMER | topic::PILL;
    }
    pub fn plan_wakes(&mut self) {
        if let Some(l) = &mut self.st.later {
            l.warned = false;
        }
        self.after(Tick::Later, 0);
    }

    pub fn schedule(&mut self) {
        if let Some(l) = &self.st.later {
            let left = l.left();
            let seen = matches!(self.panel(), Some(What::Widget(Island::Shutdown)));
            let ms = if seen || left <= NOTICE { left.subsec_millis() as u64 } else { (left.as_millis() % 60_000) as u64 };
            self.after(Tick::Later, if left.is_zero() { 1 } else { ms + 2 });
        }
        if let Some(t) = [&self.st.ring, &self.st.snoozed].into_iter().flatten().map(|r| r.until).min() {
            self.at(Tick::Ring, t);
        }
    }
}
