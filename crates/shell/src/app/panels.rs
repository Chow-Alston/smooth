use super::*;

impl App {
    pub fn searches(&self) -> bool {
        self.st.emoji.is_none() && matches!(self.panel(), Some(What::Start | What::Launcher))
    }
    pub(super) fn refresh_search(&mut self) {
        if !self.searches() {
            return;
        }
        let q = self.st.query();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    pub fn front_panel(&self) -> Option<&Panel> {
        self.shown.panel.as_ref().or(self.shown.window.as_ref())
    }
    pub fn panel(&self) -> Option<&What> {
        self.front_panel().map(|p| &p.what)
    }
    pub fn window(&self) -> Option<&What> {
        self.shown.window.as_ref().map(|p| &p.what)
    }
    pub(super) fn begin(&mut self) {
        if self.shown.panel.is_none() {
            self.within = self.shown.window.is_some() && self.screens.iter().any(|s| s.input == wins::foreground());
        }
    }
    pub fn take_keyboard(&mut self, h: isize) {
        let front = wins::foreground();
        if self.run.hands_off {
            return;
        }
        if front == h {
            if self.before == 0 {
                self.before = self.st.active;
            }
            return;
        }
        if !self.screens.iter().any(|s| s.input == front) {
            self.before = front;
        }
        win::focus(h);
    }

    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        if matches!(self.grab, crate::input::Grab::Start { .. }) {
            win::capture(None);
            self.let_go();
        }
        if what != What::Start {
            self.st.start_folder = None;
        }
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        let stays = movable(&what);
        let own = if stays { self.shown.window.clone() } else { self.shown.panel.clone() };
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &own {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Widget(Island::Charge) if self.st.charges.iter().all(|d| d.percent.is_none()) || self.st.cfg.bar.zone(Island::Charge).is_none() => Island::Status,
            What::Widget(i) => *i,
            What::Weather | What::Calendar | What::Quick(_) => Island::Status,
            What::Start if floats(&self.st, &what) => Island::Apps,
            What::Windows(_) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if !floats(&self.st, &what) {
                return Some(s.resting(&self.st, island).or_else(|| s.resting(&self.st, Island::Pill)).unwrap_or_else(|| s.anchor(&self.st)));
            }
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let Some(bar) = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill))) else { return Some(s.anchor(&self.st)) };
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        let fresh = own.is_none_or(|p| p.what != what);
        if fresh {
            self.st.undo = None;
        }
        if let What::Windows(id) = &what {
            self.st.look_at(id, monitor);
        }
        let was = std::mem::take(&mut self.soft);
        self.begin();
        let p = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        if stays {
            (self.shown.panel, self.shown.window, self.within) = (None, p, false);
        } else {
            self.shown.panel = p;
        }
        self.cover();
        self.leave_to_game();
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.show_focus(None);
        self.set_field(None);
        self.st.drafts.remove(&Field::Settings);
        self.st.sought = None;
        if fresh {
            if what == What::Start {
                self.theirs.opened();
            }
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was || matches!(what, What::Settings(_)) {
            self.prepare(&what);
        }
        if what == What::Settings(Page::Feeds) {
            self.later(Tick::Place, 0);
        }
        self.dirty |= topic::VIEW;
        let switcher = what == What::Switcher;
        if !switcher || self.game || wins::fullscreen(wins::foreground()).is_some() || win::cursor_confined() {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                self.take_keyboard(h);
                if switcher && !self.run.hands_off && wins::foreground() == h {
                    win::release_cursor();
                    self.switch_cursor = Some(self.pointer());
                }
            }
        }
    }
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.begin();
        if let What::Windows(id) = &what {
            self.st.look_at(id, monitor);
        }
        self.shown.panel = Some(Panel { what, monitor, from });
        self.st.undo = None;
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    fn watch_tiles(&mut self, panel: Option<&What>) {
        let main = matches!(panel, Some(What::Quick(Quick::Main)));
        let has = |t| main && self.st.cfg.quick.tiles.contains(&t);
        let net = net::Watch { hotspot: has(Tile::Hotspot), vpn: has(Tile::Vpn) || matches!(panel, Some(What::Quick(Quick::Vpn))) };
        let devices = matches!(panel, Some(What::Quick(Quick::Bluetooth)));
        let was = std::mem::replace(&mut self.watched, (net, devices));
        if was.0 != net {
            let _ = self.to.net.send(net::Cmd::Watch(net));
        }
        if was.1 != devices {
            let _ = self.to.net.send(net::Cmd::WatchDevices(devices));
        }
    }
    pub(super) fn prepare(&mut self, w: &What) {
        self.watch_tiles(Some(w));
        self.st.mixer = false;
        if self.st.reads.is_none() && matches!(w, What::Clips | What::Shot | What::Home) {
            jobs::reads(&self.link);
        }
        if matches!(w, What::Quick(Quick::Main | Quick::Tray) | What::Widget(Island::Tray)) {
            tray::ask_again();
        }
        if self.window() != Some(&What::Storage) {
            self.leave_storage();
        }
        match w {
            What::Storage => self.open_storage(),
            What::Start | What::Launcher => {
                self.st.start_folder = None;
                self.st.emoji = None;
                self.st.launcher = *w == What::Launcher;
                if self.st.cfg.search.files {
                    self.to.index.send(index::Cmd::Look);
                }
                self.st.files_found = 0;
                self.st.sieve = Default::default();
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.st.can_hibernate = util::session::can_hibernate();
                self.st.open_folders.clear();
                self.st.user_picture = util::account_picture();
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.launcher {
                    jobs::programs(&self.link);
                } else if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Home | What::Calendar => {
                self.st.day = self.st.today();
                self.st.unfolded = None;
                self.st.now = util::local_now();
                (self.st.travel, self.st.bell) = (None, None);
            }
            What::Quick(q) => {
                let _ = self.to.power.send(power::Pick::Refresh);
                self.st.night = nightlight::on();
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        self.look_for_drives();
                        self.st.all_dark = util::all_dark();
                        let _ = self.to.net.send(net::Cmd::Refresh);
                        let _ = self.to.net.send(net::Cmd::Devices);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Weather => self.st.forecast = 0,
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::Alarms) => self.st.alarm_open = None,
            What::Widget(i) if Island::TOOLS.contains(i) => self.prepare_tool(*i),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(i) if i.meter() => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                self.set_field(None);
                self.forget_password();
                let c = &self.st.cfg;
                let seconds = c.alerts.brief().as_secs().to_string();
                for (f, t) in [
                    (Field::Name, &c.general.name),
                    (Field::Share(ShareField::Name), &c.share.name),
                    (Field::Words, &c.pill.words),
                    (Field::Engine, &c.search.own),
                    (Field::Github, &c.feeds.github),
                    (Field::Seconds, &seconds),
                ] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.space = None;
                self.st.monitors = util::monitors().into_iter().map(|m| m.name).collect();
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    pub fn close(&mut self, back: bool) {
        self.end_peek();
        if matches!(self.grab, crate::input::Grab::Start { .. }) {
            win::capture(None);
            self.let_go();
        }
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        self.cover();
        match p.what {
            What::Switcher => self.clear_switch(),
            What::Start => self.theirs.closed(),
            _ => {}
        }
        self.st.undo = None;
        self.st.start_folder = None;
        if !std::mem::take(&mut self.soft) {
            self.stop_typing();
        }
        self.watch_tiles(None);
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let within = std::mem::take(&mut self.within);
        self.hand_back(back && !within);
        self.leave_to_game();
    }
    pub fn shut(&mut self, back: bool) {
        if self.shown.panel.is_some() {
            return self.close(back);
        }
        self.close(back);
        let Some(p) = self.shown.window.take() else { return };
        self.leave_storage();
        (self.st.undo, self.st.only) = (None, None);
        self.stop_typing();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        self.hand_back(back);
        self.leave_to_game();
    }
    pub(super) fn cover(&mut self) {
        let on = self.panel() == Some(&What::Switcher);
        for s in &mut self.screens {
            s.cover(&self.st, on);
        }
    }
    pub(super) fn leave_to_game(&self) {
        for s in &self.screens {
            let on = |p: &Option<Panel>| p.as_ref().is_some_and(|p| p.monitor == s.m.id);
            let called = !self.soft && on(&self.shown.panel) || on(&self.shown.window);
            s.vanish(self.game && !called && taken(&self.covered, s.m.id));
        }
    }
    fn stop_typing(&mut self) {
        self.set_field(None);
        self.forget_password();
        self.show_focus(None);
    }
    fn hand_back(&mut self, back: bool) {
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) {
            let next = Some(self.before).filter(|w| wins::exists(*w)).or_else(|| self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd) && !wins::elsewhere(w.hwnd)).map(|w| w.hwnd));
            if let Some(w) = next {
                wins::activate(w);
            }
        }
        if self.shown.window.is_none() {
            self.before = 0;
        }
    }
    pub fn forget_password(&mut self) {
        (self.st.wifi_ask, self.st.wifi_open, self.st.wifi_forget) = (None, None, None);
        self.st.wifi_show = false;
        self.st.drafts.retain(|f, _| !f.secret());
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.show_focus(None);
            self.dirty |= topic::VIEW;
        }
    }
    pub fn leave_menu(&mut self) {
        self.close_menu();
        if self.shown.window.is_none() && (self.shown.panel.is_none() || self.soft) {
            self.hand_back(true);
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, from: Rect) {
        self.clear_tray_menu();
        jobs::DOCUMENTS.next();
        if let What::Menu(Menu::App(id) | Menu::One(id, _)) = &what {
            self.st.jumps = if self.st.cfg.bar.jumps { smooth_platform::jumps::read(id) } else { vec![] };
            if self.st.cfg.bar.jumps && !has_recent(&self.st.jumps) && self.st.app(id).is_some() && smooth_platform::apps::opens_files(id) {
                jobs::documents(&self.link, id.clone());
            }
        }
        if let What::Menu(Menu::App(id) | Menu::One(id, _)) = &what {
            self.st.in_tray = self.windows_behind(id).is_empty() && self.icon_behind(id).is_some();
        }
        if what == What::Menu(Menu::Fonts) {
            self.st.fonts = self.gfx.shared.families();
        }
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.show_focus(None);
        match what {
            What::Menu(Menu::Power) => self.st.can_hibernate = util::session::can_hibernate(),
            What::Menu(Menu::Adapter) => self.st.adapters = stats::adapters(),
            _ => {}
        }
        self.shown.menu = Some(Panel { what, monitor, from });
        self.dirty |= topic::VIEW;
        if let Some(h) = self.screen(monitor).map(|s| s.input) {
            self.take_keyboard(h);
        }
    }
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        let open = if movable(w) { &self.shown.window } else { &self.shown.panel };
        open.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)) | (What::Settings(_), What::Settings(_)))))
    }
}
