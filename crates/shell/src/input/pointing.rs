use super::*;

const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
const CARD_DRAG: f32 = 6.0;
const WINDOW_DRAG: f32 = 14.0;
const HANDLE: f32 = 66.0;

fn peek_change(current: Option<isize>, target: Option<isize>, inside: bool) -> Peek {
    match (current, target, inside) {
        (None, Some(_), _) => Peek::Wait,
        (Some(_), None, true) => Peek::Gap,
        (Some(_), None, false) => Peek::End,
        (Some(a), Some(b), _) if a != b => Peek::Switch,
        _ => Peek::Keep,
    }
}

fn clicked_again(from: (i32, i32), at: (i32, i32), since: Duration, empty: bool) -> bool {
    !pointer_moved(&mut Some(from), at) && (empty || since < Duration::from_millis(500))
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

impl App {
    pub(super) fn at_the_edge(&mut self, n: usize) {
        if self.screens[n].side == Side::Here || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) {
            return;
        }
        if self.st.cfg.bar.edge_glow && self.at_edge(&self.screens[n]) {
            let at = self.screens[n].along(self.last);
            self.screens[n].touched(*self.motion, at);
        }
        self.after(Tick::Reveal, 30);
    }
    pub(super) fn moved(&mut self, h: isize, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (sx, sy);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Pop, _))) {
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let along = |p: (f32, f32)| self.screens[n].edge.turn(p).0;
        let at = along((x, y));
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
                self.point_emoji();
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { win, slot, place, x: px, y: py, pin: Some(pin), button: Button::Left, .. } => {
                if *win == h && (x - px).hypot(y - py) > APP_DRAG {
                    let (slot, place, pin) = (*slot, *place, pin.clone());
                    self.hide_tip();
                    self.feel(n, slot, place, None);
                    let mut icons = vec![];
                    self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.each(cx, |cx, p, _| p.drag_icon(cx, &pin).map(|i| icons.push(i))));
                    self.point(n, None);
                    self.st.pin_drag = Drag::new(&self.st.start_pins(), self.st.start_folder, &pin);
                    self.grab = Grab::Start { win: h, slot, icons };
                    self.dirty |= topic::SEARCH;
                    self.drag_pin(n, x, y);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG && !self.st.cfg.bar.locked => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, at);
                    }
                    (Slot::Pop, Some(key)) if far > APP_DRAG && self.panel() == Some(&What::Widget(Island::Apps)) => {
                        let place = *place;
                        let Some(id) = self.screens[n].spot(Slot::Pop, place).and_then(|(s, _)| s.act.app().cloned()) else { return };
                        self.hide_tip();
                        self.squeeze(n, Slot::Pop, false);
                        self.feel(n, Slot::Pop, place, None);
                        self.point(n, None);
                        self.grab = Grab::Out { id, key, win: h };
                        self.drag_out(n, (x, y));
                    }
                    (slot, Some(key)) if far > APP_DRAG && *slot != Slot::Bar(Island::Apps) && !self.st.cfg.bar.locked => {
                        let (slot, place) = (*slot, *place);
                        self.hide_tip();
                        self.squeeze(n, slot, false);
                        self.feel(n, slot, place, None);
                        self.point(n, None);
                        self.grab = Grab::Tray;
                        self.st.tray_drag = Some(TrayDrag { key, pinned: slot == Slot::Bar(Island::Tray), to: TrayDrop::Keep });
                        self.dirty |= topic::TRAY;
                        self.drag_tray();
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && self.can_drag(n, *i) => {
                        let (i, place, from) = (*i, *place, along((*px, *py)));
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.take_island(n, i, from, at);
                    }
                    (_, None) if far > CARD_DRAG && self.pulls(n, *slot) => {
                        let (slot, place) = (*slot, *place);
                        self.feel(n, slot, place, None);
                        self.point(n, None);
                        self.take_cards(x);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest().unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, thick) => {
                let (s, r, thick) = (s.clone(), *r, *thick);
                self.slide(&s, r, thick, x);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, (x, y), true);
            }
            Grab::Scroll(slot, d) => {
                let (slot, d) = (*slot, *d);
                self.scroll_to(n, slot, y - d);
            }
            Grab::App(..) => self.drag_app(n, at),
            Grab::Out { .. } => self.drag_out(n, (x, y)),
            Grab::Start { .. } => self.drag_pin(n, x, y),
            Grab::Rim(i, px, py) => {
                if (x - px).hypot(y - py) > ISLAND_DRAG && self.can_drag(n, *i) {
                    self.take_island(n, *i, along((*px, *py)), at);
                }
            }
            Grab::Island(i, grip) => self.drag_island(n, *i, at - grip),
            Grab::Cards(_) => self.pull_cards(n, x),
            Grab::Beside => {}
            Grab::Tray => self.drag_tray(),
            Grab::Sheet(from) => {
                let by = (x - from.0, y - from.1);
                if let Some(at) = self.screens[n].drag_sheet(&self.st, self.motion, by) {
                    self.shown.shift = at;
                }
            }
            Grab::Window => {}
        }
    }

    pub(super) fn modal_allows(&self, slot: Slot) -> bool {
        if self.shown.menu.is_some() {
            slot == Slot::Menu
        } else {
            self.st.start_folder.is_none() || slot == Slot::Folder
        }
    }

    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).filter(|(s, _)| self.modal_allows(*s)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let edge = hit.zip(at).filter(|((_, s, _), (x, y))| self.screens[n].edge(*s, *x, *y).is_some()).map(|(h, _)| (h.0, h.1));
        if edge != self.edge {
            for ((w, slot), on) in [(self.edge, false), (edge, true)].into_iter().filter_map(|(e, on)| Some((e?, on))) {
                if let Some(k) = self.index(w) {
                    let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hold(cx, on));
                }
            }
            self.edge = edge;
        }
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        self.point_at_tray(n, hit, at);
        if hit == self.hover {
            if let (true, Some(at)) = (over_apps, at) {
                self.screens[n].lens_to(at);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        self.try_wheel();
        self.media_keys();
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.each(cx, |cx, p, _| p.hover(cx, None)));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(i, false, *self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, *self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.each(cx, |cx, p, _| p.hover(cx, place)));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(i, true, *self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at, *self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        let mut pointed = None;
        if self.panel() == Some(&What::Switcher) && self.switch_cursor.is_none() {
            pointed = spot.as_ref().and_then(|s| window_of(&s.act));
            let chosen = pointed.filter(|_| !self.st.in_cards() && !self.st.cfg.switcher.by_click);
            if let Some(i) = self.st.switch.iter().position(|x| Some(*x) == chosen).filter(|i| *i != self.st.selected) {
                self.st.selected = i;
                self.dirty |= topic::VIEW;
            }
        }
        if self.st.pointed != pointed {
            self.st.pointed = pointed;
            self.dirty |= topic::VIEW;
        }
        self.previews(hit, spot.map(|s| (s.act, s.tip)));
        match peek_change(self.peeked, self.peek_target().map(|t| t.0), self.peek_panel_hovered()) {
            Peek::Wait => self.after(Tick::Peek, 400),
            Peek::Switch => self.peek_now(),
            Peek::End => self.end_peek(),
            Peek::Gap if !self.waiting(Tick::Peek) => self.after(Tick::Peek, 120),
            Peek::Gap => {}
            Peek::Keep => self.cancel(Tick::Peek),
        }
    }

    pub(super) fn press(&mut self, h: isize, button: Button, sx: i32, sy: i32) {
        let Some(n) = self.index(h) else { return };
        self.dropping = false;
        if matches!(self.grab, Grab::Window | Grab::Tray | Grab::Start { .. }) {
            win::capture(None);
            return self.let_go();
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.tray_hover.end();
        self.end_peek();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if let Some(menu) = self.shown.menu.as_ref().filter(|_| !matches!(hit, Some((Slot::Menu, _)))) {
            let open = match &menu.what {
                What::Menu(Menu::App(id)) => Some(id.as_str()),
                _ => None,
            };
            let requested = match (button, hit) {
                (Button::Right, Some((slot @ Slot::Bar(Island::Apps), Some(place)))) => self.screens[n].spot(slot, place).and_then(|(spot, _)| match &spot.alt {
                    Act::Open(What::Menu(Menu::App(id))) => Some(id.as_str()),
                    _ => None,
                }),
                _ => None,
            };
            if !smooth_core::tasks::switch_menu(open, requested) {
                return self.leave_menu();
            }
        }
        if beside(self.panel(), hit) {
            self.end_switch(true);
            win::capture(Some(h));
            self.grab = Grab::Beside;
            return;
        }
        let opened = self.opened.take().filter(|_| button == Button::Left && !self.soft && self.panel().is_some());
        let spot = hit.and_then(|(slot, place)| self.screens[n].spot(slot, place?));
        if opened.is_some_and(|(from, when)| clicked_again(from, self.pointer(), when.elapsed(), spot.is_none())) {
            return self.close(true);
        }
        if self.shown.menu.is_none() && self.st.start_folder.is_some() && !matches!(hit, Some((Slot::Folder, _))) {
            return self.show_folder(None);
        }
        let Some((slot, place)) = hit else {
            if self.screens[n].on_band(&self.st, x, y) {
                if button == Button::Right {
                    self.open_menu(What::Menu(Menu::Bar(None)), self.screens[n].m.id, rect(x, y, 0.0, 0.0));
                } else if !self.panel().is_some_and(in_the_middle) {
                    self.close(true);
                }
            }
            return;
        };
        if slot == Slot::Sheet {
            self.close(false);
            self.take_keyboard(h);
        }
        if let Some(d) = self.screens[n].edge(slot, x, y).filter(|_| button == Button::Left) {
            win::capture(Some(h));
            self.grab = Grab::Scroll(slot, d);
            return self.scroll_to(n, slot, y - d);
        }
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            if self.is_island(n, slot) && button == Button::Right {
                self.open_menu(What::Menu(Menu::Bar(None)), self.screens[n].m.id, rect(x, y, 0.0, 0.0));
            } else if button == Button::Left && self.pulls(n, slot) {
                win::capture(Some(h));
                self.take_cards(x);
            } else {
                self.set_field(self.home_field());
                if let Some(from) = self.handle(n, slot, y).filter(|_| button == Button::Left) {
                    win::capture(Some(h));
                    self.grab = Grab::Sheet((x - from.0, y - from.1));
                } else if let (Slot::Bar(i), Button::Left, true) = (slot, button, self.is_island(n, slot)) {
                    win::capture(Some(h));
                    self.grab = Grab::Rim(i, x, y);
                }
            }
            return;
        };
        let place = place.unwrap();
        let leaves = match self.st.field {
            Some(Field::Rename(_)) => !matches!(spot.act, Act::Field(_)),
            Some(Field::FolderName) => !matches!(spot.act, Act::Field(Field::FolderName)),
            _ => false,
        };
        if leaves {
            self.set_field(None);
        }
        if button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_)) {
            self.resume_tray_input(h);
        }
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_) | Act::TodoRename(_)) {
            self.keep_open(h);
        }
        if slot == Slot::Sheet && matches!(self.panel(), Some(What::Settings(_) | What::Welcome(_))) && wins::foreground() != h {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                let thick = spot.r.h > 26.0;
                self.slide(s, r, thick, x);
                Grab::Slide(s.clone(), r, thick)
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                let under = self.place_caret(n, slot, *f, (x, y), win::held(VK_SHIFT));
                self.tick_line(*f, under);
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                let beside = slot == Slot::Bar(Island::Tray) && r.contains(x, y) && !r.center(24.0, 24.0).contains(x, y);
                let drag = spot.drag.clone().filter(|_| !beside);
                let pin = match &spot.act {
                    Act::StartTile(tile) => Some(tile.clone()),
                    _ => None,
                };
                Grab::Press { win: h, slot, place, label: spot.label.clone(), window: window_of(&spot.act), button, shift: win::held(VK_SHIFT), x, y, drag, pin, take: spot.take }
            }
        };
    }
    fn handle(&self, n: usize, slot: Slot, y: f32) -> Option<(f32, f32)> {
        let s = self.screens[n].surface(slot).filter(|s| matches!(s.what, What::Settings(_)) || movable(&s.what) && y < s.rect.y + HANDLE)?;
        let rest = middle(self.screens[n].ctx, (s.rect.w, s.rect.h));
        Some((s.rect.x - rest.x, s.rect.y - rest.y))
    }
    pub(super) fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let at = at.map(|(x, y)| (x - s.rect.x, y - s.rect.y));
            s.each(cx, |cx, page, _| {
                page.press(cx, place, at)?;
                match page.spot(place).and_then(|p| p.pic.as_ref()) {
                    Some(key) => page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                    None => Ok(()),
                }
            })
        });
    }
    pub(super) fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    pub(super) fn release(&mut self, h: isize, button: Button, sx: i32, sy: i32) {
        self.catch_up();
        self.beat = None;
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window | Grab::Tray | Grab::Start { .. } | Grab::Press { pin: Some(_), button: Button::Left, .. }) {
            self.moved(h, sx, sy);
        }
        let (x, y) = self.screens[n].desktop_point(sx, sy);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, window, button: b, shift, pin, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                if hit != Some((slot, Some(place))) || spot.label != label || window_of(&spot.act) != window {
                    return;
                }
                if pin.is_some() && !matches!(&spot.act, Act::StartTile(t) if Some(t) == pin.as_ref()) {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => {
                        let opens = matches!(spot.act, Act::Toggle(_));
                        self.act(spot.act.app().filter(|_| shift).cloned().map_or(spot.act, Act::NewWindow), at);
                        self.opened = opens.then(|| (self.pointer(), Instant::now()));
                    }
                    Button::Right => {
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, Slot::Bar(i)) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Bar(Some(i)))),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => {
                                let Some(icon) = self.st.tray.get(*i) else { return };
                                let pid = smooth_platform::tray::owner_pid(icon);
                                let end = (pid != 0 && !wins::is_shell(pid)).then_some(pid);
                                Act::Open(What::Menu(Menu::Tray(end, icon.pin_key.clone())))
                            }
                            _ => spot.alt,
                        };
                        self.act(act, at);
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) if slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.middle_click_closes => self.act(Act::CloseApp(id), at),
                        Act::One(_, w) if self.st.cfg.bar.middle_click_closes => self.act(Act::CloseWindow(w), at),
                        Act::App(id) | Act::One(id, _) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) | Act::CloseWindow(w) => self.close_window(w),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Out { .. } => self.put_down(true),
            Grab::Start { win, .. } => {
                self.cancel(Tick::StartGroup);
                self.dirty |= topic::SEARCH;
                if let Some(d) = self.st.pin_drag.take().filter(|d| win == h && button == Button::Left && d.folder == self.st.start_folder && self.panel() == Some(&What::Start)) {
                    let mut pins = self.st.start_pins();
                    if d.finish(&mut pins, tr("New folder")) {
                        self.arrange(|p| *p = pins);
                    }
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            Grab::Tray => self.drop_tray(false),
            Grab::Cards(p) => self.throw_cards(p),
            Grab::Sheet(_) => self.dirty |= topic::VIEW,
            _ => {}
        }
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    pub fn let_go(&mut self) {
        (self.late, self.beat) = (None, None);
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::Start { win, .. } => {
                self.cancel(Tick::StartGroup);
                self.st.pin_drag = None;
                self.dirty |= topic::SEARCH;
                if let Some(n) = self.index(win) {
                    self.point(n, None);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Out { .. } => self.put_down(true),
            Grab::Tray => self.drop_tray(true),
            Grab::Sheet(_) => self.dirty |= topic::VIEW,
            Grab::Cards(p) => self.throw_cards(p),
            Grab::Text(..) | Grab::Scroll(..) | Grab::Rim(..) | Grab::Beside => {}
        }
    }
    pub(super) fn rests(&mut self) {
        if crate::uia::listening() {
            self.later(Tick::Rested, 100);
        }
    }
    pub(super) fn unpoint(&mut self) {
        self.st.slide = None;
        self.st.pointed = None;
        if self.st.in_cards() {
            self.switch_cursor = Some(self.pointer());
        }
    }
    pub(super) fn click(&mut self, h: isize, button: Button, (x, y): (i32, i32)) {
        self.press(h, button, x, y);
        self.release(h, button, x, y);
        self.gone(h);
    }
    pub(super) fn gone(&mut self, h: isize) {
        if let Some(n) = self.index(h) {
            self.point(n, None);
        }
        if self.soft {
            self.later(Tick::Unhover, RESTS.as_millis() as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_window_shows_after_a_rest_and_changes_at_once() {
        assert_eq!(peek_change(None, Some(1), true), Peek::Wait);
        assert_eq!(peek_change(Some(1), Some(1), true), Peek::Keep);
        assert_eq!(peek_change(Some(1), None, true), Peek::Gap);
        assert_eq!(peek_change(Some(1), Some(2), true), Peek::Switch);
        assert_eq!(peek_change(Some(2), None, false), Peek::End);
        assert_eq!(peek_change(None, None, true), Peek::Keep);
        assert_eq!(peek_change(None, None, false), Peek::Keep);
    }

    #[test]
    fn a_second_click_closes_what_has_grown_over_the_button() {
        let (at, soon, later) = ((500, 300), Duration::from_millis(200), Duration::from_secs(3));
        assert!(clicked_again(at, (502, 299), soon, false) && clicked_again(at, at, later, true));
        assert!(!clicked_again(at, at, later, false), "by now it is meant for what is there");
        assert!(!clicked_again(at, (540, 300), soon, true));
    }
    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }
}
