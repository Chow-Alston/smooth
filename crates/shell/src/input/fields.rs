use super::*;

const PAGE_LINES: f32 = 10.0;

impl App {
    pub(super) fn home_field(&self) -> Option<Field> {
        match self.panel()? {
            What::Start if self.st.start_folder.is_some() => None,
            What::Start | What::Launcher if self.st.emoji.is_some() => Some(Field::Emoji),
            What::Start | What::Launcher => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Widget(i) => self.st.tools.field(*i).map(Field::Tool),
            _ => None,
        }
    }
    pub(super) fn composing(&self) -> bool {
        self.st.field.and_then(|f| self.st.drafts.get(&f)).is_some_and(TextBox::composing)
    }
    fn cancel_ime(&mut self) {
        if let Some(f) = self.st.field {
            if let Some(t) = self.st.drafts.get_mut(&f) {
                if t.preedit.take().is_some() {
                    self.dirty |= topic::EDIT;
                }
            }
        }
        if let Some((n, _)) = self.front() {
            win::cancel_ime(self.screens[n].input);
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.cancel_ime();
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            let draft = self.st.drafts.entry(f).or_default();
            if f == Field::Seconds {
                *draft = TextBox::new(&self.st.cfg.alerts.brief().as_secs().to_string());
                draft.select_all();
            }
        } else if let Some(h) = self.keyboard.take() {
            let _ = win::keyboard(h, false);
            self.make_room(h, None);
        }
        self.dirty |= topic::EDIT;
    }
    pub(super) fn place_caret(&mut self, n: usize, slot: Slot, f: Field, (x, y): (f32, f32), select: bool) -> Option<usize> {
        if self.composing() {
            self.cancel_ime();
        }
        let (a, size) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.offset(s.rect.x, s.rect.y), q)))?;
        let sh = self.gfx.shared.clone();
        let masked = self.st.masked(f);
        let t = self.st.drafts.get_mut(&f)?;
        let shown = if masked { "•".repeat(t.len()) } else { smooth_core::notes::laid_out(&t.text) };
        let (wrap, y) = if t.lines { (Some(a.w), y - a.y) } else { (None, 1.0) };
        let (place, under) = sh.char_at(&shown, size, wrap, (x - a.x, y));
        t.place(place, select);
        self.dirty |= topic::EDIT;
        under
    }
    pub(super) fn line_key(&mut self, f: Field, k: VIRTUAL_KEY, shift: bool) -> bool {
        const FAR: f32 = 1e4;
        if !matches!(k, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END) {
            return false;
        }
        let Some((n, slot)) = self.front() else { return false };
        let Some((a, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f)) else { return false };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f).filter(|t| t.lines) else { return false };
        let text = smooth_core::notes::laid_out(&t.text);
        let r = sh.place_of(&text, size, Some(a.w), t.caret);
        let to = match k {
            VK_UP => (r.x, r.cy() - r.h),
            VK_DOWN => (r.x, r.cy() + r.h),
            VK_PRIOR => (r.x, r.cy() - r.h * PAGE_LINES),
            VK_NEXT => (r.x, r.cy() + r.h * PAGE_LINES),
            VK_HOME => (0.0, r.cy()),
            _ => (FAR, r.cy()),
        };
        let at = match to {
            (_, y) if y < 0.0 => 0,
            (_, y) if y > sh.measure(&text, size, 400, Some(a.w)).1.max(r.bottom()) => t.len(),
            to => sh.char_at(&text, size, Some(a.w), to).0,
        };
        t.place(at, shift);
        self.dirty |= topic::EDIT;
        true
    }
    pub(super) fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_Z if ctrl => t.undo(shift),
            VK_Y if ctrl => t.undo(true),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                if !s.is_empty() && !f.secret() {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(s) = clipboard::read_text(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn ime(&mut self, ime: win::Ime) {
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        match ime {
            win::Ime::Preedit(s, cursor) => {
                self.st.drafts.entry(f).or_default().set_preedit(&s, cursor);
                self.dirty |= topic::EDIT;
            }
            win::Ime::Commit(s) => {
                let changed = !s.is_empty();
                self.st.drafts.entry(f).or_default().commit_preedit(&s);
                self.dirty |= topic::EDIT;
                if changed {
                    self.edited(f);
                }
            }
            win::Ime::End => {
                if let Some(t) = self.st.drafts.get_mut(&f) {
                    if t.preedit.take().is_some() {
                        self.dirty |= topic::EDIT;
                    }
                }
            }
        }
    }
    pub fn typed(&mut self, c: char) {
        if self.key_used || c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if let Some(m) = &self.shown.menu {
            let (letters, monitor) = (m.what == What::Menu(Menu::Letters), m.monitor);
            let l = c.to_uppercase().next().unwrap_or(c);
            if letters && crate::views::start::letters(&self.st).iter().any(|x| x.0 == l) {
                self.close_menu();
                self.go_to_letter(monitor, l, true);
            } else if !letters {
                self.menu_letter(l);
            }
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                (self.st.results, self.st.selected) = (crate::search::typed(&self.st, &self.st.query(), &self.st.results), 0);
                self.reveal = true;
                self.st.seeking = self.st.files_wanted().is_some();
                match self.st.files_wanted() {
                    Some(q) if self.st.index.files > 0 => self.to.index.find(q),
                    _ => self.later(Tick::Files, 120),
                }
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::Emoji => self.find_emojis(),
            Field::AlarmName => self.rename_alarm(),
            Field::Tool(f) => self.edited_tool(f),
            _ => {}
        }
    }
}
