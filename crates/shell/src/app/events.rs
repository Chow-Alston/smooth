use super::*;

const ASK_OPEN: i64 = 60;

impl App {
    pub(super) fn tick(&mut self, t: Tick) {
        match t {
            Tick::StartGroup => self.arm_start_group(),
            Tick::Minute => {
                let was = std::mem::replace(&mut self.st.now, util::local_now());
                let was_day = was.div_euclid(86_400);
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.ring_what_is_due();
                if self.st.now.div_euclid(86_400) != was_day {
                    self.dirty |= topic::GITHUB;
                    if !self.st.cfg.feeds.github.is_empty() {
                        self.later(Tick::Github, 0);
                    }
                }
                self.power();
                self.look_at_keyboard();
                self.screen_time();
                crate::live::keep(&self.st.cfg, None);
                self.expire_clips();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Later => self.plan_tick(),
            Tick::Ring => self.ring_tick(),
            Tick::Watch => self.dirty |= topic::TOOLS,
            Tick::Clock => {
                self.st.now = util::local_now();
                self.dirty |= topic::SECOND;
                let into = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
                self.after(Tick::Clock, 1005 - into as u64);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.over()) {
                    self.timer_done();
                }
                let song = self.progress() || self.music_card();
                self.dirty |= topic::TIMER | if song { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                self.looks = self.looks.saturating_add(1);
                let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(i)) => Some(*i),
                    _ => None,
                };
                let (disk, gpu) = (self.shows(|i| i == Island::Disk), self.shows(|i| i == Island::Gpu));
                let (disks, card) = (widget == Some(Island::Disk), widget == Some(Island::Gpu));
                let ask = stats::Ask {
                    disks: disks || disk,
                    disk_activity: disks || disk && self.st.cfg.bar.disk == DiskShows::Activity,
                    adapter: self.st.cfg.bar.adapter.clone(),
                    gpu: card || gpu,
                    card: self.st.cfg.bar.card.clone(),
                    celsius: card || gpu && self.st.cfg.bar.gpu == GpuShows::Temperature,
                    top: match widget {
                        Some(Island::Memory) => Some(stats::By::Memory),
                        Some(Island::Cpu) => Some(stats::By::Cpu),
                        Some(Island::Gpu) => Some(stats::By::Gpu),
                        _ => None,
                    }
                    .map(|by| (by, self.st.wins.iter().map(|w| w.pid).collect())),
                };
                let _ = self.to.stats.send(Some(ask));
            }
            Tick::Song => {
                let t = self.next_track.take();
                self.track(t);
            }
            Tick::Pill => {
                let now = Instant::now();
                let held = matches!(self.hover, Some((_, Slot::Notice, _)));
                if let Some(t) = self.st.toast.as_mut().filter(|t| held && t.over(now)) {
                    t.until = Some(now + crate::clips::LINGER);
                }
                if self.st.toast.as_ref().is_some_and(|t| t.over(now)) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Banner => {
                if self.banner.missed() {
                    wins::let_banner();
                }
            }
            Tick::Level => self.level(),
            Tick::Rested => crate::uia::publish(self),
            Tick::Windows => {
                self.windows();
                self.look_around();
                self.launch_key();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.panel().is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                let own = self.screens.len() > 1 && self.st.cfg.bar.apps_on != AppsOn::Everywhere;
                if own && self.st.wins.iter().any(|w| wins::monitor_of(w.hwnd) != w.monitor) {
                    self.windows();
                }
                self.look_around();
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
                if self.to.keyboard.is_some() {
                    self.look_at_keyboard();
                }
                self.after(Tick::Look, self.pause());
            }
            Tick::Cover => taskbar::cover_again(),
            Tick::Tip => self.show_tip(),
            Tick::Peek => self.peek_now(),
            Tick::Keys if !matches!(self.grab, crate::input::Grab::None) => self.after(Tick::Keys, 140),
            Tick::Keys => {
                if let Some((monitor, width)) = self.over_music() {
                    self.st.keys = Some(Keys { monitor, width, hold: false });
                    self.dirty |= topic::PILL;
                }
            }
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                self.look_around();
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Guest => {
                self.guest = None;
                win::guest_left();
                for n in 0..self.screens.len() {
                    self.point(n, None);
                }
                self.look_around();
            }
            Tick::Hold => self.finger_held(),
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                if let Some(q) = self.st.files_wanted() {
                    if self.st.cfg.search.everything && !self.st.sifts() {
                        jobs::files(&self.link, q, Some(self.to.index.clone()));
                    } else {
                        self.to.index.find(q);
                    }
                }
            }
            Tick::Index if self.st.cfg.search.files => self.to.index.send(index::Cmd::Start),
            Tick::Index => self.to.index.send(index::Cmd::Stop),
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                } else {
                    self.forget_towns();
                }
            }
            Tick::Share => self.share_tick(),
            Tick::Rescan => {
                let cmd = match self.panel() {
                    Some(What::Quick(Quick::Wifi)) => net::Cmd::Scan,
                    Some(What::Quick(Quick::Bluetooth)) => net::Cmd::Devices,
                    _ => return,
                };
                let _ = self.to.net.send(cmd);
                self.after(Tick::Rescan, 10_000);
            }
            Tick::Weather => {
                let w = &self.st.cfg.weather;
                if w.here || w.town.is_some() {
                    self.after(Tick::Weather, 30 * 60_000);
                }
                self.ask_weather();
                if self.st.cfg.weather.here && self.st.place != Some(Fix::Refused) {
                    self.find_me(false);
                }
            }
            Tick::Lyrics => self.lyrics_ask(),
            Tick::Line => self.dirty |= topic::MEDIA,
            Tick::Place => self.look_for_place(),
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    let minutes = if self.st.cfg.bar.zone(Island::Github).is_some() { 15 } else { 60 };
                    self.after(Tick::Github, minutes * 60_000);
                }
            }
            Tick::Limits => {
                let open = self.panel() == Some(&What::Widget(Island::Ai));
                let by = match self.panel() {
                    Some(What::Widget(Island::Ai) | What::Settings(Page::Ai)) => Audience::Panel,
                    _ if self.shows(|i| i == Island::Ai) => Audience::Bar,
                    _ => Audience::Nobody,
                };
                jobs::limits(&self.link, &self.st.cfg.ai, by);
                let on_bar = self.st.cfg.bar.zone(Island::Ai).is_some();
                if self.st.cfg.ai.claude && self.st.claude_ready && (open || on_bar) {
                    jobs::ask_claude(&self.link, &self.st.cfg.ai, if open { ASK_OPEN } else { ASK });
                }
                self.after(Tick::Limits, if on_bar { 60_000 } else { 600_000 });
            }
            Tick::Agents => {
                Maker::ALL.into_iter().for_each(|by| self.look_at_agents(by));
                if self.st.cfg.alerts.any_agents() {
                    self.after(Tick::Agents, self.pause());
                }
            }
            Tick::Update => {
                if self.st.cfg.general.updates {
                    if !self.st.update.busy() {
                        crate::update::look(&self.link);
                    }
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Install => self.install_when_undisturbed(),
            Tick::Clean if self.st.update.busy() || self.updating.holds() => {}
            Tick::Clean => crate::update::clean(&crate::install::exe()),
            Tick::Wheel => self.watch_wheel(),
            Tick::Settle => self.settle_windows(),
            Tick::Remember => self.remember(),
            Tick::Save => self.save(),
            Tick::Reread => self.reread(),
            Tick::Restyle => self.restyle(),
            Tick::Settled if matches!(self.grab, crate::input::Grab::Slide(..)) => self.after(Tick::Settled, 300),
            Tick::Settled => {
                if let Some(size) = self.st.size.take() {
                    self.set(|c| c.general.size = size);
                }
                self.reserve();
                self.look_around();
            }
            Tick::Display => self.rebuild(),
            Tick::Pointer => self.wear_pointer(),
            Tick::Rooms if !taskbar::calm(Duration::from_millis(100)) => self.after(Tick::Rooms, 100),
            Tick::Rooms => self.rooms.follow(),
            Tick::Drives => self.look_for_drives(),
            Tick::Trim => {
                if self.panel().is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                let ours = self.screens.iter().any(|s| s.input == wins::foreground());
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_) | What::Widget(Island::Tray))) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
            Tick::Start => self.replace_start(),
            Tick::Answer => {
                if let Some((id, _)) = self.unanswered.take().filter(|u| u.1 == wins::foreground()) {
                    self.bring_any(&id);
                }
            }
            Tick::Blinks => {
                if self.blinks.rest(Instant::now()) {
                    self.after(Tick::Blinks, blink::REST.as_millis() as u64);
                }
                let blinks = &self.blinks;
                self.st.blinking.retain(|_, i| blinks.on(&(i.hwnd, i.uid)));
                self.dirty |= topic::APPS;
            }
        }
    }

    pub(super) fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                if on || self.screens.iter().any(|s| s.input != h && s.input == wins::foreground()) {
                    return;
                }
                if self.tray_click.is_some() {
                    return;
                }
                if !self.soft && self.shown.panel.as_ref().is_some_and(|p| p.what != What::Switcher) {
                    self.close(false);
                } else {
                    self.close_menu();
                }
                if self.shown.panel.is_none() && matches!(self.window(), Some(What::Settings(_) | What::Storage)) {
                    self.set_field(None);
                    self.show_focus(None);
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                if what == 0x14 {
                    self.wallpaper();
                }
                if what == SPI_SETCURSORS.0 {
                    self.wear_again();
                }
                if what == 0x2F && !self.run.trial {
                    self.later(Tick::Rooms, 200);
                }
                let dark = util::all_dark();
                if std::mem::replace(&mut self.st.all_dark, dark) != dark {
                    self.dirty |= topic::POWER;
                }
                let (look, contrast) = (util::system_look(), util::contrast());
                if (look, contrast) != (self.st.look, self.st.contrast) {
                    (self.st.look, self.st.contrast) = (look, contrast);
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.region();
                self.look_at_keyboard();
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Plugged => self.after(Tick::Drives, 500),
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                self.plan_wakes();
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
                self.phone_announce();
                self.share_announce();
                self.mail_wake();
                self.power();
                self.refresh_power();
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.look_at_keyboard();
                self.dirty |= topic::CLOCK;
                if on {
                    self.after(Tick::Display, 1500);
                    self.after(Tick::Look, 0);
                    if self.st.cfg.alerts.any_agents() {
                        self.after(Tick::Agents, 0);
                    }
                }
            }
            Ev::Power => {
                if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Saver(bit, on) => {
                let was = self.st.saving();
                self.st.saver = self.st.saver & !bit | if on { bit } else { 0 };
                if self.st.saving() != was {
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
            }
            Ev::Plan => {
                let _ = self.to.power.send(power::Pick::Refresh);
            }
            Ev::Brightness(v) => {
                let was = self.st.bright.replace(v);
                smooth_platform::indicator::told(v, was.is_some_and(|b| b != v));
                if matches!(self.panel(), Some(What::Quick(_))) && !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    let _ = self.to.light.send(power::Cmd::Refresh);
                }
                if was.is_none() {
                    self.dirty |= topic::VIEW;
                }
            }
            Ev::Explorer => {
                let now = taskbar::main_bar();
                if now != 0 && std::mem::replace(&mut self.explorer, now) != now {
                    smooth_platform::indicator::wake();
                    if !self.run.trial {
                        taskbar::cover_again();
                    }
                    for s in &mut self.screens {
                        s.forget_strip();
                    }
                    self.reserve();
                }
                self.after(Tick::Cover, 1500);
            }
            Ev::Strip => {
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
            }
            Ev::Ending => {
                self.screen_time();
                self.save_now();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Wallpaper) => self.wallpaper(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Todo(c) => self.todo_told(&c),
            Ev::Drop(h, load, at, files, pictures, text) => self.dropped(h, load, at, files, pictures, text),
            Ev::Drag(h, load, at) => self.dragged(h, load, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const REDRAW: u32 = 6;
        const FLASH: u32 = 0x8006;
        const LANGUAGE: u32 = 8;
        if code == LANGUAGE {
            return self.look_at_keyboard();
        }
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&self.st.icon_of(&id, h), Poke::Hop(LEAP));
                    self.flashes(&id);
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            let full = wins::fullscreen(wins::foreground());
            for s in self.screens.iter().filter(|s| full != Some(s.m.id)) {
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.stir();
        let only_words = code == REDRAW && self.st.owner.contains_key(&h);
        self.after(Tick::Windows, if only_words { 500 } else { 40 });
    }
    fn pause(&self) -> u64 {
        if self.visible {
            2000
        } else {
            30_000
        }
    }
    pub(super) fn look_for_drives(&self) {
        if self.st.cfg.quick.drives {
            jobs::drives(&self.link);
        }
    }
    pub(super) fn stir(&mut self) {
        self.screens.iter_mut().for_each(|s| s.stir());
    }
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
}
