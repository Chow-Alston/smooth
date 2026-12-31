use super::*;

const LOWERED: f32 = 0.25;
const FLING: f32 = 0.2;
const SLIDES: f32 = 4.0;
const FASTEST: f32 = 40.0;
const SLOWEST: f32 = 0.4;
const ROLLS: f32 = 0.9;
const PACE_OVER: f32 = 0.03;
const STOPPED: Duration = Duration::from_millis(60);

impl App {
    pub(super) fn begin_switch(&mut self, back: bool, same: bool) {
        use smooth_core::tasks::{begin, by_use, nearby};
        self.windows();
        self.switch_on = self.here();
        self.turned = 0;
        let st = &mut self.st;
        let everywhere = wins::all_desktops().1;
        let stacked: Vec<isize> = st.wins.iter().map(|w| w.hwnd).filter(|h| everywhere || !wins::elsewhere(*h)).collect();
        let mut list = by_use(&stacked, &self.recent);
        if same {
            let app = self.recent.first().and_then(|h| st.owner.get(h));
            list.retain(|h| app.is_some() && st.owner.get(h) == app);
        } else if st.cfg.switcher.this_screen {
            list = nearby(list, |h| st.wins.iter().any(|w| w.hwnd == h && w.monitor == self.switch_on));
        }
        let minimized = list.first().is_some_and(|h| wins::minimized(*h));
        st.selected = begin(&list, &self.recent, minimized, back);
        st.switch = Places::of(list.clone());
        self.switch_all = list;
        st.drafts.remove(&Field::Filter);
        self.after(Tick::Switcher, self.st.cfg.look.wait_of(Area::AltTab) as u64);
    }
    pub(super) fn choose(&mut self, by: isize) {
        let (n, now) = (self.st.switch.len(), Instant::now());
        let (slid, pace) = self.st.slide.map_or((0.0, 0.0), |s| s.at(now));
        let was = self.st.selected as f32 + slid;
        self.unpoint();
        if n > 0 {
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            let from = was - self.st.selected as f32;
            if self.st.in_cards() && self.panel() == Some(&What::Switcher) && from.abs() <= SLIDES {
                self.slide_home(from, pace, self.motion.of(&What::Switcher).coast());
            }
            self.dirty |= topic::VIEW;
        }
    }
    fn slide_home(&mut self, from: f32, pace: f32, on: Option<Spring>) {
        let now = Instant::now();
        let mut slide = Animated::new(from);
        slide.push(pace);
        slide.go(now, 0.0, on);
        self.st.slide = Some(slide).filter(|s| !s.settled(now));
    }
    pub(super) fn pulls(&self, n: usize, slot: Slot) -> bool {
        self.st.cfg.look.pull > 0.0 && self.st.in_cards() && self.screens[n].surface(slot).is_some_and(|s| s.what == What::Switcher)
    }
    fn cards_per(&self) -> Option<f32> {
        let card = self.screens.iter().find_map(|s| s.surface(Slot::Pop)?.page.out.fan.as_ref())?.card.0;
        (!self.st.switch.is_empty()).then_some(self.st.cfg.look.pull / (card * STRIDE))
    }
    pub(super) fn take_cards(&mut self, x: f32) {
        let now = Instant::now();
        let at = self.st.selected as f32 + self.st.slide.take().map_or(0.0, |s| s.value(now));
        self.switch_cursor = Some(self.pointer());
        self.st.swing = Swing { slid: 0.0, lift: 1.0, held: true };
        self.grab = Grab::Cards(Tug { from: x, at, last: (x, now), pace: 0.0 });
        self.dirty |= topic::VIEW;
    }
    pub(super) fn pull_cards(&mut self, n: usize, x: f32) {
        let (Some(per), count, now) = (self.cards_per(), self.st.switch.len(), Instant::now()) else { return };
        let Grab::Cards(p) = &mut self.grab else { return };
        let gone = (now - p.last.1).as_secs_f32();
        if gone > 0.0 {
            let new = (gone / PACE_OVER).min(1.0);
            p.pace += ((x - p.last.0) / gone - p.pace) * new;
            p.last = (x, now);
        }
        let (to, slid) = pulled(p.at, (x - p.from) * per, count);
        let lift = (1.0 - (to as f32 + slid - p.at).abs() / LOWERED).max(0.0);
        self.st.swing = Swing { slid, lift, held: true };
        if to != self.st.selected || lift == 0.0 && self.st.pointed.is_some() {
            self.st.selected = to;
            self.st.pointed = self.st.pointed.filter(|_| lift > 0.0);
            self.dirty |= topic::VIEW;
        } else if self.dirty & topic::VIEW == 0 {
            let to = self.st.swing;
            let _ = self.screens[n].with(&self.st, self.motion, Slot::Pop, |cx, s| s.each(cx, |_, p, _| p.swing(to)));
        }
    }
    pub(super) fn throw_cards(&mut self, p: Tug) {
        let (at, now) = (self.st.selected as f32 + self.st.swing.slid, Instant::now());
        self.unpoint();
        self.st.swing = Swing::default();
        self.dirty |= topic::VIEW;
        let Some(per) = self.cards_per() else { return };
        let pace = if now - p.last.1 < STOPPED { p.pace } else { 0.0 };
        let far = (pace * FLING * per).clamp(-SLIDES, SLIDES);
        let to = pulled(at, far, self.st.switch.len()).0;
        self.st.selected = to;
        let (from, pace) = (at - to as f32, -pace * per);
        let on = self.motion.of(&What::Switcher).coast().map(|s| match pace * from < 0.0 {
            true => Spring::new((pace / from).abs().clamp(s.omega * SLOWEST, s.omega), s.zeta.max(ROLLS)),
            false => s,
        });
        self.slide_home(from, pace.clamp(-FASTEST, FASTEST), on);
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && !self.switch_all.is_empty() {
            self.open(What::Switcher, Some(self.switch_on), None);
        }
    }
    pub(super) fn end_switch(&mut self, back: bool) {
        if self.panel() == Some(&What::Switcher) {
            self.close(back);
        } else {
            self.clear_switch();
        }
    }
    pub fn clear_switch(&mut self) {
        self.cancel(Tick::Switcher);
        keys::SWITCHING.store(false, Relaxed);
        self.st.switch = Places::default();
        (self.st.pointed, self.st.swing, self.st.slide) = (None, Swing::default(), None);
        self.switch_all.clear();
    }
    pub fn close_window(&mut self, h: isize) {
        if let Some(i) = self.st.switch.iter().position(|x| *x == h).filter(|_| !self.st.in_cards()) {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
        wins::close(h);
        self.after(Tick::Windows, 200);
    }
    pub fn keep_places(&mut self, new: &[isize]) {
        if !self.switch_all.is_empty() {
            self.switch_all.retain(|h| self.st.owner.contains_key(h));
            self.switch_all.extend(new);
            if self.switch_all.is_empty() {
                return self.end_switch(true);
            }
            let here = self.st.switch.iter().filter(|h| self.st.owner.contains_key(h));
            let now: Vec<isize> = here.chain(new.iter().filter(|h| self.fits(**h))).copied().collect();
            let was = self.st.switch.get(self.st.selected).copied();
            if self.st.switch.sync(&now) {
                self.st.slide = None;
                self.st.selected = self.st.switch.choice(was, self.st.selected);
                self.hover = self.hover.filter(|_| !self.st.in_cards());
                self.dirty |= topic::VIEW | topic::TURN;
            }
        }
        if let Some(Panel { what: What::Windows(id), monitor, .. }) = &self.shown.panel {
            let now: Vec<isize> = self.st.windows_on(id, *monitor).iter().map(|w| w.hwnd).collect();
            if self.st.previews.sync(&now) {
                self.dirty |= topic::APPS | topic::TURN;
            }
        }
    }
    pub(super) fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.end_switch(true),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN if self.st.in_cards() => return self.choose(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if let Some(h) = self.st.aimed() {
                    self.close_window(h);
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.pointed = None;
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let windows = &s.page.out.spots[..self.st.switch.len().min(s.page.out.spots.len())];
        let Some(here) = windows.get(self.st.selected).map(|s| s.r) else { return };
        let best = windows.iter().enumerate().filter(|(_, s)| (s.r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1.r).total_cmp(&d(&b.1.r))
        });
        if let Some((i, _)) = best {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn fits(&self, h: isize) -> bool {
        let (st, q) = (&self.st, self.st.draft(Field::Filter).trim());
        let Some(w) = st.wins.iter().find(|w| w.hwnd == h) else { return false };
        let app = st.owner.get(&h).map(|o| st.app_name(o)).unwrap_or_default();
        let mistaken = |o: String| score_exact(&o, &app).or(score_exact(&o, &w.title)).is_some();
        q.is_empty() || score(q, &app).or(score_exact(q, &w.title)).is_some() || other_layout(q).is_some_and(mistaken)
    }
    pub(super) fn filter_switcher(&mut self) {
        self.unpoint();
        self.st.switch = Places::of(self.switch_all.iter().filter(|h| self.fits(**h)).copied().collect());
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    pub(super) fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            let front = wins::foreground();
            if !self.screens.iter().any(|s| s.input == front) {
                self.before = front;
            }
            win::focus(h);
        }
    }
}
