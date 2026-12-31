use super::*;

fn device(on: Option<&Act>) -> Option<String> {
    match on? {
        Act::Share(what) => what.device().cloned(),
        _ => None,
    }
}
#[derive(Debug, PartialEq)]
enum Goal {
    Pin(Option<String>),
    Open(String),
    Send(Option<String>),
    Bin,
}
const GROUP_DELAY: u64 = 220;

impl App {
    pub(super) fn drag_tray(&mut self) {
        let Some(d) = &self.st.tray_drag else { return };
        let (sx, sy) = self.last;
        let on = self.screens.iter().find(|s| (s.m.x..s.m.x + s.m.w).contains(&sx) && (s.m.y..s.m.y + s.m.h).contains(&sy));
        let to = on.map_or(TrayDrop::Keep, |s| s.tray_drop(&self.st, s.desktop_point(sx, sy), &d.key, d.pinned));
        let picture = self.st.tray.iter().position(|t| t.pin_key == d.key).and_then(|i| self.st.icon(&format!("tray:{i}")));
        if let Some(b) = picture {
            for s in &mut self.screens {
                let _ = s.hold(*self.motion, &b, (24.0, 24.0), self.last, 0.0);
            }
        }
        let mine = matches!(&to, TrayDrop::Among(k) if *k == d.key);
        if let Some(d) = self.st.tray_drag.as_mut().filter(|d| d.to != to && !mine) {
            d.to = to;
            self.dirty |= topic::TRAY;
        }
    }
    pub(super) fn put_down(&mut self, gently: bool) {
        for s in &mut self.screens {
            s.let_go(*self.motion, gently);
        }
    }
    pub(super) fn drop_tray(&mut self, keep: bool) {
        self.put_down(true);
        self.dirty |= topic::TRAY;
        let row: Vec<String> = self.st.tray_icons().into_iter().map(|i| self.st.tray[i].pin_key.clone()).collect();
        let Some(d) = self.st.tray_drag.take().filter(|_| !keep) else { return };
        self.set(|c| {
            d.pins(&mut c.bar);
            if matches!(d.to, TrayDrop::Among(_)) {
                c.bar.tray_order = smooth_core::layout::reorder(&c.bar.tray_order, &row);
            }
        });
    }
    pub fn check_tray(&mut self) {
        if self.st.tray_drag.as_ref().is_some_and(|d| !self.st.tray.iter().any(|t| t.available() && t.pin_key == d.key)) {
            win::capture(None);
            self.let_go();
        }
        let empty = |s: &crate::overlay::Overlay| s.m.id == self.st.monitor && crate::views::bar::other_tray(&self.st, s.ctx).is_empty();
        if self.st.tray_drag.is_none() && self.panel() == Some(&What::Widget(Island::Tray)) && self.screens.iter().any(empty) {
            self.close(!self.soft);
        }
    }

    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some() || s.on_band(&self.st, x, y)
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    pub(super) fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    pub(super) fn drag_pin(&mut self, n: usize, x: f32, y: f32) {
        let Grab::Start { win, slot, icons } = &self.grab else { return };
        let screen = &self.screens[n];
        if screen.input != *win {
            return;
        }
        let Some(s) = screen.surface(*slot) else { return };
        icons.iter().for_each(|i| i.move_to(x - s.rect.x, y - s.rect.y, screen.scale));
        let cell = s.page.pin_cell(x - s.rect.x, y - s.rect.y);
        let outside = self.st.start_folder.is_some() && !s.rect.contains(x, y) && screen.hit(&self.st, x, y).is_some_and(|(slot, _)| screen.surface(slot).is_some_and(|s| s.what == What::Start));
        let Some(d) = &mut self.st.pin_drag else { return };
        let old = (d.gap, d.target);
        d.aim(cell, outside);
        if old == (d.gap, d.target) {
            return;
        }
        let target = d.target;
        let group = matches!(target, Target::Group(_));
        if matches!(old.1, Target::Group(_)) != group {
            icons.iter().for_each(|i| i.grouping(group, *self.motion));
        }
        self.cancel(Tick::StartGroup);
        if matches!(target, Target::Wait(_)) {
            self.after(Tick::StartGroup, GROUP_DELAY);
        }
        self.dirty |= topic::SEARCH;
    }

    pub fn arm_start_group(&mut self) {
        let Grab::Start { icons, .. } = &self.grab else { return };
        let Some(d) = self.st.pin_drag.as_mut().filter(|d| matches!(d.target, Target::Wait(_))) else { return };
        d.arm();
        icons.iter().for_each(|i| i.grouping(true, *self.motion));
        self.dirty |= topic::SEARCH;
    }

    pub(super) fn drag_out(&mut self, n: usize, at: (f32, f32)) {
        let Grab::Out { id, key, win } = &self.grab else { return };
        let (id, key, win) = (id.clone(), key.clone(), *win);
        let s = &self.screens[n];
        let (along, deep) = s.edge.turn(at);
        let on_bar = s.surface(Slot::Bar(Island::Apps)).is_some_and(|b| {
            let (middle, size) = (s.edge.turn(b.rect.center_point()).1, s.edge.turn((b.rect.w, b.rect.h)).1);
            (deep - middle).abs() <= size / 2.0
        });
        if on_bar && self.st.bring_onto_bar(s.ctx.monitor, s.ctx.apps, &id) {
            self.put_down(false);
            self.close(false);
            self.windows();
            self.grab = Grab::App(key, win);
            return self.drag_app(n, along);
        }
        if let Some(b) = self.st.app_icon(&id) {
            let size = self.st.cfg.bar.icon_size;
            let _ = self.screens[n].hold(*self.motion, &b, (size, size), self.last, 0.0);
        }
    }
    pub(super) fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(key, _) = &self.grab else { return };
        let key = key.clone();
        let (scale, edge) = (self.screens[n].scale, self.screens[n].edge);
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let start = edge.turn((s.rect.x, s.rect.y)).0;
        let all: Vec<_> = s.page.out.spots.iter().filter_map(|p| Some((p, p.drag.as_ref()?, p.act.app()?))).collect();
        let Some(from) = all.iter().position(|c| *c.1 == key) else { return };
        let centres: Vec<(String, f32)> = all.iter().map(|(p, _, id)| (id.to_string(), edge.turn(p.r.center_point()).0 + start)).collect();
        let at = x.clamp(centres[0].1, centres[centres.len() - 1].1) - start;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.each(cx, |_, p, _| p.carry(edge, &key, at, scale)));
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if centres[to].0 != centres[from].0 {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &centres[from].0), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    pub(super) fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| {
            s.each(cx, |_, p, _| {
                p.held = None;
                Ok(())
            })
        });
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    pub(super) fn can_drag(&self, n: usize, i: Island) -> bool {
        !self.st.cfg.bar.locked && self.screens[n].side == Side::Here && self.is_island(n, Slot::Bar(i))
    }
    pub(super) fn take_island(&mut self, n: usize, i: Island, px: f32, x: f32) {
        let Some(r) = self.screens[n].island(i) else { return };
        let grip = px - self.screens[n].seat(r).middle();
        self.hide_tip();
        self.st.keys = None;
        self.close(false);
        self.grab = Grab::Island(i, grip);
        self.drag_island(n, i, x - grip);
    }
    pub(super) fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x, self.screens[n].m.id));
        self.dirty |= topic::VIEW;
        let (s, mut bar) = (&self.screens[n], self.st.cfg.bar.clone());
        let item = |i: Island, r: Rect| match i {
            Island::Pill if s.edge.upright() => Item { kind: i, w: crate::views::bar::pill_slot(&self.st, &self.gfx.shared) },
            _ => Item { kind: i, w: s.edge.turn((r.w, r.h)).0 },
        };
        let Some(held) = s.island(i).map(|r| item(i, r)) else { return };
        let rows = Bar::ZONES.map(|z| s.bar.iter().filter(|b| bar.zone(b.0) == Some(z)).map(|b| item(b.0, b.1.rect)).collect::<Vec<_>>());
        let Some(now) = rows.iter().enumerate().find_map(|(z, r)| Some((z, r.iter().position(|k| k.kind == i)?))) else { return };
        let others = rows.map(|r| r.into_iter().filter(|k| k.kind != i).collect::<Vec<_>>());
        let whole = bar.gathered();
        let open = [0, 1, 2].map(|z| whole.is_none_or(|w| w == Bar::ZONES[z]).then_some(&others[z][..]));
        let to = drop_at(open, held, x, now, s.edge.turn((s.ctx.w, s.ctx.h)).0, |a, b| if bar.together(a, b) { 0.0 } else { GAP }, bar.distance);
        let mut under = s.bar.iter().filter(|b| bar.merge == Merge::Hand && ![i, Island::Pill].contains(&b.0) && matches!(b.1.what, What::Island(_))).map(|b| (b.0, s.seat(b.1.rect)));
        let under = under.find(|(_, r)| r.at <= x && x < r.end()).and_then(|(k, r)| Some((k, bar.zone(k)?, r.middle() > x)));
        let (zone, next) = match under {
            Some((k, z, before)) => (z, before.then_some(k)),
            None if to == now => (Bar::ZONES[to.0], bar.row(Bar::ZONES[to.0]).iter().skip_while(|k| **k != i).nth(1).copied()),
            None => (Bar::ZONES[to.0], others[to.0].get(to.1).map(|k| k.kind)),
        };
        bar.place(i, zone, next, under.map(|u| u.0));
        if bar != self.st.cfg.bar {
            self.set(|c| c.bar = bar);
        }
    }
    pub(super) fn pull(&mut self, n: usize, slot: Slot, (x, y): (f32, f32), does: Pull) -> bool {
        let done = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let at = s.local(x, y);
            s.each(cx, |cx, p, w| p.finger(cx, w, at, does))
        });
        self.rests();
        matches!(done, Some(Ok(true)))
    }
    pub(super) fn make_room(&mut self, h: isize, keyboard: Option<(i32, i32, i32, i32)>) {
        if let Some(n) = self.index(h) {
            self.screens[n].make_room(keyboard);
            self.dirty |= topic::VIEW;
        }
    }

    pub fn dragged(&mut self, h: isize, load: Load, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        match at {
            Some((sx, sy)) => {
                self.last = (sx, sy);
                self.at_the_edge(n);
                let (x, y) = self.screens[n].desktop_point(sx, sy);
                self.dropping = true;
                self.point(n, Some((x, y)));
                drop::hint(self.goal(n, x, y, load).map(|g| match g {
                    Goal::Bin => Hint { does: Does::Move, text: tr("Recycle Bin").into() },
                    Goal::Pin(_) => Hint { does: Does::Link, text: tr("Pin to the bar").into() },
                    Goal::Open(id) => Hint { does: Does::Copy, text: tr("Open with {}").replace("{}", &self.st.app_name(&id)) },
                    Goal::Send(to) => {
                        let name = self.st.share.near.iter().find(|d| Some(&d.id) == to.as_ref()).map(|d| tr("Send to {}").replace("{}", &d.name));
                        Hint { does: Does::Copy, text: name.unwrap_or_else(|| tr("Send files").into()) }
                    }
                }));
                let on_pill = load != Load::Other && matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)));
                if on_pill && self.shown.panel.is_none() && self.st.cfg.home.stash {
                    (self.st.tab, self.st.day) = (Tab::Stash, self.st.today());
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Home, m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => {
                self.point(n, None);
                self.dropping = false;
                self.after(Tick::Unhover, 350)
            }
        }
    }
    fn goal(&self, n: usize, x: f32, y: f32, load: Load) -> Option<Goal> {
        let (slot, place) = self.screens[n].hit(&self.st, x, y)?;
        let files = matches!(load, Load::Files | Load::Programs);
        let on = place.and_then(|p| self.screens[n].spot(slot, p)).map(|s| &s.0.act);
        let shares = slot == Slot::Bar(Island::Share) || slot == Slot::Pop && self.panel() == Some(&What::Widget(Island::Share));
        if shares && load != Load::Other && self.to.share.is_some() {
            return Some(Goal::Send(device(on)));
        }
        if files && matches!(on, Some(Act::Url(to)) if to == crate::views::bar::BIN) {
            return Some(Goal::Bin);
        }
        if load == Load::Programs && slot == Slot::Bar(Island::Apps) && !self.st.cfg.bar.locked {
            let s = self.screens[n].surface(slot)?;
            let along = |p: (f32, f32)| self.screens[n].edge.turn(p).0;
            let at = along((x - s.rect.x, y - s.rect.y));
            let mut before = s.page.out.spots.iter().filter(|p| along(p.r.center_point()) < at).filter_map(|p| p.act.app().cloned());
            return Some(Goal::Pin(before.next_back()));
        }
        on?.app().filter(|id| files && apps::opens_files(id)).map(|id| Goal::Open(id.clone()))
    }
    fn recycle(&self, files: Vec<String>) {
        let name = std::path::Path::new(&files[0]).file_name().map_or(files[0].clone(), |n| n.to_string_lossy().into());
        let what = if files.len() == 1 { name } else { plural(files.len() as u64, "item", "items") };
        let link = self.link.clone();
        util::thread("recycle", move || {
            if util::recycle(&files) {
                link.send(Msg::Binned(what));
            }
        });
    }
    pub fn dropped(&mut self, h: isize, load: Load, at: (i32, i32), files: Vec<String>, pictures: Vec<Vec<u8>>, text: Option<String>) {
        use smooth_core::stash::StashKind;
        let goal = self.index(h).and_then(|n| {
            let (x, y) = self.screens[n].desktop_point(at.0, at.1);
            Some((self.goal(n, x, y, load)?, self.screens[n].m.id))
        });
        self.dragged(h, load, None);
        match goal.filter(|g| !files.is_empty() || matches!(g.0, Goal::Send(_))) {
            Some((Goal::Send(to), monitor)) => {
                self.later(Tick::Unhover, 1200);
                return self.share_drop(to, monitor, files, pictures, text);
            }
            Some((Goal::Bin, _)) => return self.recycle(files),
            Some((Goal::Open(id), _)) => return self.open_files(id, files),
            Some((Goal::Pin(after), _)) => {
                let link = self.link.clone();
                util::thread("shortcuts", move || link.send(Msg::Dropped(files.iter().map(|f| apps::shortcut(f)).collect(), after)));
                return self.later(Tick::Unhover, 350);
            }
            None => {}
        }
        if !files.is_empty() {
            self.keep(StashKind::Files(files));
        } else if !pictures.is_empty() {
            crate::jobs::bring(&self.link, pictures, text);
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.later(Tick::Unhover, 1200);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_goes_to_the_device_under_it_or_waits() {
        use crate::share::Do;
        let row = |what| device(Some(&Act::Share(what)));
        assert_eq!(row(Do::Open("a".into())), Some("a".into()));
        assert_eq!(row(Do::Folder("a".into())), Some("a".into()), "the open part of a row is the same device");
        assert_eq!((row(Do::LetGo), row(Do::Cancel(1)), device(None), device(Some(&Act::Close))), (None, None, None, None));
    }
}
