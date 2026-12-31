use super::*;

const REST: u64 = 450;
const CALLING: u64 = 550;
const NEXT: u64 = 60;

#[derive(Debug, PartialEq)]
enum Reach {
    Window(isize),
    Panel(What),
    Desktop,
}
fn reach(st: &State, monitor: isize, slot: Slot, act: &Act) -> Option<Reach> {
    match (slot, act) {
        (Slot::Bar(_) | Slot::Pop, Act::App(id)) => match st.windows_on(id, monitor)[..] {
            [] => None,
            [w] => Some(Reach::Window(w.hwnd)),
            _ => Some(Reach::Panel(What::Windows(id.clone()))),
        },
        (Slot::Bar(_), Act::Toggle(w @ What::Widget(Island::Apps | Island::Share))) => Some(Reach::Panel(w.clone())),
        (Slot::Bar(_), Act::ShowDesktop) => Some(Reach::Desktop),
        (Slot::Pop, Act::Window(w)) | (Slot::Bar(_) | Slot::Pop, Act::One(_, w)) => Some(Reach::Window(*w)),
        _ => None,
    }
}

impl App {
    fn may_peek(&self) -> bool {
        self.st.cfg.bar.peek && !self.run.hands_off && self.shown.menu.is_none() && matches!(self.grab, Grab::None)
    }
    pub(super) fn peek_panel_hovered(&self) -> bool {
        self.may_peek() && matches!(self.panel(), Some(What::Windows(_))) && matches!(self.hover, Some((_, Slot::Pop, _)))
    }
    pub fn looks_at(&self, h: isize) -> bool {
        if h == 0 {
            self.peek_target().is_some_and(|t| t.0 == 0)
        } else {
            self.peek_panel_hovered() && self.st.wins.iter().any(|w| w.hwnd == h)
        }
    }

    pub(super) fn peek_target(&self) -> Option<(isize, isize)> {
        let (input, slot, Some(place)) = self.hover.filter(|_| self.may_peek())? else { return None };
        let screen = &self.screens[self.index(input)?];
        match (slot, &screen.spot(slot, place)?.0.act) {
            (Slot::Bar(_), Act::ShowDesktop) => Some((0, screen.show)),
            (Slot::Pop, Act::Window(h) | Act::CloseWindow(h)) if self.peek_panel_hovered() => self.st.wins.iter().any(|w| w.hwnd == *h && !wins::elsewhere(*h)).then_some((*h, screen.show)),
            _ => None,
        }
    }
    pub fn peek_now(&mut self) {
        self.cancel(Tick::Peek);
        if let Some(target) = self.peek_target() {
            if (target.0 == 0 || wins::exists(target.0)) && wins::peek(Some(target)) {
                self.peeked = Some(target.0);
                return;
            }
        }
        self.end_peek();
    }
    pub fn end_peek(&mut self) {
        self.cancel(Tick::Peek);
        if self.peeked.take().is_some() {
            wins::peek(None);
        }
    }

    pub(super) fn point_at_tray(&mut self, n: usize, hit: Option<(isize, Slot, Option<Place>)>, at: Option<(f32, f32)>) {
        let icon = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).and_then(|(s, r)| match s.act {
            Act::Tray(i) if !self.run.hands_off => Some((self.st.tray.get(i)?, r)),
            _ => None,
        });
        let (Some((icon, r)), Some((x, y))) = (icon, at) else { return self.tray_hover.end() };
        let (x, y, place) = self.screens[n].on_desktop((x, y), r);
        self.tray_hover.to(icon, x, y, place);
    }

    pub(super) fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        self.hide_tip();
        if self.dropping {
            let to = hit.zip(spot).and_then(|((w, slot, _), s)| reach(&self.st, self.screens[self.index(w)?].m.id, slot, &s.0));
            if to.is_some() {
                self.after(Tick::Tip, 450);
            }
            return;
        }
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let calling = if calling { CALLING } else { 0 };
        let rest = REST + calling;
        let wait = self.st.cfg.look.wait_of(Area::Previews) as u64;
        let windows = match &spot {
            Some((Act::App(id), _)) => hit.filter(|h| matches!(h.1, Slot::Bar(_))).and_then(|h| self.index(h.0)).filter(|n| self.st.previewed(id, self.screens[*n].m.id)).map(|_| id.clone()),
            _ => None,
        };
        let over_them = matches!(hit, Some((_, Slot::Pop, _)));
        let mut stays = !self.soft;
        if self.soft {
            let over_it = matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.panel().and_then(|w| crate::overlay::panel_owner(&self.st, w)) == Some(i)));
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, wait.min(NEXT));
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            stays = over_it;
            if windows.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some()) {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() {
            self.after(Tick::Tip, wait + calling);
        } else if windows.is_none() && spot.is_some_and(|s| s.1.is_some()) {
            self.after(Tick::Tip, rest);
        }
        if stays && !over_them && matches!(self.panel(), Some(What::Windows(_))) && self.st.previews.settle() {
            self.dirty |= topic::APPS | topic::TURN;
        }
    }
    pub(super) fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    pub fn renew_tip(&mut self) -> bool {
        let Some(What::Tip(old)) = self.shown.tip.as_ref().map(|p| &p.what) else { return false };
        let now = self.hover.and_then(|(win, slot, place)| self.screens[self.index(win)?].spot(slot, place?)).and_then(|(s, r)| Some((s.tip.clone()?, r)));
        if now.as_ref().is_some_and(|(t, _)| t == old) {
            return false;
        }
        let tip = self.shown.tip.take();
        self.shown.tip = tip.zip(now).map(|(p, (t, from))| Panel { what: What::Tip(t), from, ..p });
        true
    }
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if self.dropping {
            match reach(&self.st, mon, slot, &s.act) {
                Some(Reach::Panel(w)) => self.open_soft(w, mon, r),
                Some(Reach::Desktop) => {
                    if !self.run.hands_off && self.st.wins.iter().any(|w| !w.minimized) && wins::behind_desktop().is_empty() {
                        self.show_desktop();
                    }
                }
                Some(Reach::Window(w)) => {
                    self.close(false);
                    if !self.run.hands_off {
                        wins::activate(w);
                    }
                }
                None => {}
            }
            return;
        }
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.previewed(id, mon) {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if matches!(s.act, Act::Tray(_)) {
            self.tray_hover.rest();
        }
        let own = self.panel().and_then(|w| crate::overlay::grows_from(&self.st, w));
        if matches!(slot, Slot::Bar(i) if own != Some(i)) && !self.soft && self.shown.panel.is_some() {
            return;
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            if self.soft && slot != Slot::Pop {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let from = if s.edge.upright() {
            let p = s.seat(rect(ux, uy, 0.0, 0.0));
            s.edge.place((s.ctx.w, s.ctx.h), Seat { off: p.off + if p.off + 180.0 > s.ctx.w { -170.0 } else { 31.0 }, ..p })
        } else {
            let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
            rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0)
        };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from });
        self.dirty |= topic::VIEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_file_brings_one_window_forward_or_offers_all() {
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        (st.main, st.bars) = (1, vec![1, 2]);
        let (bar, app) = (Slot::Bar(Island::Apps), Act::App("a".into()));
        assert_eq!(reach(&st, 1, bar, &app), None, "nothing is started");
        for hwnd in [1, 2] {
            st.owner.insert(hwnd, "a".into());
            st.wins.push(wins::Win { hwnd, title: String::new(), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: hwnd });
        }
        assert_eq!(reach(&st, 1, bar, &app), Some(Reach::Panel(What::Windows("a".into()))));
        assert_eq!(reach(&st, 1, Slot::Pop, &Act::Window(2)), Some(Reach::Window(2)));
        assert_eq!(reach(&st, 1, Slot::Pop, &Act::CloseWindow(2)), None);
        st.cfg.bar.apps_on = smooth_core::config::AppsOn::Own;
        assert_eq!(reach(&st, 1, bar, &app), Some(Reach::Window(1)));
        let more = What::Widget(Island::Apps);
        assert_eq!(reach(&st, 1, bar, &Act::Toggle(more.clone())), Some(Reach::Panel(more)));
        assert_eq!(reach(&st, 1, Slot::Pop, &app), Some(Reach::Window(1)));
        let share = What::Widget(Island::Share);
        assert_eq!(reach(&st, 1, Slot::Bar(Island::Share), &Act::Toggle(share.clone())), Some(Reach::Panel(share)));
        assert_eq!(reach(&st, 1, Slot::Bar(Island::Mail), &Act::Toggle(What::Widget(Island::Mail))), None);
        assert_eq!(reach(&st, 1, Slot::Bar(Island::Status), &Act::ShowDesktop), Some(Reach::Desktop));
    }
}
