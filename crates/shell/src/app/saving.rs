use super::*;

impl App {
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.changed(was);
    }
    fn changed(&mut self, was: Config) {
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.st.undo = None;
        self.unsaved.config = true;
        self.after(Tick::Save, if was.live.picture == now.live.picture { 400 } else { 0 });
        if was.search.files != now.search.files {
            self.later(Tick::Index, 0);
        }
        let other = was.general.language != now.general.language || was.bar.round_icons != now.bar.round_icons;
        if was.look != now.look || other {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.minimise != now.look.minimise {
                self.reserve();
                self.still();
            }
            if (was.look.glass, was.look.saving) != (now.look.glass, now.look.saving) {
                self.wallpaper();
            }
            match was.look.redress(&now.look) {
                _ if other => self.after(Tick::Restyle, 25),
                Redress::Never => {}
                Redress::AtRest => self.later(Tick::Restyle, REST),
                Redress::Now => self.after(Tick::Restyle, 25),
            }
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || self.with_bar(&was) != self.with_bar(&now) {
            let open = self.shown.panel.clone();
            self.start_over();
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            let hides: Vec<Hide> = self.st.displays.iter().map(|d| c.bar.hide_on(&d.key)).collect();
            (
                (hides, c.bar.hide, c.bar.backing, c.bar.reserve_space, g.replace_taskbar),
                (g.win_key, c.search.windows_start, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, g.search_key, c.home.notifications),
                (c.spaces.keys(), c.tiling.key, c.search.launcher),
            )
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        } else if was.pill.changes != now.pill.changes {
            self.take_keys();
        }
        if was.search.launcher_except != now.search.launcher_except {
            self.launch_key();
        }
        if was.reopen.mode != now.reopen.mode {
            self.keep_windows();
            if now.reopen.mode == Again::Off {
                self.forget_windows();
            }
        }
        if was.tiling != now.tiling {
            self.tiler = Tiler::default();
            self.after(Tick::Windows, 0);
        }
        if was.alerts.position != now.alerts.position {
            self.say(tr("Notifications appear here"), "");
        }
        if was.scroll != now.scroll {
            self.glide();
        }
        if was.look.desktop_menu != now.look.desktop_menu {
            self.heed_desktop();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        self.weather_changed(&was, &now);
        if was.pill.quiet != now.pill.quiet {
            media::quiet(&now.pill.quiet);
            let _ = self.to.media.send(media::Cmd::Sessions);
        }
        if was.alerts.downloads != now.alerts.downloads {
            os::downloads::stop();
            if now.alerts.downloads {
                os::downloads::watch(self.link.post(Msg::Downloaded));
            }
        }
        self.st.stash.most = Some(now.feeds.remember);
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            jobs::CALENDARS.next();
            self.later(Tick::Calendars, 0);
        }
        if now.reads_notifications() != self.to.notes.is_some() {
            self.to.notes(notify::Cmd::Stop);
            self.to.notes = now.reads_notifications().then(|| notify::start(self.link.post(Msg::Notes)));
            self.st.notes.retain(|n| crate::phone::is_ours(n.id));
            self.st.notes_denied = false;
        }
        self.phone_switched();
        self.share_switched(&was.share);
        if (was.alerts.calls, &was.alerts.call_apps) != (now.alerts.calls, &now.alerts.call_apps) {
            self.call_look();
        }
        if was.mail.accounts != now.mail.accounts {
            self.mail_switched();
        }
        self.banners();
        if was.bar.badges != now.bar.badges {
            if let Some(old) = self.to.badges.take() {
                let _ = old.send(notify::Cmd::Stop);
            }
            self.to.badges = now.bar.badges.then(|| badges::start(self.link.post(Msg::Numbers)));
            self.st.numbers.clear();
        }
        if was.status.keyboard != now.status.keyboard {
            self.look_at_keyboard();
        }
        if (was.search.folders, was.search.apps_as) != (now.search.folders, now.search.apps_as) {
            self.apps_at = None;
            self.refresh_apps();
        }
        if Maker::ALL.iter().any(|m| was.alerts.of(*m) != now.alerts.of(*m)) {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.watch_sources();
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
            self.later(Tick::Update, LOOK);
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            jobs::GITHUB.next();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps || was.bar.always_show != now.bar.always_show || was.bar.recent != now.bar.recent {
            self.windows();
        }
        if was.bar.hidden_devices != now.bar.hidden_devices {
            self.show_charges();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.adapter != now.bar.adapter {
            self.st.traffic.clear();
            self.later(Tick::Stats, 0);
        }
        let shows = |c: &Config, i| c.bar.zone(i).map(|_| (c.bar.disk, c.bar.gpu, c.bar.card.clone()));
        if [Island::Disk, Island::Gpu].into_iter().any(|i| shows(&now, i).is_some() && shows(&now, i) != shows(&was, i)) {
            self.looks = 0;
            self.later(Tick::Stats, 0);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify {
            self.after(Tick::Restyle, 0);
        } else if (was.bar.icon_size, was.bar.growth) != (now.bar.icon_size, now.bar.growth) {
            self.later(Tick::Restyle, REST);
        }
        if now.bar.zone(Island::Wallpaper).is_some() && was.bar.zone(Island::Wallpaper).is_none() {
            self.wallpaper();
        }
        let slid = was.look != now.look && was.look.redress(&now.look) != Redress::Now && was == (Config { look: was.look.clone(), ..now });
        self.dirty |= if slid { topic::VIEW } else { topic::ALL };
    }

    pub(super) fn watch_sources(&mut self) {
        let files: Vec<&String> = self.st.cfg.ai.sources.iter().filter(|s| !s.starts_with("https://")).collect();
        self.sources.retain(|w| files.contains(&&w.0));
        for f in files {
            if !self.sources.iter().any(|w| w.0 == *f) {
                self.sources.push((f.clone(), jobs::watch_source(&self.link, f)));
            }
        }
    }
    pub(super) fn reread(&mut self) {
        let path = file(CONFIG);
        if self.unsaved.config || written(&path) == self.config_at {
            return;
        }
        self.writer.finish();
        let at = written(&path);
        if at.is_none() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { return self.after(Tick::Reread, 1000) };
        self.config_at = at;
        if let Some(c) = Config::changed(&text) {
            self.set(|now| *now = c);
            self.unsaved.config = false;
            crate::live::keep(&self.st.cfg, Some(&self.writer));
        }
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let (st, to) = (&self.st, &self.writer);
        let mut ok = true;
        if u.config {
            ok &= st.cfg.text().and_then(|t| to.write(file(CONFIG), t.into_bytes(), |b| b)).is_ok();
            crate::live::keep(&st.cfg, Some(to));
        }
        if u.todos {
            ok &= to.save(file(TODOS), &st.todos).is_ok();
        }
        if u.own {
            ok &= to.save(file(OWN), &st.own).is_ok();
        }
        if u.alarms {
            ok &= store::save(&file("alarms.json"), &st.alarms).is_ok();
        }
        if u.stash {
            ok &= serde_json::to_vec(&st.stash).is_ok_and(|b| to.write(file(STASH), b, vault::seal).is_ok());
        }
        if u.commands {
            ok &= store::save(&file("commands.json"), &st.commands).is_ok();
        }
        if u.screen {
            ok &= to.save(file(SCREEN), &st.screen).is_ok();
        }
        if u.choices {
            ok &= to.save(file(CHOICES), &st.choices).is_ok();
        }
        if let Some(kept) = self.kept().filter(|_| u.session) {
            ok &= store::save(&file(smooth_core::session::FILE), kept).is_ok();
        }
        ok &= st.tools.save(&u, file);
        if !ok {
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }
    pub(super) fn not_saved(&mut self, path: &Path) {
        let u = &mut self.unsaved;
        match path.file_name().and_then(|n| n.to_str()) {
            Some(CONFIG) => u.config = true,
            Some(TODOS) => u.todos = true,
            Some(OWN) => u.own = true,
            Some(STASH) => u.stash = true,
            Some(SCREEN) => u.screen = true,
            Some(CHOICES) => u.choices = true,
            _ => return,
        }
        self.after(Tick::Save, 30_000);
    }
    pub fn save_now(&mut self) {
        self.save();
        self.writer.finish();
    }
}
