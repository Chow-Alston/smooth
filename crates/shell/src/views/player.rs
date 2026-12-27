use super::bar::{level_glyph, music_color, music_wash};
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::Player;
use smooth_core::date::countdown;
use smooth_core::i18n::tr;
use smooth_core::lyrics::{passed, Line};
use smooth_core::{rect, Rect};
use smooth_platform::media::{Cmd, Track};

pub struct Looks {
    pub height: f32,
    pub wave: (f32, usize),
}
pub const SMALL_WAVE: (f32, usize) = (26.0, 5);
const VERSE: f32 = 88.0;
const ROUND: f32 = 18.0;
const KEYS: f32 = 128.0;
const VOLUME: f32 = 138.0;
const BARS: usize = 60;
const SHADE: [(f32, Color); 3] = [(0.0, Color::BLACK.alpha(0.3)), (0.4, Color::BLACK.alpha(0.42)), (1.0, Color::BLACK.alpha(0.78))];

pub fn looks(p: Player) -> Looks {
    let (height, wave) = match p {
        Player::Classic => (116.0, SMALL_WAVE),
        Player::Waves => (168.0, (52.0, 11)),
        Player::Picture => (168.0, SMALL_WAVE),
        Player::Compact => (62.0, SMALL_WAVE),
    };
    Looks { height, wave }
}

pub fn verse(st: &State) -> Option<&[Line]> {
    let on = st.cfg.home.media && st.cfg.home.lyrics;
    st.lyrics.lines_of(st.track.as_ref().filter(|_| on)?)
}
pub fn verse_height(st: &State) -> f32 {
    verse(st).map_or(0.0, |_| VERSE)
}
pub fn draw_verse(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some((lines, t)) = verse(st).zip(st.track.as_ref()) else { return };
    ui.p.fill(r, ROUND, c.card);
    let mut a = r.inset(16.0, 8.0);
    let n = passed(lines, t.now());
    let text = |i: Option<usize>| i.and_then(|i| lines.get(i)).map_or("", |l| if l.text.is_empty() { "♪" } else { &l.text });
    let faint = |r: Rect, s: &str| ui.center(s, r, 12.0, 400, c.faint);
    faint(a.cut_top(17.0), text(n.checked_sub(2)));
    faint(a.cut_bottom(17.0), text(Some(n)));
    let now = n.checked_sub(1).map_or("♪", |i| text(Some(i)));
    let wide = ui.p.measure(now, 15.0, 600) > a.w;
    let size = if wide { 13.0 } else { 15.0 };
    ui.p.text(now, a, TextStyle { size, weight: 600, align: Align::Center, color: c.text, wrap: wide });
}

fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = smooth_core::tasks::media_owner(source, windows) {
        return Some(Act::App(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = smooth_core::tasks::match_app(source, source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

pub fn draw(ui: &mut Ui, r: Rect, style: Player) {
    let st = ui.st;
    let Some(t) = &st.track else { return };
    let usual = ui.c;
    match (style, &st.cover) {
        (Player::Picture, Some(k)) => {
            ui.p.image(&k.1, r, ROUND, 1.0);
            ui.p.fill_gradient(r, ROUND, &SHADE, false);
            let white = |a: f32| Color::WHITE.alpha(a);
            ui.c = Palette { dark: true, text: white(1.0), dim: white(0.8), faint: white(0.6), track: white(0.3), ..usual };
            big(ui, r.inset(16.0, 14.0), t, Color::WHITE);
        }
        (style, _) => {
            let wash = music_wash(st, &usual);
            let last = (wash.len() - 1).max(1) as f32;
            let stops: Vec<_> = wash.into_iter().enumerate().map(|(i, c)| (i as f32 / last, c)).collect();
            ui.p.fill_gradient(r, ROUND, &stops, true);
            let tint = music_color(st, &usual);
            match style {
                Player::Classic => classic(ui, r.inset(12.0, 12.0), t, tint),
                Player::Waves => waves(ui, r.inset(14.0, 12.0), t, tint),
                Player::Picture => big(ui, r.inset(16.0, 14.0), t, tint),
                Player::Compact => compact(ui, r.inset(10.0, 0.0), t, tint),
            }
        }
    }
    ui.c = usual;
}

fn classic(ui: &mut Ui, mut a: Rect, t: &Track, tint: Color) {
    let open = player_target(ui.st, &t.app);
    art(ui, a.cut_left(92.0), 13.0, t, &open);
    a.cut_left(14.0);
    names(ui, a.cut_top(40.0), t, open);
    let keys = a.cut_bottom(32.0);
    seek(ui, rect(a.x, a.y + 2.0, a.w, 16.0), t, tint);
    controls(ui, keys, t, tint);
}
fn waves(ui: &mut Ui, mut a: Rect, t: &Track, tint: Color) {
    let open = player_target(ui.st, &t.app);
    let mut top = a.cut_top(44.0);
    art(ui, top.cut_left(44.0), 11.0, t, &open);
    top.cut_left(12.0);
    names(ui, rect(top.x, top.y + 2.0, top.w, 40.0), t, open);
    let keys = a.cut_bottom(32.0);
    a.cut_top(8.0);
    ui.out.wave = Some((a.cut_top(34.0), tint, BARS));
    seek(ui, rect(a.x, a.y + 5.0, a.w, 16.0), t, tint);
    controls(ui, keys, t, tint);
}
fn big(ui: &mut Ui, mut a: Rect, t: &Track, tint: Color) {
    let open = player_target(ui.st, &t.app);
    let keys = a.cut_bottom(32.0);
    a.cut_bottom(6.0);
    let line = a.cut_bottom(18.0);
    a.cut_bottom(4.0);
    names(ui, a.cut_bottom(40.0), t, open);
    seek(ui, line, t, tint);
    controls(ui, keys, t, tint);
}
fn compact(ui: &mut Ui, mut a: Rect, t: &Track, tint: Color) {
    let open = player_target(ui.st, &t.app);
    art(ui, a.cut_left(42.0).center(42.0, 42.0), 10.0, t, &open);
    a.cut_left(12.0);
    transport(ui, a.cut_right(KEYS), t);
    a.cut_right(8.0);
    names(ui, rect(a.x, a.y + 6.0, a.w, 40.0), t, open);
    if t.duration > 0.0 {
        track(ui, rect(a.x, a.bottom() - 16.0, a.w, 12.0), t, tint, 3.0);
    }
}

fn art(ui: &mut Ui, r: Rect, radius: f32, t: &Track, open: &Option<Act>) {
    match &ui.st.cover {
        Some(k) => ui.p.image(&k.1, r, radius, 1.0),
        None => {
            ui.p.fill(r, radius, ui.c.track);
            ui.picture(&IconRef::App(t.app.clone()), r.center(r.w * 0.48, r.h * 0.48));
        }
    }
    if let Some(act) = open {
        ui.spot(r, tr("Open"), radius, act.clone()).detail = t.title.clone();
    }
}
fn names(ui: &mut Ui, mut top: Rect, t: &Track, open: Option<Act>) {
    let c = ui.c;
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(Cmd::Other));
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        ui.spot(hit, tr("Open"), 8.0, act).detail = t.title.clone();
    }
}
fn seek(ui: &mut Ui, mut line: Rect, t: &Track, tint: Color) {
    if t.duration <= 0.0 {
        return;
    }
    let c = ui.c;
    let end = countdown(t.duration as i64);
    let w = ui.p.measure(&end, 11.5, 400) + 10.0;
    ui.text(&countdown(t.now() as i64), line.cut_left(w), 11.5, 400, c.dim);
    ui.right(&end, line.cut_right(w), 11.5, 400, c.dim);
    track(ui, line, t, tint, 4.0);
}
fn track(ui: &mut Ui, line: Rect, t: &Track, tint: Color, thick: f32) {
    let v = (t.now() / t.duration) as f32;
    let at = bar(ui, line, v, tint, thick);
    if t.can_seek {
        ui.p.circle(at, line.cy(), thick + 1.0, tint.mix(ui.c.text, 0.3));
        let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}
fn bar(ui: &mut Ui, line: Rect, v: f32, tint: Color, thick: f32) -> f32 {
    let bar = rect(line.x, line.cy() - thick / 2.0, line.w, thick);
    ui.p.fill(bar, thick / 2.0, ui.c.track);
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(thick), thick), thick / 2.0, tint);
    bar.x + bar.w * v
}
fn controls(ui: &mut Ui, mut keys: Rect, t: &Track, tint: Color) {
    let m = keys.cut_left(KEYS).offset(if t.can_prev { -8.0 } else { -48.0 }, 0.0);
    volume(ui, keys.cut_right(VOLUME), tint);
    transport(ui, m, t);
}
fn transport(ui: &mut Ui, r: Rect, t: &Track) {
    transport_keys(ui, r, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
}

pub fn transport_keys(ui: &mut Ui, keys: Rect, playing: bool, prev: Option<Cmd>, toggle: Option<Cmd>, next: Option<Cmd>) {
    let c = ui.c;
    let m = keys.center(KEYS, 32.0);
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = if c.dark { rgb(0x111114) } else { Color::WHITE };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn volume(ui: &mut Ui, mut r: Rect, tint: Color) {
    let st = ui.st;
    let (label, level, muted, mute, slide) = match st.player() {
        Some(s) => (tr("Volume of {}").replace("{}", &st.app_name(st.track.as_ref().map_or("", |t| &t.app))), s.volume, s.muted, Act::MuteApp(s.exe.clone(), !s.muted), Slide::App(s.exe.clone())),
        None => (tr("Volume").to_string(), st.sound.volume, st.sound.muted, Act::Mute, Slide::Volume),
    };
    let button = r.cut_left(28.0).center(28.0, 28.0);
    ui.icon_button(button, level_glyph(level, muted), if muted { tr("Unmute") } else { tr("Mute") }, mute);
    r.cut_left(8.0);
    let v = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    let line = rect(r.x, r.cy() - 8.0, r.w - 5.0, 16.0);
    let at = bar(ui, line, v, tint, 4.0);
    ui.p.circle(at, line.cy(), 5.0, tint.mix(ui.c.text, 0.3));
    let s = ui.spot(line, &label, 0.0, Act::Slide(slide));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
    s.tip = Some(label.clone());
}
