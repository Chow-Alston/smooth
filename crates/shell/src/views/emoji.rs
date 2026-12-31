use super::start::{keys, PAD, TOP};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{EmojiSize, StartSize};
use smooth_core::emoji::{Emojis, GROUPS};
use smooth_core::i18n::tr;

pub const PAGE: isize = 6;
const HEAD: f32 = 32.0;
const FOOT: f32 = 24.0;

fn cell(st: &State) -> f32 {
    match st.cfg.search.emoji_size {
        EmojiSize::Small => 46.0,
        EmojiSize::Normal => 60.0,
        EmojiSize::Large => 80.0,
        EmojiSize::Huge => 108.0,
    }
}
pub fn cols(st: &State, ctx: Ctx) -> usize {
    (((size(st, ctx).0 - 2.0 * PAD) / cell(st)) as usize).max(1)
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let (w, list) = match st.cfg.search.emoji_window {
        StartSize::Small => (620.0f32, 320.0),
        StartSize::Normal => (800.0, 440.0),
        StartSize::Large => (1100.0, 660.0),
    };
    (w.min(ctx.w - 24.0), (PAD + TOP + 12.0 + list + 12.0 + FOOT + PAD).min(ctx.h - 24.0))
}

pub fn group_name(group: Option<usize>) -> &'static str {
    group.and_then(|g| GROUPS.get(g)).map_or_else(|| tr("Everything"), |g| tr(g))
}

pub fn draw(ui: &mut Ui, e: &Emojis) {
    let c = ui.c;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(TOP);
    button(ui, &mut top, true);
    let name = group_name(e.group);
    let r = top.cut_right((ui.p.measure(name, 13.0, 600) + 50.0).min(top.w * 0.4));
    top.cut_right(10.0);
    ui.plate(r, 14.0, c.well);
    ui.spot(r, name, 14.0, Act::Open(What::Menu(Menu::Emoji)));
    let mut r = r.inset(14.0, 0.0);
    ui.p.icon(g::DOWN, r.cut_right(12.0), 9.0, c.dim);
    r.cut_right(6.0);
    ui.text(name, r, 13.0, 600, c.text);
    ui.field(top, Field::Emoji, tr("Find an emoji or symbol"), Some(g::EMOJI), 15.0);
    a.cut_top(12.0);

    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(12.0);
    let hints = [("Enter", tr("Copy")), ("← ↑ ↓ →", tr("Choose")), ("Esc", tr("Back"))];
    let wide: f32 = hints.iter().map(|(k, what)| ui.p.measure(k, 11.0, 600) + ui.p.measure(what, 11.5, 400) + 37.0).sum();
    let wide = wide.min(foot.w * 0.6);
    keys(ui, foot.cut_right(wide).center(wide, 20.0), &hints);
    foot.cut_right(10.0);
    let Some(chosen) = e.chosen() else { return ui.empty(a, g::EMOJI, tr("Nothing found")) };
    let mut name = chosen.name.to_string();
    if let Some(first) = name.get(..1) {
        name = first.to_uppercase() + &name[1..];
    }
    let shown = foot.w - 6.0;
    while ui.p.measure(&name, 13.0, 600) > shown && name.pop().is_some() {}
    ui.text(&name, foot.inset(6.0, 0.0), 13.0, 600, c.text);

    let rows = e.rows(cols(ui.st, ui.ctx));
    let heads = if e.sections { e.found.chunk_by(|a, b| a.group == b.group).count() } else { 0 };
    ui.out.body = Some((a, rows.len() as f32 * cell(ui.st) + heads as f32 * HEAD));
}

pub fn button(ui: &mut Ui, top: &mut smooth_core::Rect, on: bool) {
    let c = ui.c;
    let b = top.cut_right(TOP);
    top.cut_right(10.0);
    if on {
        ui.p.fill(b, 14.0, c.accent);
    } else {
        ui.plate(b, 14.0, c.well);
    }
    ui.p.icon(g::EMOJI, b, 18.0, if on { c.on_accent } else { c.dim });
    let s = ui.spot(b, tr("Emoji"), 14.0, Act::Emoji(!on));
    s.role = Role::Toggle(on);
    s.tip = Some(tr("Emoji").into());
}

pub fn body(ui: &mut Ui, e: &Emojis) {
    let c = ui.c;
    let mut a = ui.p.area();
    let (cell, cols) = (cell(ui.st), cols(ui.st, ui.ctx));
    let mut group = None;
    for row in e.rows(cols) {
        let of = e.found[row.start].group;
        if e.sections && group != Some(of) {
            group = Some(of);
            ui.text(group_name(group), a.cut_top(HEAD).inset(8.0, 0.0), 12.5, 600, c.dim);
        }
        for (i, r) in row.zip(a.cut_top(cell).columns(cols, 0.0)) {
            let q = r.inset(2.0, 2.0);
            if i == e.at {
                ui.out.ring = Some((q, 13.0));
            }
            let s = ui.spot(q, e.found[i].name, 13.0, Act::Copy(e.found[i].sign.into()));
            s.role = Role::Radio(i == e.at);
            ui.p.emoji(e.found[i].sign, q, cell * 0.47, c.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};

    #[test]
    fn the_button_opens_the_emojis_and_every_cell_copies_its_own() {
        let easel = Easel::new();
        let mut st = state();
        for launcher in [false, true] {
            st.launcher = launcher;
            let size = super::super::start::size(&st, screen(1080.0));
            let out = easel.draw(&st, screen(1080.0), size, super::super::start::draw);
            assert!(out.spots.iter().any(|s| matches!(s.act, Act::Emoji(true))));
        }
        let mut e = Emojis::new(|_| true);
        e.at = 700;
        for window in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            for emoji in [EmojiSize::Small, EmojiSize::Normal, EmojiSize::Large, EmojiSize::Huge] {
                (st.cfg.search.emoji_window, st.cfg.search.emoji_size) = (window, emoji);
                let ctx = screen(1080.0);
                let out = easel.draw(&st, ctx, size(&st, ctx), |ui| draw(ui, &e));
                let (r, h) = out.body.unwrap();
                let out = easel.draw(&st, ctx, (r.w, r.h), |ui| {
                    let (st, c, mut out) = (ui.st, ui.c, Out::default());
                    ui.p.inner(smooth_core::rect(0.0, 0.0, r.w, h), |p| {
                        let mut inner = Ui::new(p, st, &c, ctx);
                        body(&mut inner, &e);
                        out = inner.out;
                    });
                    ui.out = out;
                });
                assert_eq!(out.spots.len(), e.found.len());
                assert!(out.spots.iter().zip(&e.found).all(|(s, e)| matches!(&s.act, Act::Copy(t) if t == e.sign)));
                let bottom = out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max);
                assert!((h - bottom).abs() < 4.0, "{h} {bottom}");
                assert!(out.spots.iter().all(|s| s.r.w >= cell(&st) - 4.1 && s.r.right() <= r.w), "{:?}", out.spots[0].r);
                assert!(out.ring.is_some());
            }
        }
    }
}
