use super::*;

const LOOKS: (u64, u64) = (50, 400);

fn step_aside_game(enabled: bool, was_game: bool, covered: bool, front_is_game: bool, front_is_shell_overlay: bool) -> bool {
    enabled && (covered && front_is_game || was_game && front_is_shell_overlay)
}

fn in_sight<'a>(wins: &'a [wins::Win], behind: &'a [isize]) -> impl Iterator<Item = &'a wins::Win> {
    wins.iter().filter(|w| !w.minimized && !behind.contains(&w.hwnd) && !wins::elsewhere(w.hwnd))
}

impl App {
    pub(super) fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    pub fn unfold(&mut self, h: isize) {
        let out = wins::minimized(h) && wins::place_of(util::hwnd(h)).is_some_and(|seen| self.genie(h, seen, Way::Out));
        if !out {
            wins::activate(h);
        }
    }
    pub fn pull_up(&mut self, h: isize) {
        let out = self.behind(h) && wins::place_of(util::hwnd(h)).is_some_and(|seen| self.genie(h, seen, Way::Out));
        if !out {
            self.unfold(h);
        }
    }
    fn behind(&self, h: isize) -> bool {
        let place = |h: isize| wins::place_of(util::hwnd(h));
        let Some(a) = place(h).filter(|_| h != self.st.active && !wins::minimized(h)) else { return false };
        let over = |b: Rect| a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
        self.st.wins.iter().take_while(|w| w.hwnd != h).any(|w| !w.minimized && place(w.hwnd).is_some_and(over))
    }
    pub fn genie(&mut self, h: isize, seen: Rect, way: Way) -> bool {
        if !genies(&self.st.cfg) || self.game {
            return false;
        }
        let Some(app) = self.st.owner.get(&h) else { return false };
        self.calm_window(h);
        let time = self.motion.area(Area::Minimise).genie();
        let on = util::monitor_at(seen.cx() as i32, seen.cy() as i32);
        self.screens.iter_mut().find(|s| s.m.id == on).is_some_and(|s| s.genie(&self.st, time, h, seen, app, way))
    }
    pub(super) fn aim(&self) {
        let to_icon = !genies(&self.st.cfg);
        let ours = to_icon && self.st.cfg.general.replace_taskbar && !self.run.trial && self.visible && !self.game;
        let at = |w: &wins::Win| {
            let monitor = if self.st.cfg.bar.all_screens { w.monitor } else { self.st.main };
            let icon = self.screens.iter().find(|s| s.m.id == monitor)?.icon(self.st.owner.get(&w.hwnd)?)?;
            Some((w.hwnd, icon))
        };
        win::aim(self.st.wins.iter().filter(|_| ours).filter_map(at).collect());
    }
    pub fn poke(&mut self, id: &str, p: Poke) {
        let p = if self.st.cfg.bar.hop { p } else { Poke::Up };
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.pages().try_for_each(|page| page.poke(cx, id, p)));
        }
    }
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    pub(super) fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    pub(super) fn activated(&mut self) {
        let front = wins::foreground();
        let h = wins::root_owner(front);
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        let own = self.st.wins.iter().any(|w| w.hwnd == front);
        smooth_core::tasks::used(&mut self.recent, if own { front } else { h });
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            if let Some(id) = self.st.owner.get(&h) {
                self.st.blinking.remove(id);
            }
            self.dirty |= topic::APPS;
            self.keep_look();
        }
        self.used.0 = self.st.owner.get(&h).map(|id| self.st.profile(id).map_or(id, |p| &p.app).clone()).unwrap_or_default();
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            let search = &self.st.cfg.search;
            jobs::apps(&self.link, search.folders && search.apps_as == AppsAs::List);
        }
    }
    pub(super) fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }

    pub(super) fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps, &shared);
        let bar = st.cfg.bar.pins.as_deref().map(mend);
        let mut start = st.cfg.bar.start_pins.clone();
        if let Some(pins) = &mut start {
            pins.mend(|id| smooth_core::tasks::mend_pin(id, &st.shortcuts, &apps, &shared));
        }
        let mut spaces = st.cfg.spaces.clone();
        for a in spaces.list.iter_mut().flat_map(|s| &mut s.apps) {
            a.app = mend(std::slice::from_ref(&a.app)).remove(0);
        }
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins, c.spaces) = (bar, start, spaces));
    }

    pub(super) fn still(&mut self) {
        let on = genies(&self.st.cfg) && !self.run.hands_off;
        let now: HashSet<isize> = self.st.wins.iter().filter(|_| on).map(|w| w.hwnd).collect();
        now.difference(&self.still).for_each(|h| wins::animates(*h, false));
        self.still.difference(&now).for_each(|h| wins::animates(*h, true));
        self.still = now;
        let wins = &self.st.wins;
        for s in &mut self.screens {
            s.kept.retain(|h, _| on && wins.iter().any(|w| w.hwnd == *h && w.minimized));
        }
        self.keep_look();
    }
    fn calm_window(&self, h: isize) {
        if self.still.contains(&h) {
            wins::animates(h, false);
        }
    }
    fn keep_look(&mut self) {
        let front = self.st.wins.iter().find(|w| w.hwnd == self.st.active && !w.minimized);
        let front = front.filter(|_| genies(&self.st.cfg) && !self.game).map(|w| (w.hwnd, w.monitor));
        if let Some((h, _)) = front {
            self.calm_window(h);
        }
        for s in &mut self.screens {
            s.watch(front.filter(|f| f.1 == s.m.id).map(|f| f.0));
        }
    }
    pub(super) fn pin_dropped(&mut self, all: &[smooth_core::tasks::Shortcut], after: Option<&str>) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let mut ids: Vec<String> = vec![];
        for id in all.iter().map(|s| smooth_core::tasks::stands_for(s, &apps, &shared)) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        smooth_core::tasks::put(&mut st.order, &ids, after);
        let pins = st.order.iter().filter(|o| ids.contains(o) || st.pins().contains(o)).cloned().collect();
        self.set(|c| {
            c.bar.pins = Some(pins);
            c.bar.hidden_apps.retain(|h| !ids.contains(h));
        });
    }

    pub fn windows(&mut self) {
        let (on_bar, in_switcher) = wins::all_desktops();
        let all = self.lister.list(on_bar || in_switcher);
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let shared = shared(&st.apps);
        let pins = st.pins().to_vec();
        let mut owner = HashMap::new();
        for (w, _) in &all {
            let was = st.owner.get(&w.hwnd).map_or("", |o| o);
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let mut profile = |app: &str| {
                if smooth_core::tasks::is_profile(&w.aumid, app) && !st.profiles.contains_key(&w.aumid) {
                    st.profiles.extend(wins::profile(w.hwnd, app).map(|p| (w.aumid.clone(), p)));
                }
                st.profiles.contains_key(&w.aumid)
            };
            let id = own.unwrap_or_else(|| {
                let app = match smooth_core::tasks::match_window(&w.aumid, &w.exe, &w.title, was, &apps, &shared) {
                    Some(i) if profile(apps[i].0) => &w.aumid,
                    Some(i) => apps[i].0,
                    None if !w.exe.is_empty() => &w.exe,
                    None => &w.aumid,
                };
                smooth_core::tasks::pinned_as(app, &pins, &st.shortcuts).to_string()
            });
            owner.insert(w.hwnd, id);
        }
        let left_out = smooth_core::tasks::left_out(all.iter().map(|(w, aside)| (owner[&w.hwnd].as_str(), *aside)));
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        let list: Vec<wins::Win> = all.into_iter().filter(|(w, aside)| smooth_core::tasks::shown(&owner[&w.hwnd], *aside, &st.cfg.bar.always_show)).map(|w| w.0).collect();
        owner.retain(|h, _| list.iter().any(|w| w.hwnd == *h));
        st.away = list.iter().map(|w| w.hwnd).filter(|h| !on_bar && wins::elsewhere(*h)).collect();
        let pairs: Vec<(isize, String)> = list.iter().filter(|w| !st.away.contains(&w.hwnd)).map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let mut tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        if st.cfg.bar.recent > 0 {
            for t in smooth_core::tasks::opened(&tasks, &st.tasks) {
                st.closed.retain(|c| *c != t.id);
                st.closed.insert(0, t.id.clone());
            }
            let known = |id: &&str| st.apps.iter().any(|a| a.id == **id) && !st.cfg.bar.hidden_apps.iter().any(|h| h == *id);
            let lately = st.closed.iter().map(String::as_str).chain(st.screen.lately()).filter(known);
            tasks.extend(smooth_core::tasks::recent(&tasks, lately, st.cfg.bar.recent.into()));
        }
        for t in smooth_core::tasks::opened(&st.tasks, &tasks).filter(|t| t.id.contains(":\\") && st.icons.borrow().contains_key(&t.id)) {
            self.to.loader.load(t.id.clone(), t.windows.first().copied());
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        if left_out != st.left_out {
            st.left_out = left_out;
            self.dirty |= topic::VIEW;
        }
        st.attention.retain(|h| owner.contains_key(h));
        st.badges.retain(|h, _| wins::exists(*h));
        st.opened.retain(|h| owner.contains_key(h));
        let new: Vec<isize> = list.iter().rev().map(|w| w.hwnd).filter(|h| !st.opened.contains(h)).collect();
        st.opened.extend(&new);
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.keep_places(&new);
        self.recent.retain(|h| wins::exists(*h));
        self.activated();
        if matches!(self.panel(), Some(What::Windows(id)) if !self.st.owner.values().any(|o| o == id)) {
            self.close(!self.soft);
        }
        if self.panel() == Some(&What::Widget(Island::Apps)) {
            let sh = &self.gfx.shared;
            if self.screens.iter().any(|s| s.m.id == self.st.monitor && !crate::layout::more_apps(&self.st, sh, s.ctx)) {
                self.close(!self.soft);
            }
        }
        if let Some(p) = &self.passing {
            let asks = |w: &&wins::Win| if w.minimized { wins::is_consent(w.hwnd) } else { !p.known.contains(&w.hwnd) };
            let h = self.st.wins.iter().find(asks).map(|w| w.hwnd);
            if let Some(h) = h {
                self.pass_to(h);
            }
        }
        self.seat_new();
        self.tile_new();
        self.windows_changed();
        self.still();
    }
    pub(super) fn is_game(&self, exe: &str) -> bool {
        exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(exe)
    }

    pub fn look_around(&mut self) {
        let foreground = wins::foreground();
        let front = if self.game && self.panel().is_some() && self.before != 0 && self.screens.iter().any(|s| s.input == foreground) { self.before } else { foreground };
        let mut covered: Vec<isize> = vec![];
        let behind = wins::behind_desktop();
        let scaled = wins::scaled();
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.hide_on(s.m.id) == Hide::Covered && in_sight(&self.st.wins, &behind).any(reaches) {
                self.reached.push(s.m.id);
            }
            let top = in_sight(&self.st.wins, &behind).find(|w| w.monitor == s.m.id).map(|w| w.hwnd);
            if self.xbox
                || scaled.contains(&s.m.id)
                || [Some(front).filter(|h| !behind.contains(h)), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id) && !wins::lies_over(h, s.input))
            {
                covered.push(s.m.id);
            }
        }
        for s in &mut self.screens {
            let filled = self.st.cfg.bar.backing == Backing::Filled && !covered.contains(&s.m.id) && self.st.wins.iter().any(|w| !w.minimized && wins::fills(w.hwnd, s.m.id));
            if std::mem::replace(&mut s.filled, filled) != filled {
                self.dirty |= topic::VIEW;
            }
        }
        let front_is_game = !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let large = || wins::fullscreen(front).is_some() || scaled.contains(&wins::monitor_of(front));
            self.xbox || self.is_game(&exe) && large() || wins::game_running()
        };
        let front_is_shell_overlay = self.game && !front_is_game && wins::shell_overlay(front);
        let game = step_aside_game(self.st.cfg.games.step_aside, self.game, !covered.is_empty(), front_is_game, front_is_shell_overlay);
        let changed = game != self.game;
        if changed {
            self.game = game;
            if game {
                self.close(false);
                self.shut(false);
                self.take_keys();
                scroll::stop();
                self.heed_desktop();
            } else {
                self.take_over();
            }
            self.dirty |= topic::CLOCK;
        }
        for s in &mut self.screens {
            let there = matches!(s.edge, Edge::Top | Edge::Right) && self.st.hide_on(s.m.id) != Hide::Never;
            let on = there && self.st.wins.iter().any(|w| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.corner()));
            s.spare(&self.st, on);
        }
        if let Some(m) = self.revealed {
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None) || self.in_tray_menu();
            let wait = self.st.cfg.look.wait_of(Area::Bar) as u64;
            let again = wait.clamp(LOOKS.0, LOOKS.1);
            if near || busy {
                self.left = None;
                self.after(Tick::Look, again);
            } else {
                let gone = self.left.get_or_insert_with(Instant::now).elapsed().as_millis() as u64;
                match wait.saturating_sub(again + gone) {
                    0 => (self.revealed, self.left) = (None, None),
                    more => self.after(Tick::Look, more.min(again)),
                }
            }
        }
        let moved = std::mem::replace(&mut self.covered, covered) != self.covered;
        if self.game || changed || moved {
            self.leave_to_game();
        }
        let covers = |p: &Panel| matches!(p.what, What::Settings(_) | What::Storage) && self.covered.contains(&p.monitor) && wins::fullscreen(front) == Some(p.monitor);
        if self.shown.window.as_ref().is_some_and(covers) {
            self.shut(false);
        }
        self.aside();
    }
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = if self.game { taken(&self.covered, id) } else { self.covered.contains(&id) };
            let over = self.st.cfg.alerts.over_full;
            let told = self.st.notice(id).filter(|p| !full || matches!(p, Pill::Ring | Pill::Call | Pill::Later) || over && matches!(p, Pill::Toast | Pill::Code));
            if self.screens[n].told != told {
                self.screens[n].told = told;
                self.dirty |= topic::PILL;
            }
            if self.screens[n].keep_off(&self.st, full) {
                self.dirty |= topic::CLOCK;
            }
            let s = &self.screens[n];
            let away = full || self.st.hide_on(id) == Hide::Always || self.reached.contains(&id);
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, (self.st.cfg.look.wait_of(Area::Bar) as u64).clamp(LOOKS.0, LOOKS.1));
            }
            let called = away && !full && self.st.cfg.bar.on_alert && self.st.alerts(id) && !self.quiet();
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what) || self.st.apart() && matches!(p.what, What::Shot | What::Code));
            let window = self.shown.window.as_ref().is_some_and(|p| p.monitor == id);
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            let shot = panel == Some(false) && self.panel() == Some(&What::Shot);
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: called || panel == Some(false) && !shot || panel.is_none() && !window && menu,
                middle: self.screens[n].told.is_some() || panel == Some(true) || window || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(id, full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    pub(super) fn news(&self, monitor: isize, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let shot = st.shot.is_some_and(|s| s.until > now);
        let song = st.music().is_some() && st.song_until.is_some_and(|t| t > now);
        let hint = st.hint.as_ref().is_some_and(|h| h.until > now);
        let level = [st.volume_until, st.keyboard_until, st.light.map(|l| l.1)].into_iter().flatten().any(|t| t > now);
        let note = (!full || st.cfg.alerts.over_full) && st.tells(monitor) && (st.toast.as_ref().is_some_and(|t| !t.over(now)) || st.code_is_new());
        let told = || st.urgent() || note || !full && (shot || st.back.is_some() || st.talk.as_ref().is_some_and(|t| t.news > now));
        level || !full && (song || hint) || !st.apart() && told()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_behind_the_desktop_covers_nothing() {
        let win = |hwnd, minimized| wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, minimized, monitor: 1 };
        let all = [win(1, true), win(2, false), win(3, false)];
        let seen = |behind: &[isize]| in_sight(&all, behind).map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((seen(&[]), seen(&[2])), (vec![2, 3], vec![3]));
    }

    #[test]
    fn step_aside_survives_native_start_menu_until_focus_leaves() {
        assert!(step_aside_game(true, false, true, true, false));
        assert!(step_aside_game(true, true, true, false, true));
        assert!(step_aside_game(true, true, false, false, true));
        assert!(!step_aside_game(true, true, false, false, false));
        assert!(!step_aside_game(true, true, true, false, false));
        assert!(!step_aside_game(true, false, false, false, true));
        assert!(!step_aside_game(true, false, true, false, true));
        assert!(!step_aside_game(false, true, true, true, false));
        assert!(!step_aside_game(false, true, true, false, true));
    }
}
