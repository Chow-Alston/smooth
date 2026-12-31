use crate::app::App;
use crate::state::*;
use crate::surface::Place;
use crate::views::{emoji, topic};
use smooth_core::edit::TextBox;
use smooth_core::emoji::Emojis;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    pub fn show_emojis(&mut self, on: bool) {
        self.show_focus(None);
        self.st.drafts.insert(Field::Emoji, TextBox::default());
        let sh = self.gfx.shared.clone();
        self.st.emoji = on.then(|| Emojis::new(sh.signs()));
        self.set_field(Some(if on { Field::Emoji } else { Field::Search }));
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    pub fn emoji_group(&mut self, group: Option<usize>) {
        if let Some(e) = &mut self.st.emoji {
            e.group = group;
        }
        self.find_emojis();
    }
    pub fn find_emojis(&mut self) {
        let typed = self.st.draft(Field::Emoji).to_string();
        if let Some(e) = &mut self.st.emoji {
            e.find(&typed);
        }
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    pub fn point_emoji(&mut self) {
        if self.shown.menu.is_some() {
            return;
        }
        let Some((_, _, Some(Place::Body(i)))) = self.hover else { return };
        if let Some(e) = self.st.emoji.as_mut().filter(|e| e.at != i && i < e.found.len()) {
            e.at = i;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn emoji_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.shown.menu.is_some() || !matches!(self.panel(), Some(What::Start | What::Launcher)) {
            return false;
        }
        let typed = !self.st.draft(Field::Emoji).is_empty();
        let Some(cols) = self.front().map(|(n, _)| emoji::cols(&self.st, self.screens[n].ctx)) else { return false };
        let Some(e) = &mut self.st.emoji else { return false };
        let last = e.found.len().saturating_sub(1);
        match k {
            VK_ESCAPE if typed => {
                self.st.drafts.insert(Field::Emoji, TextBox::default());
                self.find_emojis();
                return true;
            }
            VK_ESCAPE => {
                self.show_emojis(false);
                return true;
            }
            _ if self.focus.is_some() => return false,
            VK_RETURN => {
                if let Some(e) = e.chosen() {
                    self.act(Act::Copy(e.sign.into()), self.keyboard());
                }
                return true;
            }
            VK_LEFT => e.at = e.at.saturating_sub(1),
            VK_RIGHT => e.at = (e.at + 1).min(last),
            VK_UP => e.step(cols, -1),
            VK_DOWN => e.step(cols, 1),
            VK_PRIOR => e.step(cols, -emoji::PAGE),
            VK_NEXT => e.step(cols, emoji::PAGE),
            VK_HOME if ctrl => e.at = 0,
            VK_END if ctrl => e.at = last,
            _ => return false,
        }
        self.reveal = true;
        self.dirty |= topic::VIEW;
        true
    }
}
