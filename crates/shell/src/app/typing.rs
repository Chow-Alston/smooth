use super::*;

impl App {
    pub fn look_at_keyboard(&mut self) {
        let on = self.st.cfg.status.keyboard != Shows::Never && self.st.cfg.status.names_keyboard(&keyboard::ids());
        let seen = on && self.visible && !self.game;
        let two_ways = self.st.keyboard.layouts.iter().any(|l| smooth_core::keyboard::writes_two_ways(l.id));
        keys::LANGUAGE.store(seen as u8 + (seen && two_ways) as u8, Relaxed);
        if !on {
            if self.to.keyboard.take().is_some() {
                self.st.keyboard = Default::default();
                self.dirty |= topic::KEYBOARD;
            }
            return;
        }
        if seen {
            let window = if self.shown.menu.is_some() && self.before != 0 { self.before } else { wins::foreground() };
            self.ask_keyboard(keyboard::Ask::Look(window));
        }
    }
    fn ask_keyboard(&mut self, a: keyboard::Ask) {
        let to = self.to.keyboard.get_or_insert_with(|| keyboard::start(self.link.post(Msg::Keyboard)));
        let _ = to.send(a);
    }
    pub fn type_with(&mut self, window: isize, id: isize) {
        self.ask_keyboard(keyboard::Ask::Choose(window, id));
    }
    pub fn next_layout(&mut self, by: i32) {
        self.ask_keyboard(keyboard::Ask::Next(wins::foreground(), by));
    }
    pub(super) fn typed_with(&mut self, now: keyboard::Now) {
        let was = std::mem::replace(&mut self.st.keyboard, now);
        let now = &self.st.keyboard;
        if self.st.cfg.status.keyboard_pill && was.id != 0 && was.id != now.id && was.window == now.window {
            let name = now.layout().map_or(String::new(), |l| l.name.clone());
            self.st.hush();
            self.st.keyboard_until = Some(Instant::now() + Duration::from_millis(1500));
            crate::uia::announce(self, &name);
        }
        if self.st.keyboard.refused {
            self.say(tr("Keyboard language"), tr("That did not work"));
        }
        self.dirty |= topic::KEYBOARD;
    }
    pub(super) fn launch_key(&self) {
        let c = &self.st.cfg.search;
        let front = wins::foreground();
        let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
        let busy = c.launcher == LaunchKey::CtrlSpace && c.launcher_except.iter().any(|a| exe.rsplit('\\').next() == Some(&a.to_lowercase()));
        let key = match c.launcher {
            _ if self.run.trial || self.game || busy || self.is_game(&exe) => 0,
            LaunchKey::Off => 0,
            LaunchKey::CtrlSpace => keys::CTRL,
            LaunchKey::AltSpace => keys::ALT,
        };
        keys::LAUNCH.store(key, Relaxed);
    }
    pub(super) fn take_keys(&self) {
        let g = &self.st.cfg.general;
        let on = !self.run.trial && !self.game;
        self.launch_key();
        let win_only = !self.run.trial && self.game && g.win_key;
        keys::WIN_ONLY.store(win_only, Relaxed);
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::THEIR_START.store(self.st.cfg.search.windows_start, Relaxed);
        let alt_tab = !self.run.trial && g.alt_tab;
        keys::ALT_TAB.store(alt_tab, Relaxed);
        keys::SAME_APP.store(alt_tab && self.st.cfg.switcher.same_app, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        keys::SEARCH.store(g.search_key, Relaxed);
        keys::NOTES.store(on && self.st.cfg.home.notifications, Relaxed);
        let (spaces, tile, locks) = (self.st.cfg.spaces.keys(), self.st.cfg.tiling.key, self.st.cfg.pill.changes);
        keys::SPACES.store(if on { spaces } else { 0 }, Relaxed);
        keys::TILE.store(on && tile, Relaxed);
        keys::LOCKS.store(on && locks, Relaxed);
        if win_only || alt_tab || on && (g.win_key || g.media_keys || clips || locks || tile || spaces != 0 || self.st.cfg.search.launcher != LaunchKey::Off) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }
}
