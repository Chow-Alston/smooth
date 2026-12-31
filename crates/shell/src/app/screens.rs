use super::*;

const GIVE_BACK: u32 = 3;

impl App {
    pub(super) fn region(&mut self) {
        if std::mem::replace(&mut self.st.week, util::first_day()) != self.st.week {
            self.dirty |= topic::ALL;
        }
    }
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, sys.language));
        smooth_core::i18n::set_typed(&util::typed_languages());
        self.gfx.shared.set_locale(smooth_core::i18n::tag());
        self.region();
        let cfg = &self.st.cfg;
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c).map(|c| if dark { smooth_core::color::readable(c) } else { c }),
        };
        let accent = accent.unwrap_or(self.st.accent);
        self.motion = Tempo::new(&cfg.look, self.st.saving(), !self.st.moves());
        let round = cfg.bar.round_icons;
        self.st.colour(dark, accent);
        let dark = self.st.pal.dark;
        if self.st.cfg.look.pointer != smooth_core::config::Pointer::Windows || self.worn.is_some() {
            self.later(Tick::Pointer, 150);
        }
        if (crate::icons::LIGHT.swap(!dark, Relaxed) == dark) | (crate::icons::ROUND.swap(round, Relaxed) != round) {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.tray_pictures();
    }
    fn pictured(&self) -> bool {
        match self.st.cfg.look.glass {
            Glass::Wallpaper | Glass::Liquid => true,
            Glass::Live => !util::live_glass() || self.st.saving(),
            Glass::Solid => false,
        }
    }
    pub fn restyle(&mut self) {
        let (solid, pictured) = (self.st.solid(), self.pictured());
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| pictured);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let glass = self.pictured();
        let n = if glass || self.st.cfg.bar.zone(Island::Wallpaper).is_some() { self.screens.len() } else { 1 };
        let v = self.screens.iter().take(n).map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect();
        jobs::wallpaper(&self.link, v, glass.then_some(self.st.cfg.look.glass == Glass::Liquid), crate::live::picture(&self.st.cfg));
    }

    pub(super) fn monitors(&mut self) -> Vec<util::Monitor> {
        let all = util::monitors();
        let displays = Display::list(&all, &util::monitor_names());
        if self.st.displays != displays {
            self.st.displays = displays;
            self.dirty = topic::ALL;
        }
        match self.run.screens {
            0 => self.with_bar(&self.st.cfg).into_iter().map(|n| all[n].clone()).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    pub(super) fn with_bar(&self, c: &Config) -> Vec<usize> {
        c.bar.bars(&self.st.displays.iter().map(|d| d.key.as_str()).collect::<Vec<_>>())
    }
    pub(super) fn build(&mut self) -> Result<()> {
        self.st.hertz = smooth_platform::backdrop::hertz();
        self.screens.clear();
        let full = wins::fullscreen(wins::foreground());
        for m in self.monitors() {
            let game = self.game && taken(full.as_slice(), m.id);
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m, full == Some(m.id), game)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        self.st.bars = self.screens.iter().map(|s| s.m.id).collect();
        self.st.told_on = None;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        let _ = self.to.light.send(power::Cmd::Refresh);
        let _ = self.to.power.send(power::Pick::Refresh);
        Ok(())
    }
    pub(super) fn rebuild(&mut self) {
        self.st.hertz = smooth_platform::backdrop::hertz();
        let now = self.monitors();
        let same = now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| a.same_screen(&b.m));
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            for (s, m) in self.screens.iter_mut().zip(now) {
                s.m = m;
                s.check_strip(&self.st);
                s.settle(&self.st);
            }
            return;
        }
        self.start_over();
        self.after(Tick::Display, 2000);
    }
    pub fn start_over(&mut self) {
        self.end_peek();
        let (window, shift) = (self.shown.window.take(), self.shown.shift);
        self.shown = Shown { window, shift, ..Shown::default() };
        (self.hover, self.edge, self.pointer, self.focus, self.switch_cursor) = (None, None, None, None, None);
        self.st.keys = None;
        self.grab = crate::input::Grab::None;
        self.st.pin_drag = None;
        self.st.start_folder = None;
        self.cancel(Tick::StartGroup);
        self.st.tray_drag = None;
        self.gfx.recover();
        let built = self.build().is_ok();
        if let Some(w) = self.shown.window.as_mut().filter(|w| !self.screens.iter().any(|s| s.m.id == w.monitor)) {
            w.monitor = self.st.monitor;
        }
        if built {
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
        self.wear_again();
    }
    pub fn take_over(&mut self) {
        self.take_keys();
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            self.tray_hover.end();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
            self.st.badges.clear();
            self.st.progress.clear();
        }
        self.glide();
        self.heed_desktop();
        self.reserve();
    }
    pub(super) fn reserve(&mut self) {
        let c = &self.st.cfg;
        let follow = |h: Hide| h == Hide::Covered || h == Hide::Always && matches!(c.bar.edge, Edge::Top | Edge::Right);
        let followed = self.screens.iter().any(|s| follow(self.st.hide_on(s.m.id)));
        wins::FOLLOW.store(followed || c.bar.backing == Backing::Filled || c.look.glass == Glass::Liquid || genies(c), Relaxed);
        let on = c.bar.reserve_space && c.general.replace_taskbar && !self.run.trial && !self.xbox;
        for s in &mut self.screens {
            s.reserve(&self.st, on && self.st.hide_on(s.m.id) == Hide::Never);
        }
    }
    pub fn pointer(&self) -> (i32, i32) {
        match self.touched {
            _ if self.run.hands_off => self.last,
            Some((at, when)) if when.elapsed() < crate::input::RESTS => at,
            _ => self.guest.unwrap_or_else(util::cursor),
        }
    }
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.off_edge((x, y)))
    }
    pub(super) fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.along((x, y)))
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0)) && !s.spares(self.pointer())
    }
    pub(super) fn near(&self, s: &Overlay) -> bool {
        let on_it = s.edge.upright() && matches!(self.hover, Some((w, Slot::Bar(_), _)) if w == s.input);
        on_it || self.depth(s).is_some_and(|d| (d as f32) < (72.0 + self.st.cfg.bar.distance) * s.scale)
    }
    pub fn here(&self) -> isize {
        let (x, y) = self.guest.unwrap_or_else(util::cursor);
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }
}
