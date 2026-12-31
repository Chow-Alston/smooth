use super::*;

const LEVEL: Duration = Duration::from_millis(1500);

impl App {
    pub(super) fn slide(&mut self, s: &Slide, r: Rect, thick: bool, x: f32) {
        let v = if thick { (x - r.x - r.h / 2.0) / (r.w - r.h) } else { (x - r.x) / r.w };
        self.slide_to(s, v.clamp(0.0, 1.0));
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    (x.volume, x.muted) = (v, false);
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                let all = self.st.cfg.quick.all_screens;
                for x in self.st.screens.iter_mut().filter(|x| all || x.monitor == *m) {
                    x.level = v;
                    let _ = self.to.light.send(smooth_platform::power::Cmd::Set(x.monitor, v));
                }
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = Look::THICKEST * v),
            Slide::Pointer => self.set(|c| c.look.pointer_size = 1.0 + (Look::POINTER_MOST - 1.0) * v),
            Slide::Knob(k) => self.set(|c| k.turn(c, v)),
            Slide::Pace(p) => self.set(|c| p.turn(c, v)),
            Slide::Wheel(d) => {
                let app = self.st.program.clone();
                self.set(|c| c.scroll.change(app.as_deref(), |f| d.turn(f, v)));
            }
            Slide::Rate => {
                let hertz = self.st.hertz;
                self.set(|c| c.live.turn(v, hertz));
            }
            Slide::Distance => self.set(|c| c.bar.distance = (Bar::DISTANCE_MAX * v).round()),
            Slide::Size => {
                self.st.size = Some(General::size_at(v));
                self.dirty |= topic::VIEW;
            }
            Slide::Growth => self.set(|c| c.bar.growth = ((Bar::GROWTH_MIN + (Bar::GROWTH_MAX - Bar::GROWTH_MIN) * v) * 20.0).round() / 20.0),
            Slide::Recent => self.set(|c| c.bar.recent = (Bar::RECENT_MAX as f32 * v).round() as u8),
            Slide::Shadows => self.set(|c| c.look.shadows = (v * 20.0).round() * 5.0),
            Slide::Corners => self.set(|c| c.look.corners = (v * 20.0).round() * 5.0),
            Slide::IconSize => self.set(|c| c.bar.icon_size = (Bar::ICON_SIZE_MIN + (Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN) * v).round()),
        }
    }
    pub(super) fn slide_end(&mut self, s: &Slide) {
        match (s, &self.st.track) {
            (Slide::Seek, Some(t)) => {
                let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(t.position));
            }
            (Slide::Distance | Slide::Size, _) => self.later(Tick::Settled, 300),
            (Slide::Volume, _) if self.st.cfg.quick.chime => {
                let _ = self.to.audio.send(audio::Cmd::Chime);
            }
            _ => {}
        }
    }

    pub(super) fn scroll_to(&mut self, n: usize, slot: Slot, y: f32) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.drag(cx, &what, y - s.rect.y)
        });
        self.rests();
    }
    pub(super) fn wheel(&mut self, h: isize, turn: win::Wheel, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        if self.st.in_cards() && self.panel() == Some(&What::Switcher) {
            self.turned -= turn.delta;
            let steps = self.turned / WHEEL_DELTA as i32;
            self.turned -= steps * WHEEL_DELTA as i32;
            if steps != 0 {
                self.choose(steps as isize);
            }
            return;
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let Some((slot, place)) = self.screens[n].hit(&self.st, x, y) else { return };
        if !self.modal_allows(slot) {
            return;
        }
        let shown = self.screens[n].surface(slot);
        let dial = shown.zip(place).and_then(|(s, p)| match (&s.what, &s.page.spot(p)?.act) {
            (what, Act::Slide(to @ (Slide::App(_) | Slide::Volume))) if crate::views::has_player(what) => Some(to.clone()),
            (What::Quick(Quick::Main), Act::Slide(Slide::Volume) | Act::Mixer) => Some(Slide::Volume),
            _ => None,
        });
        if let Some(to) = dial {
            let app = self.st.player().filter(|_| to != Slide::Volume);
            let now = app.map_or(self.st.sound.volume, |s| s.volume);
            if to != Slide::Volume || !self.st.sound.muted || turn.delta > 0 {
                self.slide_to(&to, (now + turn.delta as f32 / 120.0 * TURN).clamp(0.0, 1.0));
            }
            return;
        }
        let over = place.filter(|p| matches!(p, Place::Chrome(_))).and_then(|p| Some(self.screens[n].spot(slot, p)?.0.act.clone()));
        if let Some(Act::Slide(s)) = over {
            if let Some(v) = self.place_of(&s) {
                self.turned += turn.delta;
                let steps = self.turned / 60;
                if steps != 0 {
                    self.turned -= steps * 60;
                    self.slide_to(&s, (v + steps as f32 / 100.0).clamp(0.0, 1.0));
                }
                return;
            }
        }
        let act = place.filter(|_| matches!(slot, Slot::Bar(_))).and_then(|p| self.screens[n].spot(slot, p)).map(|(s, _)| &s.act);
        match act {
            Some(Act::Tray(_)) => return,
            Some(act) if act.app().is_some() && self.st.cfg.bar.wheel != Wheel::Nothing => {
                let (id, monitor) = (act.app().cloned().unwrap_or_default(), self.screens[n].m.id);
                return self.wheel_over(id, monitor, turn.delta);
            }
            _ => {}
        }
        let island = self.screens[n].surface(slot).and_then(|s| if let What::Island(i) = s.what { Some(i) } else { None });
        let keyboard = place.and_then(|p| self.screens[n].spot(slot, p)).is_some_and(|(s, _)| matches!(s.act, Act::Open(What::Menu(Menu::Keyboard))));
        if island == Some(Island::Desktops) || island.is_some() && !keyboard && self.st.cfg.bar.scrolling == Scrolling::Desktops {
            let steps = self.steps.turn(turn.delta, turn.fine, Instant::now());
            return self.next_desk(-steps as isize);
        }
        if matches!(island, Some(Island::Pill | Island::Status)) {
            self.turned += turn.delta;
            if keyboard {
                let steps = self.turned / 120;
                if steps != 0 {
                    self.turned -= steps * 120;
                    self.next_layout(-steps);
                }
                return;
            }
            let steps = self.turned / 60;
            self.turned -= steps * 60;
            if steps != 0 {
                self.volume(steps);
            }
            return;
        }
        let leaves = self.screens[n].surface(slot).filter(|s| s.page.out.leaves.zip(s.local(x, y)).is_some_and(|(r, (x, y))| r.contains(x, y)));
        if let Some(whole) = leaves.map(|s| s.what == What::Calendar || self.st.month) {
            self.turned += turn.delta;
            let steps = self.turned / 120;
            if steps != 0 {
                self.turned -= steps * 120;
                self.st.day = self.st.leaf(-steps as i64, whole);
                self.dirty |= topic::VIEW;
            }
            return;
        }
        let gliding = self.trying.is_some();
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let at = s.local(x, y);
            s.each(cx, |cx, p, w| p.scroll(cx, w, at, turn, gliding))
        });
        self.rests();
        self.hover = None;
        if matches!(self.grab, Grab::Start { .. }) {
            self.drag_pin(n, x, y);
        } else {
            self.point(n, Some((x, y)));
            self.point_clip();
            self.point_emoji();
        }
    }
    fn wheel_over(&mut self, id: String, monitor: isize, delta: i32) {
        let notch = if self.st.cfg.bar.wheel == Wheel::Windows { 120 } else { 60 };
        self.turned += delta;
        let steps = self.turned / notch;
        self.turned -= steps * notch;
        if steps == 0 {
            return;
        }
        if self.st.cfg.bar.wheel == Wheel::Volume {
            let _ = self.to.audio.send(audio::Cmd::App(audio::Turn { programs: self.st.programs(&id), app: id, by: steps }));
            return;
        }
        let all = self.windows_of(&id, monitor);
        if all.is_empty() {
            return;
        }
        let last = self.flipped.map(|(h, t)| (h, t.elapsed().as_millis()));
        if last.is_some_and(|l| l.1 < 120) {
            return;
        }
        let now = last.filter(|l| l.1 < 600).map_or(self.st.active, |l| l.0);
        let mut row = all.clone();
        row.sort_by_key(|w| self.st.opened.iter().position(|o| o == w));
        let to = smooth_core::tasks::beside(&row, now, steps > 0).unwrap_or(all[0]);
        if to != now {
            self.close(false);
            self.flipped = Some((to, Instant::now()));
            wins::activate(to);
        }
    }
    pub(super) fn place_of(&self, s: &Slide) -> Option<f32> {
        match s {
            Slide::Volume => Some(self.st.sound.volume),
            Slide::Brightness(m) => self.st.screens.iter().find(|x| x.monitor == *m).map(|x| x.level),
            Slide::App(exe) => self.st.sound.sessions.iter().find(|x| x.exe == *exe).map(|x| x.volume),
            _ => None,
        }
    }
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    pub fn volume_shown(&mut self) {
        self.st.hush();
        self.st.volume_of = None;
        self.st.volume_until = Some(Instant::now() + LEVEL);
        self.dirty |= topic::SOUND | topic::PILL;
    }
    pub fn brightness_shown(&mut self, percent: u8) {
        self.st.hush();
        self.st.light = Some((percent as f32 / 100.0, Instant::now() + LEVEL));
        self.dirty |= topic::PILL;
    }
}
