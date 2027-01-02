use crate::ask::Audience;
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{floats, in_the_middle, movable, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::share::ShareField;
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::tempo::Tempo;
use crate::ui::g;
use crate::update::{Answer, Trouble};
use crate::views::{self, bar, topic};
use crate::win::{self, Call, Ev};
use smooth_compose::genie::Way;
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Maker, Phase};
use smooth_core::blink::{self, Blinks};
use smooth_core::charge::{Charge, Kind, Warner};
use smooth_core::color::Color;
use smooth_core::config::{
    Again, Agents, AppsAs, AppsOn, Area, Backing, Config, DiskShows, Edge, Feel, Glass, GpuShows, Hide, Island, LaunchKey, Minimise, Scrolling, Showing, Shows, StartButton, Symbol, TellOn, Theme,
    Tile,
};
use smooth_core::edit::TextBox;
use smooth_core::feeds::Town;
use smooth_core::i18n::{pair, tr};
use smooth_core::jumps::{has_recent, Group};
use smooth_core::pace::Redress;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::charge::{self, Need};
use smooth_platform::place::Fix;
use smooth_platform::{audio, badges, index, keyboard, keys, media, net, nightlight, notify, power, scroll, stats, taskbar, tray, util, vault, wins};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{Error, Result};
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

mod assistants;
mod battery;
mod charging;
mod desk;
mod events;
mod messages;
mod music;
mod notices;
mod panels;
mod place;
mod programs;
mod saving;
mod screens;
mod session;
mod spaces;
mod tiling;
mod tray_icons;
mod typing;
mod updates;
mod wheel;
use charging::Charging;
use spaces::Seating;
use tiling::Tiler;
use updates::Updating;

fn measure_every(on_bar: bool, opened: bool, game: bool, looks: u32) -> Option<u64> {
    match () {
        _ if !on_bar && !opened => None,
        _ if looks == 0 => Some(0),
        _ if looks == 1 => Some(250),
        _ if opened => Some(1000),
        _ if game => Some(5000),
        _ => Some(2000),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    Second,
    Later,
    Ring,
    Watch,
    Clock,
    Stats,
    Pill,
    Song,
    Windows,
    Look,
    Cover,
    Rooms,
    Peek,
    Tip,
    Keys,
    StartGroup,
    Unhover,
    Passing,
    Paste,
    Land,
    Banner,
    Level,
    Rested,
    Blinks,
    Drives,
    Reveal,
    Guest,
    Hold,
    Haul,
    Hop,
    Switcher,
    Apps,
    Files,
    Index,
    Towns,
    Rescan,
    Share,
    Lyrics,
    Line,
    Weather,
    Place,
    Calendars,
    Github,
    Limits,
    Agents,
    Reread,
    Update,
    Install,
    Clean,
    Wheel,
    Pointer,
    Settle,
    Remember,
    Save,
    Restyle,
    Settled,
    Display,
    Trim,
    TrayClick,
    TrayMenu,
    Start,
    Answer,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

const PAINT_AGAIN: u32 = 8;
const GIVE_UP: Duration = Duration::from_secs(4);
const REST: u64 = 150;
const ASK: i64 = 600;
const TOLD: Duration = Duration::from_millis(3500);
const LOOK: u64 = 6 * 60 * 60_000;

const CONFIG: &str = "config.toml";
const TODOS: &str = "todos.json";
const OWN: &str = "events.json";
const STASH: &str = "stash.json";
const SCREEN: &str = "screen.json";
const CHOICES: &str = "choices.json";

#[derive(Default)]
struct AgentsOf {
    at: Vec<Option<(u64, SystemTime)>>,
    files: Vec<PathBuf>,
    looked: Option<Instant>,
    known: bool,
}

#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub alarms: bool,
    pub stash: bool,
    pub screen: bool,
    pub commands: bool,
    pub session: bool,
    pub notes: bool,
    pub habits: bool,
    pub subs: bool,
    pub watch: bool,
    pub choices: bool,
}

struct Passing {
    holder: isize,
    before: isize,
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Option<Sender<notify::Cmd>>,
    pub phone: Option<smooth_platform::phone::Service>,
    pub share: Option<smooth_platform::share::Service>,
    pub mail: crate::mail::Posts,
    pub badges: Option<Sender<notify::Cmd>>,
    pub keyboard: Option<Sender<keyboard::Ask>>,
    pub desks: Option<os::desks::Watch>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<Option<stats::Ask>>,
    pub charge: Sender<charge::Cmd>,
    pub clips: Sender<()>,
    pub loader: Loader,
    pub index: smooth_platform::index::Index,
}
impl Services {
    pub fn notes(&self, c: notify::Cmd) {
        if let Some(to) = &self.notes {
            let _ = to.send(c);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Run {
    pub trial: bool,
    pub hands_off: bool,
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Tempo,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u64,
    pub switched: u32,
    watched: (net::Watch, bool),
    timers: Vec<(Tick, Instant)>,
    next_track: Option<media::Track>,
    pub unsaved: Unsaved,
    writer: store::Writer,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    used_up: HashMap<(String, String, i64), f32>,
    still: HashSet<isize>,
    charging: Charging,
    seating: Seating,
    tiler: Tiler,
    keeper: Option<smooth_core::session::Keeper>,
    pub away: HashSet<u32>,
    sources: Vec<(String, Option<os::files::Watch>)>,
    agents: [AgentsOf; Maker::ALL.len()],
    pub unanswered: Option<(String, isize)>,
    blinks: Blinks<(isize, u32)>,
    pub hover: Option<(isize, Slot, Option<Place>)>,
    pub dropping: bool,
    pub edge: Option<(isize, Slot)>,
    pub peeked: Option<isize>,
    pub pointer: Option<(isize, f32, f32)>,
    worn: Option<desk::Worn>,
    pub last: (i32, i32),
    pub beat: Option<(crate::take::Beat, bool)>,
    pub late: Option<(isize, i32, i32)>,
    pub guest: Option<(i32, i32)>,
    pub switch_cursor: Option<(i32, i32)>,
    pub opened: Option<((i32, i32), Instant)>,
    pub switch_on: isize,
    pub finger: Option<crate::input::Touching>,
    pub touched: Option<((i32, i32), Instant)>,
    pub keyboard: Option<isize>,
    pub turned: i32,
    pub steps: smooth_core::wheel::Steps,
    pub flipped: Option<(isize, Instant)>,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    pub focus_name: String,
    pub renamed_from: Option<(isize, Slot, Place)>,
    pub key_used: bool,
    pub soft: bool,
    pub within: bool,
    finding: bool,
    pub trying: Option<Feel>,
    pub before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    pub revealed: Option<isize>,
    left: Option<Instant>,
    pub game: bool,
    pub visible: bool,
    xbox: bool,
    explorer: isize,
    rooms: taskbar::Rooms,
    looks: u32,
    listening: Option<String>,
    mixing: bool,
    used: (String, i64),
    said: (String, Instant),
    failed: u32,
    unpainted: u32,
    blank: Option<Instant>,
    broken: Option<Error>,
    told: Option<String>,
    pub tray_click: Option<(usize, Instant)>,
    pub tray_hover: tray::Hover,
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    pub recent: Vec<isize>,
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    pub theirs: crate::start::Theirs,
    bubble: (isize, smooth_core::bubble::Bubble),
    output: String,
    banner: smooth_core::banner::Banner,
    pub sketch: Option<u64>,
    pub taking: Option<crate::clips::Taking>,
    pub reveal: bool,
    pub written: Option<usize>,
    apps_at: Option<Instant>,
    apps_again: Vec<u64>,
    config_at: Option<SystemTime>,
    memory: Memory,
    updating: Updating,
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

fn written(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

pub fn genies(c: &Config) -> bool {
    c.look.minimise == Minimise::Genie && util::captures()
}
fn shared(apps: &[os::apps::App]) -> Vec<&str> {
    apps.iter().map(|a| if a.shared { a.name.as_str() } else { "" }).collect()
}
impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let config_at = written(&file(CONFIG));
        let mut cfg = Config::load(&file(CONFIG));
        if !cfg.general.taskbar_anchor_v2 {
            cfg.status.calendar = true;
            if cfg.search.start_at == smooth_core::config::StartAt::Pill {
                cfg.search.start_at = smooth_core::config::StartAt::Button;
            }
            cfg.general.taskbar_anchor_v2 = true;
            let _ = cfg.save(&file(CONFIG));
        }
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file(TODOS));
        st.own = store::load(&file(OWN));
        st.alarms = store::load(&file("alarms.json"));
        st.tools.load(file);
        st.stash = store::load_with(&file(STASH), vault::unseal);
        st.stash.most = Some(st.cfg.feeds.remember);
        st.commands = store::load(&file("commands.json"));
        st.screen = store::load(&file(SCREEN));
        st.choices = store::load(&file(CHOICES));
        st.contrast = util::contrast();
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.installed = crate::install::installed();
        media::quiet(&st.cfg.pill.quiet);
        let to = Services {
            audio: audio::start(link.post(Msg::Sound), link.post(Msg::AppVolume)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net), link.post(|()| Msg::Device)),
            notes: st.cfg.reads_notifications().then(|| notify::start(link.post(Msg::Notes))),
            phone: st.cfg.phone.on.then(|| crate::phone::start(&link)),
            share: st.cfg.share.on.then(|| crate::share::start(&link, &st.cfg.share)),
            mail: Default::default(),
            badges: st.cfg.bar.badges.then(|| badges::start(link.post(Msg::Numbers))),
            keyboard: None,
            desks: None,
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            charge: charge::start(link.post(Msg::Charges)),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
            index: smooth_platform::index::start(link.post(Msg::Index)),
        };
        let writer = {
            let link = link.clone();
            store::Writer::new(move |p| link.send(Msg::NotSaved(p.to_path_buf())))
        };
        let mut a = App {
            gfx,
            st,
            motion: Tempo::new(&Default::default(), false, false),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            switched: 0,
            watched: Default::default(),
            timers: vec![],
            next_track: None,
            unsaved: Unsaved::default(),
            writer,
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            still: HashSet::new(),
            charging: Charging::default(),
            seating: Seating::default(),
            tiler: Tiler::default(),
            keeper: None,
            away: HashSet::new(),
            sources: vec![],
            agents: Default::default(),
            unanswered: None,
            blinks: Default::default(),
            hover: None,
            edge: None,
            dropping: false,
            peeked: None,
            pointer: None,
            worn: None,
            last: (0, 0),
            beat: None,
            late: None,
            guest: None,
            switch_cursor: None,
            opened: None,
            switch_on: 0,
            finger: None,
            touched: None,
            keyboard: None,
            key_used: false,
            turned: 0,
            steps: Default::default(),
            flipped: None,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            renamed_from: None,
            soft: false,
            within: false,
            finding: false,
            trying: None,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            left: None,
            game: false,
            xbox: false,
            explorer: taskbar::main_bar(),
            rooms: taskbar::Rooms::now(),
            visible: true,
            looks: 0,
            listening: None,
            mixing: false,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            unpainted: 0,
            blank: Some(Instant::now()),
            broken: None,
            told: None,
            tray_click: None,
            tray_hover: Default::default(),
            starting: vec![],
            switch_all: vec![],
            recent: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            theirs: Default::default(),
            bubble: Default::default(),
            output: String::new(),
            banner: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            written: None,
            apps_at: None,
            apps_again: vec![],
            config_at,
            memory: store::load(&crate::update::memory_file()),
            updating: Updating::default(),
            pins_were: vec![],
            quit: false,
        };
        a.tidy();
        if a.st.stash.forget_codes() {
            a.unsaved.stash = true;
            a.after(Tick::Save, 1000);
        }
        crate::clips::sweep(&a.st.stash);
        a.look();
        a.windows();
        a.build()?;
        a.take_over();
        a.banners();
        wins::watch(a.link.post(Msg::Windows));
        a.call_start();
        wins::watch_xbox(a.link.post(Msg::Xbox));
        os::privacy::watch(a.link.post(Msg::InUse));
        if a.st.cfg.alerts.downloads {
            os::downloads::watch(a.link.post(Msg::Downloaded));
        }
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        let link = a.link.clone();
        std::mem::forget(os::files::watch(&util::data_dir(), move || link.send(Msg::DataChanged)));
        a.watch_sources();
        a.refresh_apps();
        os::wallpaper::watch(a.link.post(|()| Msg::DesktopChanged));
        a.wallpaper();
        a.power();
        a.mail_switched();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.after(Tick::Index, 8000);
        a.keep_windows();
        a.look_at_keyboard();
        a.look_for_drives();
        a.arrived();
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    fn settle(&mut self) -> Option<Instant> {
        let waits = if matches!(self.grab, crate::input::Grab::Sheet(_)) { topic::STATS | topic::APPS | topic::ICONS | topic::TRAY } else { 0 };
        if self.dirty & !waits != 0 {
            if self.dirty & topic::TRAY != 0 {
                self.check_tray();
            }
            self.tell();
            self.aside();
            let dirty = self.dirty & !waits;
            self.dirty &= waits;
            self.refresh(dirty);
            if self.renew_tip() {
                self.refresh(topic::VIEW);
            }
        }
        if self.peeked.is_some_and(|h| !self.looks_at(h)) {
            self.end_peek();
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.fetch();
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn tell(&mut self) {
        let news = self.st.cfg.bar.edge.upright().then(|| self.st.pill_news()).flatten();
        if news != self.told {
            self.st.told_until = news.is_some().then(|| Instant::now() + TOLD);
            self.told = news;
        }
    }

    fn paint(&mut self, dirty: u64) -> Option<Error> {
        let mut failed = None;
        for s in &mut self.screens {
            failed = s.refresh(&self.st, self.motion, &self.shown, dirty).err().or(failed);
        }
        failed
    }
    fn refresh(&mut self, dirty: u64) {
        let mut whole = dirty == topic::ALL;
        let mut failed = self.paint(dirty);
        if failed.is_some() && self.gfx.recover() {
            self.restyle();
            (failed, whole) = (self.paint(topic::ALL), true);
        }
        self.blank = self.blank.filter(|_| failed.is_some() && self.screens.iter().all(|s| s.bar.is_empty()));
        match failed {
            None if whole => self.unpainted = 0,
            Some(e) if self.blank.is_some_and(|since| since.elapsed() > GIVE_UP) => {
                self.broken = Some(e);
                self.quit();
            }
            Some(_) if self.blank.is_some() => self.after(Tick::Restyle, 250),
            Some(_) if self.unpainted < PAINT_AGAIN => {
                self.after(Tick::Restyle, 250 << self.unpainted);
                self.unpainted += 1;
            }
            _ => {}
        }
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.each(cx, |cx, p, w| p.reveal(cx, w)));
            }
        }
        if let Some(i) = self.written.take().and_then(|k| self.st.agenda(self.st.day).iter().position(|e| e.4 == Some(k))) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal_event(cx, &what, i)
                });
            }
        }
        self.check_focus();
        self.demand();
        self.aim();
        crate::uia::publish(self);
    }

    fn fetch(&mut self) {
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                let window = self.st.tasks.iter().find(|t| t.id == k).and_then(|t| t.windows.first().copied());
                self.to.loader.load(k, window);
            }
        }
    }

    fn shows(&self, which: impl Fn(Island) -> bool) -> bool {
        self.visible && self.screens.iter().any(|s| s.side == Side::Here && s.bar.iter().any(|b| which(b.0)))
    }
    fn demand(&mut self) {
        self.media_keys();
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        if let Some(ms) = measure_every(self.shows(Island::meter), widget.is_some_and(Island::meter), self.game, self.looks) {
            if !self.waiting(Tick::Stats) {
                self.after(Tick::Stats, ms);
            }
        } else {
            self.cancel(Tick::Stats);
            if std::mem::take(&mut self.looks) > 0 {
                let _ = self.to.stats.send(None);
            }
        }
        if !(self.st.cfg.status.seconds && self.st.cfg.status.shows(Symbol::Clock) && self.shows(|i| i == Island::Status)) {
            self.cancel(Tick::Clock);
        } else if !self.waiting(Tick::Clock) {
            self.after(Tick::Clock, 0);
        }
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        self.ask_charge(bar);
        self.watch(widget == Some(Island::Stopwatch), bar);
        self.phone_look();
        self.share_look();
        let mixing = match self.panel() {
            Some(What::Quick(Quick::Sound) | What::Widget(Island::Music)) => true,
            Some(What::Quick(Quick::Main)) => self.st.mixer,
            Some(What::Home) => self.st.cfg.home.media && self.st.track.is_some(),
            _ => false,
        };
        if mixing != std::mem::replace(&mut self.mixing, mixing) {
            let _ = self.to.audio.send(audio::Cmd::Watch(mixing));
        }
        if self.st.cfg.bar.zone(Island::Desktops).is_none() && self.st.cfg.bar.scrolling != Scrolling::Desktops {
            self.to.desks = None;
        } else if self.to.desks.is_none() {
            self.to.desks = os::desks::watch(self.link.post(Msg::Desks));
        }
        let card = self.music_card();
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64;
            self.after(Tick::Second, if ms > 988 || left.is_zero() { 1 } else { ms + 2 });
        } else if (card || self.progress()) && playing {
            self.after(Tick::Second, 1000);
        }
        self.call_clock();
        self.lyrics_look();
        self.schedule();
        let light = self.tells_brightness();
        smooth_platform::indicator::replace(light, || self.link.post(Msg::Brightness));
        let now = Instant::now();
        let st = &self.st;
        let ends = [
            st.volume_until,
            st.keyboard_until,
            st.song_until,
            st.told_until,
            st.light.map(|l| l.1),
            st.hint.as_ref().map(|h| h.until),
            st.toast.as_ref().and_then(|t| t.until),
            st.code.as_ref().map(|c| c.until),
            st.code_grows_old(),
            st.shot.map(|s| s.until),
            st.talk.as_ref().map(|t| t.news),
            st.gives_way(),
        ];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let wave = self.st.keys.is_some() || self.screens.iter().any(|s| s.has_wave());
        let dance = self.visible && playing && !self.motion.reduced && !self.st.saving() && wave;
        let player = self.st.track.as_ref().filter(|_| dance).map(|t| t.app.clone());
        if player != self.listening {
            self.listening = player.clone();
            if let Some(app) = player {
                audio::listen::<os::audio::Bars>(app, self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                self.st.levels = [0.0; os::audio::BANDS];
                let time = if self.motion.reduced { Duration::from_millis(1) } else { Duration::from_millis(250) };
                for s in &self.screens {
                    s.levels(&[0.0; 5], time);
                }
            }
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.still.drain().for_each(|h| wins::animates(h, true));
        self.end_peek();
        wins::let_banner();
        win::destroy(self.host);
        self.screen_time();
        self.save_now();
        audio::stop_listening();
        keys::stop();
        scroll::stop();
        smooth_platform::desktop::stop();
        tray::stop();
        smooth_platform::indicator::stop();
        self.tray_hover.end();
        self.screens.clear();
        if !self.run.trial {
            crate::guard::give_back(Duration::from_secs(2));
            self.rooms.clone().follow_soon();
        }
    }

    pub fn link_host(&self) -> isize {
        self.host
    }
    pub fn before(&self) -> isize {
        self.before
    }
}

fn taken(covered: &[isize], screen: isize) -> bool {
    covered.is_empty() || covered.contains(&screen)
}

pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    let mut a = App::new(run)?;
    a.main_loop();
    a.broken.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_next_to_a_game_is_still_measured() {
        assert_eq!(measure_every(true, false, true, 30), Some(5000));
        assert_eq!(measure_every(true, false, false, 30), Some(2000));
        assert_eq!(measure_every(false, true, true, 30), Some(1000));
        assert_eq!(measure_every(false, false, true, 30), None);
    }
    #[test]
    fn old_numbers_are_replaced_at_once() {
        assert_eq!(measure_every(true, false, true, 0), Some(0));
        assert_eq!(measure_every(true, false, true, 1), Some(250));
        assert_eq!(measure_every(true, false, true, 2), Some(5000));
    }
    #[test]
    fn a_game_has_only_the_screens_it_covers() {
        assert!(taken(&[1], 1) && !taken(&[1], 2));
        assert!(taken(&[], 1) && taken(&[], 2));
    }
}
