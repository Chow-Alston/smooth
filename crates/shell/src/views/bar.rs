//! The bar: the islands and the pill at rest.
use super::alarms::{call, clocks, urgent};
use super::charge::{charge_rings, charges};
use crate::alarms::session_name;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::{Painter, Shared};
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::bluetooth::DeviceKind;
use smooth_core::charge::Charge;
use smooth_core::color::{vivid, washed, Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Edge, Island, Percentage, Status, Symbol};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, span, tr};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 42.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
pub(super) struct Flow<'u, 'a, 'p> {
    pub(super) ui: Option<&'u mut Ui<'a, 'p>>,
    pub(super) sh: &'u Shared,
    pub(super) c: Palette,
    pub(super) x: f32,
    pub(super) h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    pub(super) fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    pub(super) fn gap(&mut self, w: f32) {
        self.x += w;
    }
    pub(super) fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    pub(super) fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.wide(s, size, weight).max(self.wide(like, size, weight)).ceil() + 1.0;
        let sh = self.sh;
        self.add(w, |ui, r| {
            // Each in the middle of the island, two sizes next to each other could be a pixel apart. What is bigger stands alone.
            let up = if size < 14.0 { sh.baseline(s, size, weight) - sh.baseline("0", 13.0, 400) } else { 0.0 };
            ui.text(s, r.offset(0.0, -up), size, weight, col)
        });
    }
    fn wide(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.sh.measure(s, size, weight, None).0
    }
    pub(super) fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill { height(&st.pill()) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub fn pill_height(st: &State) -> f32 {
    height(&st.pill())
}
pub fn notice_size(st: &State, sh: &Shared) -> (f32, f32) {
    let Some(p) = st.notice() else { return (0.0, PILL_H) };
    let h = height(&p);
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    pill(&mut f, st, p);
    (f.x.ceil(), h)
}
pub fn notice(ui: &mut Ui) {
    let (st, c, a) = (ui.st, ui.c, ui.p.area());
    let sh = ui.p.shared();
    let Some(p) = st.notice() else { return };
    if let Some((label, act)) = tells(st, &p) {
        ui.spot(a, &label, a.h / 2.0, act).take = shot(st, &p);
    }
    pill(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h: a.h }, st, p);
}
fn shot(st: &State, p: &Pill) -> Option<u64> {
    st.shot.map(|s| s.id).filter(|_| *p == Pill::Shot)
}
fn height(p: &Pill) -> f32 {
    match p {
        Pill::Toast | Pill::Ring | Pill::Call | Pill::Later | Pill::Back => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar(Some(i))));
        s.detail = detail(st, i);
        s.take = shot(st, &st.pill()).filter(|_| i == Island::Pill);
        s.tip = match i {
            // A number alone says neither which limit it is nor whether that much is used or left.
            Island::Ai => Some(s.detail.clone()).filter(|d| !d.is_empty()),
            Island::ShowDesktop | Island::Spaces | Island::Settings => Some(s.label.clone()),
            _ => None,
        };
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

/// The meters that need no new picture while what they say stays the same.
pub fn meters(st: &State) -> [(u64, String); 3] {
    use super::topic::*;
    [(MEMORY, Island::Memory), (DISKS, Island::Disk), (TRAFFIC, Island::Network)].map(|(t, i)| (t, detail(st, i)))
}
/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {}", d.letter, tr("{} free").replace("{}", &bytes(d.free))),
            DiskShows::Activity => format!("{}: {}", d.letter, tr("{} active").replace("{}", &percent(d.busy))),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}: {}", p.name, super::widgets::window_name(&w), limit(&st.cfg.ai, w.used))).collect();
            all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Charge => charges(st.charges.iter().filter_map(Charge::level)),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => tells(st, &st.pill()),
        Island::Music => Some((song_name(st)?, Act::Toggle(What::Widget(i)))),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Alarms => w("Alarms"),
        Island::Shutdown => w("Shut down timer"),
        Island::Charge => w("Device charge"),
        Island::Spaces => w("Spaces"),
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::Settings => Some((super::settings::island_name(i).into(), Act::Toggle(What::Settings(Page::General)))),
        Island::Stopwatch | Island::Calculator | Island::Notes | Island::Habits | Island::Subscriptions | Island::Mail => Some((super::settings::island_name(i).into(), Act::Toggle(What::Widget(i)))),
        Island::Status | Island::Apps | Island::Tray | Island::Mutes => None,
    }
}

fn song_name(st: &State) -> Option<String> {
    st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))
}
fn tells(st: &State, p: &Pill) -> Option<(String, Act)> {
    Some(match p {
        Pill::Toast => {
            let t = st.toast.as_ref()?;
            (
                format!("{}: {}. {}", t.note.whole_sender(), t.note.title, t.note.body),
                match &t.to {
                    To::Sender => Act::NoteOpen(t.note.id),
                    To::Thread(id) => Act::Agent(id.clone()),
                    To::Update => Act::Open(What::Update),
                    To::Day(d) => Act::ShowDay(*d),
                    To::Note(id) => Act::Tool(ToolAct::NoteOpen(*id)),
                    To::Widget(i) => Act::Open(What::Widget(*i)),
                    To::Mail(key) => Act::Mail(crate::mail::Do::Open(key.clone())),
                },
            )
        }
        Pill::Agents => match st.busy_agents()[..] {
            [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
            _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
        },
        Pill::Ring => (tr("Alarm").into(), Act::Open(What::Widget(Island::Alarms))),
        Pill::Call => (tr("Calls on the phone").into(), Act::None),
        Pill::Talk => (format!("{}, {}", st.app_name(&st.program(&st.talk.as_ref()?.app)), tr("In a call")), Act::Toggle(What::Home)),
        Pill::Later => (session_name(st.later_act).into(), Act::Open(What::Widget(Island::Shutdown))),
        Pill::Back => (tr("Open your apps again?").into(), Act::Open(What::Settings(Page::Spaces))),
        Pill::Shot => (tr("Screenshot copied").into(), Act::Open(What::Shot)),
        Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
        Pill::Media => (song_name(st)?, Act::Toggle(What::Home)),
        _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
    })
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    smooth_core::i18n::percent((v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
const CALL_TIME: &str = "0:00:00";
const LOAD: (f32, f32) = (0.8, 0.92);
const NEARLY: f32 = 0.85;

fn step(v: f32, at: (f32, f32), colors: [Color; 3]) -> Color {
    colors[usize::from(v > at.0) + usize::from(v > at.1)]
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    step(v, LOAD, [c.accent, c.warn, c.bad])
}
pub struct Usage {
    pub fill: Color,
    pub ring: Color,
    /// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
    pub track: Color,
    pub ink: Color,
}
pub fn own_color(st: &State, c: &Palette, p: &smooth_core::usage::Plan) -> Option<Color> {
    let before = || st.accounts.iter().take_while(|x| x.id != p.id).filter(|x| x.maker == p.maker).count().min(2);
    let brand = smooth_core::usage::brand(&p.maker);
    let own = if c.dark { brand.dark } else { brand.light };
    st.cfg.ai.colours.then(|| own.mix(c.text, 0.35 * before() as f32))
}
pub fn usage(c: &Palette, own: Option<Color>, used: f32) -> Usage {
    if let Some(fill) = own {
        let low = used > NEARLY;
        return Usage { fill, ring: fill, track: if low { c.bad.alpha(0.45) } else { c.track }, ink: if low { c.bad } else { c.text } };
    }
    let (fill, calm) = (load_color(c, used), used <= LOAD.0);
    Usage { fill, ring: if calm { c.dim } else { fill }, track: if calm { c.track } else { fill.alpha(0.3) }, ink: if calm { c.text } else { fill } }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let words = if ai.count == Count::Left { tr("{} left") } else { tr("{} used") };
    words.replace("{}", &percent(ai.shown(used / 100.0)))
}
pub fn speed(v: f64) -> String {
    format!("{}{}", bytes(v as u64), tr("/s"))
}

pub(super) const GAUGE: f32 = 24.0;
pub(super) const GAUGE_GAP: f32 = 7.0;
fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let fill = load_color(&f.c, v);
    ringed(f, v, fill, glyph);
}
pub(super) fn ringed(f: &mut Flow, v: f32, fill: Color, glyph: char) {
    let c = f.c;
    f.add(GAUGE, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, fill, c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy | Sky::Fog => "☁️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
const CLOUD: f32 = 0.86;
const LIFT: f32 = 0.2;
const MIST: [(f32, f32, f32); 2] = [(0.16, 0.76, 0.34), (0.3, 0.9, 0.54)];
const MIST_THICK: f32 = 0.1;

pub fn sky(p: &Painter, c: &Palette, s: Sky, day: bool, r: Rect, size: f32, align: Align) {
    let glyph = sky_glyph(s, day);
    if s != Sky::Fog {
        return p.text(glyph, r, Ui::style(size, 400, c.text, align));
    }
    let w = p.measure(glyph, size, 400);
    let x = if matches!(align, Align::Center) { r.cx() - w / 2.0 } else { r.x };
    p.text(glyph, rect(x, r.y - size * LIFT, w, r.h), Ui::style(size * CLOUD, 400, c.text, Align::Center));
    let thick = (size * MIST_THICK).max(1.4);
    for (from, to, down) in MIST {
        p.fill(rect(x + w * from, r.cy() + size * down - thick / 2.0, w * (to - from), thick), thick / 2.0, c.dim);
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    level_glyph(st.sound.volume, st.sound.muted)
}
pub fn level_glyph(level: f32, muted: bool) -> char {
    match (level * 100.0) as u32 {
        _ if muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else if b.saver {
        g::SAVER[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

/// What stands out about a battery. `rest` is for one that is simply there.
pub fn battery_color(b: &smooth_platform::power::Battery, c: &Palette, rest: Color) -> Color {
    if b.percent <= 10 && !b.plugged {
        c.bad
    } else if b.saver {
        c.warn
    } else if b.charging {
        c.good
    } else {
        rest
    }
}

pub fn device_glyph(k: DeviceKind) -> char {
    match k {
        DeviceKind::Other => g::BLUETOOTH,
        DeviceKind::Headphones => g::HEADPHONES,
        DeviceKind::Speaker => g::SPEAKER,
        DeviceKind::Keyboard => g::KEYBOARD,
        DeviceKind::Mouse => g::MOUSE,
        DeviceKind::Gamepad => g::GAMEPAD,
        DeviceKind::Phone => g::PHONE,
    }
}
/// The battery of a device is nobody's business until it runs out.
pub fn device_color(percent: u8, c: &Palette) -> Color {
    match percent {
        0..=10 => c.bad,
        11..=Status::LOW => c.warn,
        _ => c.dim,
    }
}

/// The symbols that open the quick settings, from left to right.
fn symbols(st: &State) -> Vec<Symbol> {
    let all = [
        (Symbol::Microphone, !st.in_use.microphone.is_empty()),
        (Symbol::Camera, !st.in_use.camera.is_empty()),
        (Symbol::Network, true),
        (Symbol::Sound, true),
        (Symbol::Battery, st.battery.is_some()),
    ];
    all.into_iter().filter(|(s, there)| *there && st.cfg.status.shows(*s)).map(|(s, _)| s).collect()
}
/// Is there always one of them to click on? What is only in use now and then does not count.
pub fn opens_quick(st: &State) -> bool {
    symbols(st).iter().any(|s| !matches!(s, Symbol::Microphone | Symbol::Camera))
}
/// What they say, in words.
pub fn status(st: &State) -> Vec<String> {
    let words = |s: &Symbol| match s {
        Symbol::Microphone => Some(tr("{} is listening").replace("{}", &st.app_name(st.in_use.microphone.first()?))),
        Symbol::Camera => Some(format!("{}: {}", tr("Camera in use"), st.app_name(st.in_use.camera.first()?))),
        Symbol::Network if st.net.flight => Some([tr("Airplane mode"), &st.net.name].join(" ").trim_end().to_string()),
        Symbol::Network if st.net.name.is_empty() => Some(tr("Not connected").to_string()),
        Symbol::Network => Some(st.net.name.clone()),
        Symbol::Sound if st.sound.muted => Some(tr("Muted").to_string()),
        Symbol::Sound => Some(format!("{} {}", tr("Volume"), percent(st.sound.volume))),
        Symbol::Battery => st.battery.as_ref().map(|b| format!("{}, {}", smooth_core::i18n::percent(b.percent), super::quick::battery(b))),
        _ => None,
    };
    symbols(st).iter().filter_map(words).collect()
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().flat_map(|key| st.tray.iter().enumerate().filter(move |(_, t)| t.available() && t.pin_key == *key).map(|(i, _)| i))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

/// One button for the microphones and one for what is heard.
fn mutes(f: &mut Flow, st: &State) {
    let c = f.c;
    let mic = st.sound.deaf.map(|off| (g::MIC, off, if off { tr("Unmute the microphone in Windows") } else { tr("Mute the microphone in Windows") }, Act::Deafen(!off)));
    let off = st.sound.muted;
    let sound = (g::HEADPHONES, off, if off { tr("Unmute the sound") } else { tr("Mute the sound") }, Act::Mute);
    f.gap(5.0);
    for (k, (glyph, off, label, act)) in mic.into_iter().chain([sound]).enumerate() {
        f.gap(if k > 0 { 6.0 } else { 0.0 });
        f.add(30.0, |ui, r| {
            let r = r.center(30.0, 30.0);
            let ink = if off { c.bad } else { c.text };
            ui.p.fill(r, 15.0, if off { c.bad.alpha(0.2) } else { c.track });
            ui.p.icon(glyph, r, 15.0, ink);
            if off {
                let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                ui.p.trace(&[(x - 7.5, y - 7.5), (x + 7.5, y + 7.5)], false, 1.6, ink);
            }
            let s = ui.spot(r, label, 15.0, act);
            s.tip = Some(label.into());
            s.alt = Act::Open(What::Menu(Menu::Bar(Some(Island::Mutes))));
        });
    }
    f.gap(5.0);
}

fn song(f: &mut Flow, st: &State) {
    let (c, top) = (f.c, ((f.h - 34.0) / 2.0).floor());
    let Some(t) = &st.track else { return };
    f.gap(8.0);
    f.add(30.0, |ui, r| {
        let r = r.center(30.0, 30.0);
        match &st.cover {
            Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
            None => ui.picture(&IconRef::App(t.app.clone()), r),
        }
    });
    f.gap(10.0);
    let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
    let shown = w.clamp(60.0, 210.0);
    f.add(shown, |ui, r| {
        let full = ui.p.measure(&t.title, 13.0, 600);
        let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, top, r.w, 18.0), Some(rect(r.x, top + 17.0, r.w, 16.0))) };
        let style = Ui::style(13.0, 600, c.text, Align::Left);
        if full > r.w && st.cfg.look.marquee && st.look.animations {
            ui.out.marquee = Some((title, t.title.clone(), style));
        } else {
            ui.p.text(&t.title, title, style);
        }
        if let Some(a) = artist {
            ui.text(&t.artist, a, 11.5, 400, c.dim);
        }
    });
    f.gap(14.0);
    let (wide, bars) = super::player::looks(st.cfg.home.player).wave;
    f.add(wide, |ui, r| ui.out.wave = Some((r.center(wide, 20.0), music_color(st, &ui.c), bars)));
    f.gap(16.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st, st.pill()),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::Charge => return charge_rings(f, st),
        Island::Mutes => return mutes(f, st),
        Island::Music => return song(f, st),
        Island::ShowDesktop => return f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 18.0, c.text)),
        Island::Spaces => return f.add(H, |ui, r| ui.p.icon(g::WINDOW, r, 17.0, c.text)),
        Island::Settings => return f.add(H, |ui, r| ui.p.icon(g::SETTINGS, r, 17.0, c.text)),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, tip: Option<String>, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar(Some(Island::Status))));
                    s.detail = detail;
                    s.tip = tip;
                }
            };
            if let Some(w) = st.weather.as_ref().filter(|_| st.cfg.status.shows(Symbol::Weather)) {
                chunk(f, tr("Weather"), degrees(st, w.temp), None, Act::Toggle(What::Weather), &mut |f| {
                    let wide = f.sh.measure(sky_glyph(w.sky, w.day), 14.0, 400, None).0.ceil() + 1.0;
                    f.add(wide, |ui, r| sky(ui.p, &c, w.sky, w.day, r, 14.0, Align::Left));
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            if let Some(l) = st.keyboard.layout() {
                chunk(f, tr("Keyboard language"), l.name.clone(), Some(l.name.clone()), Act::Open(What::Menu(Menu::Keyboard)), &mut |f| {
                    // As wide as the widest of them, so that the clock stays where it is.
                    let widest = st.keyboard.layouts.iter().map(|l| l.short.as_str()).max_by(|a, b| f.wide(a, 12.5, 600).total_cmp(&f.wide(b, 12.5, 600)));
                    f.sized(st.keyboard.sign.unwrap_or(&l.short), widest.unwrap_or(""), 12.5, 600, c.dim);
                });
            }
            let shown = symbols(st);
            if !shown.is_empty() {
                let words = status(st);
                chunk(f, tr("Quick settings"), words.join(", "), Some(words.join(" · ")), Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                    for (n, s) in shown.iter().enumerate() {
                        if n > 0 {
                            f.gap(if matches!(shown[n - 1], Symbol::Microphone | Symbol::Camera) { 7.0 } else { 8.0 });
                        }
                        match (s, &st.battery) {
                            (Symbol::Microphone, _) => f.icon(g::MIC, 13.0, c.warn),
                            (Symbol::Camera, _) => f.icon(g::CAMERA, 13.0, c.good),
                            // Wi-Fi can stay on in airplane mode, and then nothing else would tell.
                            (Symbol::Network, _) if st.net.flight => f.icon(g::AIRPLANE, 15.0, c.text),
                            (Symbol::Network, _) => f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim }),
                            (Symbol::Sound, _) => f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text }),
                            (Symbol::Battery, Some(b)) => {
                                f.icon(battery_glyph(b), 17.0, battery_color(b, &c, c.text));
                                let low = b.percent <= Status::LOW && !b.plugged;
                                let number = match st.cfg.status.battery_percent {
                                    Percentage::Always => true,
                                    Percentage::Low => low,
                                    Percentage::Never => false,
                                };
                                if number {
                                    f.gap(3.0);
                                    f.sized(&smooth_core::i18n::percent(b.percent), &percent(1.0), 12.5, 400, c.dim);
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }
            let date = st.bar_date(st.cfg.status.date);
            // With everything hidden there would be no island left to click on.
            let clock = st.cfg.status.shows(Symbol::Clock) || date.is_empty() && f.x == 6.0;
            if !clock && date.is_empty() {
                f.gap(6.0);
                return;
            }
            let long = smooth_core::i18n::long_date(day);
            chunk(f, tr("Home"), format!("{long}, {}", st.clock(minutes(st.now))), Some(smooth_core::i18n::capital(&long)), Act::Toggle(What::Home), &mut |f| {
                let (time, like) = (st.bar_clock(st.now), st.bar_clock(20 * 3600));
                if !clock {
                    return f.text(&date, 13.0, 400, c.dim);
                }
                if st.cfg.status.two_lines && !date.is_empty() {
                    let w = f.wide(&date, 11.0, 400).max(f.wide(&time, 12.5, 600)).max(f.wide(&like, 12.5, 600)).ceil() + 1.0;
                    return f.add(w, |ui, r| {
                        ui.center(&time, rect(r.x, r.cy() - 16.0, r.w, 17.0), 12.5, 600, c.text);
                        ui.center(&date, rect(r.x, r.cy() + 1.0, r.w, 14.0), 11.0, 400, c.dim);
                    });
                }
                if !date.is_empty() {
                    f.text(&date, 13.0, 400, c.dim);
                    f.gap(7.0);
                }
                f.sized(&time, &like, 13.5, 600, c.text);
            });
            f.gap(6.0);
            return;
        }
        Island::Alarms | Island::Shutdown | Island::Stopwatch | Island::Calculator | Island::Notes | Island::Habits | Island::Subscriptions | Island::Mail => return clocks(f, st, i),
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), &percent(1.0), 13.0, 600, c.text);
            f.gap(6.0);
            // As wide as with a digit after the point, which is not always there.
            const GB: u64 = 1 << 30;
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total / GB * GB + GB * 4 / 5), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), &percent(1.0), 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), &percent(1.0), 13.0, 600, c.text);
                }
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.written());
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            let none = on_bar(st).next().is_none();
            if cfg.detail == Detail::Rings || none {
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    if none {
                        ui.p.ring(r.cx(), r.cy(), 10.6, 2.3, 0.0, c.dim, c.track);
                    }
                    for (i, (p, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        let u = usage(&c, own_color(st, &c, p), v);
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), u.ring, u.track);
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                let u = usage(&c, own_color(st, &c, p), v);
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, u.fill, u.track));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), &percent(1.0), 13.0, 600, u.ink);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match st.desktops.get(&ctx.monitor) {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

/// Where the icon of an app goes, and the top of its dot. Icons grow away from the edge of the screen, so the dot is on
/// the side of the edge.
fn places(r: Rect, icon: f32, edge: Edge) -> (Rect, f32) {
    let (up, dot) = if edge == Edge::Top { (-1.0, r.y + 2.6) } else { (1.0, r.bottom() - 6.0) };
    (rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - up, icon, icon), dot)
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = st.cfg.bar.labels.then(|| name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let (icon, dot) = places(r, icon, st.cfg.bar.edge);
            let draw = match st.app_icon(&t.id) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            let draw = match st.badge(t) {
                Some(b) => Drawn::Badged(Box::new(draw), b.clone()),
                None => draw,
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, dot, w, 3.4), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t) || st.badge(t).is_some());
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { tr("User") } else { &st.cfg.general.name };
    format!("{hello}, {name}")
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State, pal: &Palette) -> Color {
    match &st.cover {
        Some(c) if st.cfg.look.album_colour => c.2.first().map_or(pal.text.mix(pal.dim, 0.35), |t| vivid(*t)),
        _ => pal.accent,
    }
}
pub fn music_wash(st: &State, pal: &Palette) -> Vec<Color> {
    match &st.cover {
        Some(c) if st.cfg.look.album_colour => washed(&c.2, pal.dark),
        _ => vec![pal.accent.alpha(0.26), pal.accent.alpha(0.07)],
    }
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State, what: Pill) {
    let c = f.c;
    match what {
        Pill::Idle => {
            f.gap(20.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => song(f, st),
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Talk => {
            let Some(t) = &st.talk else { return };
            let (app, muted) = (st.program(&t.app), st.in_use.muted);
            let (name, time) = (st.app_name(&app), countdown(t.since.elapsed().as_secs() as i64));
            f.gap(10.0);
            f.add(28.0, |ui, r| ui.picture(&IconRef::App(app), r.center(28.0, 28.0)));
            f.gap(10.0);
            let w = f.sh.measure(&name, 13.0, 600, None).0.max(f.sh.measure(CALL_TIME, 11.5, 400, None).0).clamp(40.0, 180.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(&name, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(&time, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (glyph, label, ink) = if muted { (g::MIC_OFF, tr("Unmute the microphone in Windows"), c.bad) } else { (g::MIC, tr("Mute the microphone in Windows"), c.dim) };
                ui.p.icon(glyph, r, 15.0, ink);
                ui.spot(r, label, 15.0, Act::Microphone(!muted)).tip = Some(label.into());
            });
            f.gap(8.0);
        }
        Pill::Ring | Pill::Call | Pill::Later | Pill::Back => {
            if let Some(x) = call(st) {
                urgent(f, x);
            }
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let site = n.source.as_ref().map_or(0.0, |s| (f.sh.measure(s, 11.5, 400, None).0 + 10.0).min(165.0));
            let w = (f.sh.measure(&n.title, 13.5, 600, None).0 + site).max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.headline(if n.title.is_empty() { &n.app } else { &n.title }, n.source.as_deref(), rect(r.x, 11.0, r.w, 20.0), 13.5);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot copied"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = match &st.volume_of {
                Some((app, level)) => {
                    f.gap(12.0);
                    f.add(24.0, |ui, r| ui.picture(&IconRef::App(st.cfg.bar.icons.get(app).unwrap_or(app).clone()), r.center(24.0, 24.0)));
                    *level
                }
                None => {
                    f.gap(16.0);
                    f.icon(volume_glyph(st), 16.0, c.text);
                    if st.sound.muted {
                        0.0
                    } else {
                        st.sound.volume
                    }
                }
            };
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                ui.meter(rect(r.x, r.cy() - 3.0, r.w, 6.0), v, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), &percent(1.0), 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Keyboard => {
            let Some(l) = st.keyboard.layout() else { return };
            f.gap(16.0);
            f.icon(g::KEYBOARD, 16.0, c.dim);
            f.gap(11.0);
            let w = f.wide(&l.name, 13.5, 600).min(230.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&l.name, r, 13.5, 600, c.text));
            f.gap(18.0);
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&tr("Code from {}").replace("{}", &k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    fn plain() -> smooth_platform::util::SystemLook {
        smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None }
    }
    #[test]
    fn usage_keeps_its_own_colour_and_warns_in_red() {
        for dark in [true, false] {
            let c = super::Palette::liquid(dark, super::Color::WHITE, 0.6);
            let own = Some(smooth_core::usage::brand("Claude").dark);
            let of = |v: f32| super::usage(&c, own, v);
            assert_eq!([0.3, 0.7, 0.9].map(|v| Some(of(v).fill)), [own; 3]);
            assert_eq!([0.3, 0.7, 0.9].map(|v| of(v).ink), [c.text, c.text, c.bad]);
            assert_eq!([of(0.7).track, of(1.0).track], [c.track, c.bad.alpha(0.45)]);
            assert_eq!([0.0, 0.8, 0.81, 0.92, 0.93, 1.0].map(|v| super::usage(&c, None, v).fill), [c.accent, c.accent, c.warn, c.warn, c.bad, c.bad]);
            assert_eq!([0.3, 0.7, 0.9].map(|v| super::usage(&c, None, v).ring), [c.dim, c.dim, c.warn]);
        }
    }
    #[test]
    fn buttons_without_a_panel_of_their_own() {
        use super::*;
        let st = State::new(Default::default(), plain());
        assert!(matches!(whole(&st, Island::ShowDesktop), Some((_, Act::ShowDesktop))));
        assert!(matches!(whole(&st, Island::Settings), Some((_, Act::Toggle(What::Settings(_))))));
    }

    #[test]
    fn a_limit_says_whether_it_is_used_or_left() {
        use super::*;
        let says = |count| limit(&Ai { count, ..Default::default() }, 62.0);
        assert_eq!((says(Count::Used), says(Count::Left)), ("62% used".into(), "38% left".into()));
    }

    #[test]
    fn a_meter_is_painted_again_only_when_it_says_something_else() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        (st.stats.mem_total, st.stats.mem_used) = (32 << 30, 8 << 30);
        let was = meters(&st);
        st.stats.mem_used += 1000;
        assert_eq!(meters(&st), was);
        st.stats.mem_used += 1 << 30;
        let now = meters(&st);
        assert_ne!(now[0], was[0]);
        assert_eq!(now[1..], was[1..]);
    }

    #[test]
    fn a_magnified_icon_leaves_its_dot_free() {
        use super::*;
        use smooth_core::config::Bar;
        let slot = rect(0.0, 0.0, SLOT, PILL_H);
        for size in [Bar::ICON_SIZE_MIN, 26.0, Bar::ICON_SIZE_MAX] {
            let big = size * crate::surface::GROWTH;
            let (icon, dot) = places(slot, size, Edge::Bottom);
            assert!(icon.bottom() <= dot && icon.bottom() - big < icon.y);
            let (icon, dot) = places(slot, size, Edge::Top);
            assert!(dot + 3.4 <= icon.y && icon.y + big > icon.bottom());
        }
    }

    #[test]
    fn the_island_says_only_what_it_shows() {
        use super::*;
        let mut st = State::new(Default::default(), plain());
        st.sound.volume = 0.4;
        let says = |st: &State| status(st).join(" · ");
        assert_eq!(says(&st), "Not connected · Volume 40%");
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(125) });
        assert_eq!(says(&st), "Not connected · Volume 40% · 78%, 2h 5m left");
        (st.battery, st.sound.muted) = (None, true);
        assert_eq!(says(&st), "Not connected · Muted");
        st.net.name = "Lighthouse".into();
        st.cfg.status.show(Symbol::Sound, false);
        assert_eq!((says(&st), opens_quick(&st)), ("Lighthouse".into(), true));
        st.net.flight = true;
        assert_eq!(says(&st), "Airplane mode Lighthouse");
        st.cfg.status.show(Symbol::Network, false);
        st.in_use.microphone = vec!["C:\\Recorder.exe".into()];
        assert_eq!((symbols(&st), opens_quick(&st)), (vec![Symbol::Microphone], false), "a program that listens does not do so for ever");
        assert_eq!(says(&st), "Recorder is listening");
        // With nothing left the time stays, or there would be nothing to point at.
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 0, monitor: 1, w: 1920.0, h: 1080.0, flat: true };
        st.cfg.status.date = smooth_core::config::DateShows::Off;
        st.cfg.status.hidden = vec![Symbol::Clock];
        let whole = size(&st, &sh, ctx, Island::Status).0;
        st.cfg.status.hidden = Symbol::ALL.to_vec();
        let time = size(&st, &sh, ctx, Island::Status).0;
        assert!(time > 40.0 && time < whole, "{time} {whole}");
    }
    #[test]
    fn a_battery_stands_out_when_something_is_up() {
        use super::*;
        let c = State::new(Default::default(), plain()).pal;
        let look = |percent, charging, plugged, saver| {
            let b = smooth_platform::power::Battery { percent, charging, plugged, saver, minutes: None };
            (battery_glyph(&b), battery_color(&b, &c, c.text))
        };
        assert_eq!(look(48, false, false, false), (g::BATTERY[5], c.text));
        assert_eq!(look(62, true, true, false), (g::CHARGING[6], c.good));
        assert_eq!(look(100, false, true, false), (g::CHARGING[10], c.text), "full and plugged in all day is no news");
        assert_eq!(look(18, false, false, true), (g::SAVER[2], c.warn));
        assert_eq!(look(8, false, false, true), (g::SAVER[1], c.bad), "nearly empty counts for more");
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
