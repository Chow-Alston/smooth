//! The pill's main panel: music, timer, things kept, the day.
use super::alarms::{call, call_mark, Call};
use super::bar::greeting;
use super::player;
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::alarm::Remind;
use smooth_core::config::{Island, Player};
use smooth_core::date::{countdown, minutes, part, Date, Part};
use smooth_core::i18n::{capital, long_date, month, plural, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
/// The list under the tabs, with three notifications in it, and with six.
const LIST: f32 = 186.0;
const LIST_MOST: f32 = 406.0;
/// Shorter than this a list is of no use.
const SHORT: f32 = 96.0;
const MORE: f32 = 34.0;
const WEEKS: usize = 6;
/// A row in the list of the day, and how many of them show at once.
const EVENT: f32 = 40.0;
const EVENTS: usize = 4;
const PAGE: i32 = 12;
const TICK: f32 = 32.0;
const TOOL: f32 = 36.0;
const RENAME_PAD: f32 = 8.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if st.month || st.travel.is_some() {
        WEEKS
    } else {
        1
    }
}

/// What there is room for.
struct Parts {
    player: Option<Player>,
    verse: f32,
    timer: bool,
    tools: bool,
    /// How tall the list under the tabs is.
    list: Option<f32>,
    events: usize,
}
impl Parts {
    fn height(&self, st: &State, weeks: usize) -> f32 {
        let mut y = PAD + 50.0 + 12.0;
        if let Some(p) = self.player {
            y += player::looks(p).height + 10.0 + self.verse;
        }
        if self.timer {
            y += 52.0 + 10.0;
        }
        if self.tools {
            y += TOOL + 10.0;
        }
        if let Some(list) = self.list {
            y += 36.0 + 10.0 + list + 10.0;
        }
        if st.cfg.home.calendar {
            y += 34.0 + 22.0 + weeks as f32 * 40.0 + 8.0 + self.events as f32 * EVENT + 8.0 + 40.0 + PAD - 4.0;
        }
        y
    }
}
/// The field for a new event is at the very end. To keep it in reach on a low screen the day shows fewer events and the
/// list gets shorter. What is above the calendar leaves only for the whole month, and is back when that is closed.
fn parts(st: &State, ctx: Ctx) -> Parts {
    let (h, room, weeks) = (&st.cfg.home, crate::layout::room(st, ctx), weeks(st));
    let list = st.agenda(st.day);
    let bell = belled(st, &list).is_some() as usize;
    let wanted = (list.len() + bell).clamp(1, EVENTS + bell);
    let player = (h.media && !st.music_alone() && st.track.is_some()).then_some(h.player);
    let mut p = Parts { player, verse: 0.0, timer: h.timer, tools: !h.tools.is_empty(), list: tab(st).map(|_| SHORT), events: wanted };
    let tall = |p: Player| player::looks(p).height > player::looks(Player::Classic).height;
    if player.is_some_and(tall) && p.height(st, weeks) > room {
        p.player = Some(Player::Classic);
    }
    let verse = player::verse_height(st);
    if player.is_some() && verse > 0.0 && p.height(st, weeks) + verse + 10.0 <= room {
        p.verse = verse + 10.0;
    }
    p.events = 1;
    if h.calendar && weeks > 1 {
        let leaving: [fn(&mut Parts); 4] = [|p| p.list = None, |p| p.timer = false, |p| p.tools = false, |p| (p.player, p.verse) = (None, 0.0)];
        for leave in leaving {
            if p.height(st, weeks) > room {
                leave(&mut p);
            }
        }
    }
    let more = ((room - p.height(st, weeks)) / EVENT).max(0.0) as usize;
    p.events = wanted.min(1 + more);
    let most = SHORT + room - p.height(st, weeks);
    // A longer list leaves the bar free, and a little air above the panel.
    let roomy = needs(st).min(LIST_MOST).min(most - crate::layout::strip(st) - 16.0);
    p.list = p.list.map(|_| most.min(LIST).max(roomy).max(SHORT));
    p
}
/// How tall the list has to be for all that waits there. The same for every tab, so that they stay where they are when
/// another one is chosen. What was copied is always a lot, and has a window of its own.
fn needs(st: &State) -> f32 {
    let tall = |t: Tab| lines(st, t).iter().map(|l| l.1).sum::<f32>() + if t == Tab::Todo { 42.0 } else { 0.0 };
    tabs(st).into_iter().filter(|t| *t != Tab::Stash).map(tall).fold(0.0, f32::max)
}
/// Whether the whole month leaves no room for the lists.
pub fn crowded_out(st: &State, ctx: Ctx) -> bool {
    tab(st).is_some() && parts(st, ctx).list.is_none()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, parts(st, ctx).height(st, weeks(st)).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let parts = parts(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    let head = a.cut_top(50.0);
    a.cut_top(12.0);
    match call(st) {
        Some(x) => alert(ui, head, x),
        None => header(ui, head),
    }

    if let Some(style) = parts.player {
        player::draw(ui, a.cut_top(player::looks(style).height), style);
        a.cut_top(10.0);
        if parts.verse > 0.0 {
            player::draw_verse(ui, a.cut_top(parts.verse - 10.0));
            a.cut_top(10.0);
        }
    }
    if parts.timer {
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    if parts.tools {
        let tools = &st.cfg.home.tools;
        for (i, r) in tools.iter().zip(a.cut_top(TOOL).columns(tools.len(), 8.0)) {
            let name = super::settings::island_name(*i);
            ui.button(r, Some(super::tools::glyph(*i)), "", Kind::Normal, Act::Open(What::Widget(*i))).label = name.into();
            ui.out.spots.last_mut().unwrap().tip = Some(name.into());
        }
        a.cut_top(10.0);
    }
    if let (Some(on), Some(height)) = (tab(st), parts.list) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => (tr("Stash"), 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        let mut top = a.cut_top(36.0);
        clear(ui, top.cut_right(36.0), on);
        top.cut_right(8.0);
        ui.tabs(top, &items);
        a.cut_top(10.0);
        let mut list = a.cut_top(height);
        a.cut_top(10.0);
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        let parts = lines(st, on);
        let total = parts.iter().map(|p| p.1).sum();
        ui.out.rows = Some(Rows { list: on, parts });
        if rows(st, on) == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet")),
                Tab::Todo => ui.empty(list, g::TODO, tr("No to-dos")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications")),
            }
        } else {
            ui.out.body = Some((list, total));
        }
    }
    if st.cfg.home.calendar {
        calendar(ui, a, parts.events);
    }
}

fn clear(ui: &mut Ui, r: Rect, t: Tab) {
    let (st, c) = (ui.st, ui.c);
    let (any, label, act) = match t {
        Tab::Stash => (st.stash.items.iter().any(|i| !i.pinned), tr("Clear everything"), Act::StashClear),
        Tab::Todo => (st.todos.iter().any(|t| t.done), tr("Clear what is done"), Act::TodoClear),
        Tab::Notes => (!st.notes.is_empty(), tr("Clear everything"), Act::NotesClear),
    };
    ui.p.fill(r, 12.0, c.well);
    ui.p.icon(g::DELETE, r, 14.0, if any { c.dim } else { c.faint.alpha(c.faint.a * 0.5) });
    if any {
        ui.spot(r, label, 12.0, act).tip = Some(label.into());
    }
}

fn header(ui: &mut Ui, mut head: Rect) {
    let (st, c) = (ui.st, ui.c);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.offer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.p.fill(b, 15.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);
}
fn alert(ui: &mut Ui, mut r: Rect, x: Call) {
    let c = ui.c;
    call_mark(ui, r.cut_left(34.0));
    r.cut_left(13.0);
    for ((label, act), kind) in x.buttons.into_iter().zip([Kind::Normal, Kind::Primary]).rev() {
        let w = ui.p.measure(&label, 13.0, 600).ceil() + 28.0;
        ui.button(r.cut_right(w).center(w, 36.0), None, &label, kind, act);
        r.cut_right(8.0);
    }
    ui.text(&x.title, rect(r.x, r.y + 3.0, r.w, 24.0), 16.0, 600, c.text);
    ui.text(&x.sub, rect(r.x, r.y + 27.0, r.w, 18.0), 12.5, 400, c.dim);
}
fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    let focus = a.cut_right(118.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(focus, Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
    a.cut_right(8.0);
    // A time that was typed can be started without Enter too, and has more room.
    if st.drafts.get(&Field::Timer).is_some_and(|t| !t.composing() && smooth_core::quickadd::duration(&t.text).is_some()) {
        ui.icon_button(a.cut_right(34.0), g::PLAY, tr("Set a timer"), Act::Submit(Field::Timer));
    } else {
        for n in [15, 5] {
            ui.button(a.cut_right(if n > 9 { 62.0 } else { 55.0 }), None, &format!("{n} {}", tr("min")), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} {}", tr("Timer"), tr("min"));
            a.cut_right(6.0);
        }
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), 13.0);
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
    }
}
pub fn empty(st: &State) -> bool {
    tab(st).is_none_or(|t| rows(st, t) == 0)
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
    }
}
fn lines(st: &State, t: Tab) -> Vec<(u64, f32)> {
    let h = row_height(t);
    match t {
        Tab::Stash if st.stash.items.is_empty() => vec![],
        Tab::Stash => st.stash.items.iter().map(|i| (i.id, h)).chain([(u64::MAX, MORE)]).collect(),
        Tab::Todo => st.todos.iter().map(|t| (t.id, h)).collect(),
        Tab::Notes => st.notes.iter().map(|n| (n.id as u64, h + super::phone::tools(st, n.id))).collect(),
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            ui.button(a.center(170.0, 28.0), None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let field = Field::Rename(t.id);
                let renaming = st.field == Some(field);
                let s = ui.spot(if renaming { rect(hit.x, hit.y, TICK, hit.h) } else { hit }, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                let delete = r.cut_right(30.0).center(26.0, 26.0);
                if renaming {
                    let a = rect(r.x - RENAME_PAD, hit.y + 2.0, r.w + RENAME_PAD - 4.0, hit.h - 4.0);
                    ui.p.fill(a, 9.0, c.raised);
                    let s = ui.spot(a, tr("Rename"), 9.0, Act::Field(field));
                    s.role = Role::Field;
                    s.glow = None;
                    ui.edit(a.inset(RENAME_PAD, 0.0), field, "", 13.0);
                } else {
                    let s = ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::EDIT, tr("Rename"), Act::TodoRename(i));
                    s.tip = Some(format!("{} (F2)", tr("Rename")));
                    ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
                }
                ui.icon_button(delete, g::CLOSE, tr("Delete"), Act::TodoDelete(i));
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.whole_sender(), n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.headline(&n.title, n.source.as_deref(), rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
                super::phone::draw_tools(ui, a.cut_top(super::phone::tools(st, n.id)), n.id);
            }
        }
    }
}

fn shifted(day: Date, months: i32) -> Date {
    Some(day.add_months(months)).filter(|d| (1..=9999).contains(&d.y)).unwrap_or(day)
}
fn step(st: &State, n: i32) -> Date {
    match st.travel {
        Some(Travel::Years) => shifted(st.day, n * PAGE * 12),
        Some(Travel::Months) => shifted(st.day, n * 12),
        None if st.month => shifted(st.day, n),
        None => st.leaf(n as i64),
    }
}
fn first_year(y: i32) -> i32 {
    y - y.rem_euclid(PAGE)
}

fn calendar(ui: &mut Ui, mut a: Rect, events: usize) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    ui.out.leaves = st.travel.is_none().then(|| rect(a.x, a.y, a.w, 34.0 + 22.0 + weeks(st) as f32 * 40.0));
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), Act::Day(step(st, 1)));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), Act::Day(step(st, -1)));
    let bell = head.cut_right(32.0).center(28.0, 28.0);
    ui.p.icon(g::BELL, bell, 14.0, c.dim);
    if st.alarms.next(st.now).is_some() || st.snoozed.is_some() {
        ui.p.circle(bell.right() - 6.0, bell.y + 6.0, 3.0, c.accent);
    }
    ui.spot(bell, tr("Alarms"), 14.0, Act::Open(What::Widget(Island::Alarms))).tip = Some(tr("Alarms").into());
    if st.day != today {
        let to = if st.travel.is_some() { Act::Travel(None, today) } else { Act::Day(today) };
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, to);
    }
    let (title, next) = match st.travel {
        None => (smooth_core::i18n::month_year(st.day), Some(Travel::Months)),
        Some(Travel::Months) => (st.day.y.to_string(), Some(Travel::Years)),
        Some(Travel::Years) => {
            let y = first_year(st.day.y);
            (tr("{} to {}").replacen("{}", &y.to_string(), 1).replacen("{}", &(y + PAGE - 1).to_string(), 1), Some(Travel::Months))
        }
    };
    let w = ui.p.measure(&title, 14.0, 600) + 10.0;
    let t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Choose a month or year"), 9.0, Act::Travel(next, st.day)).tip = Some(tr("Choose a month or year").into());
    ui.text(&title, t, 14.0, 600, c.text);
    head.cut_left(4.0);
    let fold = head.cut_left(26.0).center(26.0, 26.0);
    ui.p.icon(if st.month { g::UP } else { g::DOWN }, fold, 10.0, c.dim);
    ui.spot(fold, tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);

    let grid = a.cut_top(22.0 + weeks(st) as f32 * 40.0);
    match st.travel {
        Some(t) => travel(ui, grid.inset(0.0, 4.0), t),
        None => days(ui, grid),
    }
    a.cut_top(8.0);
    let list = a.cut_top(events as f32 * EVENT);
    let agenda = st.agenda(st.day);
    match agenda.len() {
        0 => ui.text(tr("Nothing planned"), list.inset(4.0, 0.0), 13.0, 400, c.dim),
        n => ui.out.day = Some((list, (n + belled(st, &agenda).is_some() as usize) as f32 * EVENT)),
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}

fn travel(ui: &mut Ui, mut a: Rect, t: Travel) {
    let (st, c, today) = (ui.st, ui.c, ui.st.today());
    let row = a.h / 4.0;
    for line in 0..4 {
        for (i, r) in a.cut_top(row).columns(3, 8.0).into_iter().enumerate() {
            let n = line * 3 + i as i32;
            let (label, day, now, to) = match t {
                Travel::Months => {
                    let d = shifted(st.day, n + 1 - st.day.m as i32);
                    (capital(month(d.m)), d, (d.y, d.m) == (today.y, today.m), None)
                }
                Travel::Years => {
                    let y = first_year(st.day.y) + n;
                    (y.to_string(), shifted(st.day, (y - st.day.y) * 12), y == today.y, Some(Travel::Months))
                }
            };
            let on = if t == Travel::Months { day.m == st.day.m } else { day.y == st.day.y };
            let q = r.center(r.w, 44.0);
            if on {
                ui.p.fill(q, 14.0, c.accent);
            } else {
                ui.p.fill(q, 14.0, c.card);
                if now {
                    ui.p.stroke(q, 14.0, 1.5, c.accent);
                }
            }
            ui.center(&label, q, 13.5, 600, if on { c.on_accent } else { c.text });
            ui.spot(q, &label, 14.0, Act::Travel(to, day)).role = Role::Radio(on);
        }
    }
}

fn days(ui: &mut Ui, mut a: Rect) {
    let (st, c, today) = (ui.st, ui.c, ui.st.today());
    let first = if st.month { Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(st.cfg.general.week_starts_monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            let n = st.count(d, 3);
            for k in 0..n {
                ui.p.circle(q.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
}

fn before(st: &State, m: i64) -> String {
    match m {
        ..0 => st.clock(-m),
        0 => tr("On time").into(),
        1..60 => format!("{m} min"),
        60..1440 => format!("{} h", m / 60),
        _ => plural((m / 1440).max(1) as u64, "day", "days"),
    }
}
fn choices(st: &State, all_day: bool) -> Vec<(String, Remind)> {
    let mut v = vec![(tr("None").to_string(), Remind::Never)];
    if all_day {
        v.extend([(st.clock(540), Remind::Before(-540)), (tr("The day before").to_string(), Remind::Before(900))]);
    } else {
        v.extend([0, 5, 10, 30, 60, 1440].map(|m| (before(st, m), Remind::Before(m))));
    }
    v
}

/// Where a row of the list of the day is. The one whose reminder is being chosen takes two.
pub fn day_row(st: &State, w: f32, i: usize) -> Rect {
    let bell = belled(st, &st.agenda(st.day));
    rect(0.0, (i + bell.is_some_and(|b| b < i) as usize) as f32 * EVENT, w, if bell == Some(i) { EVENT * 2.0 } else { EVENT })
}
fn belled(st: &State, list: &[(i64, i64, String, String, Option<usize>)]) -> Option<usize> {
    list.iter().position(|e| e.4.is_some() && e.4 == st.bell)
}
/// The list of the day, which scrolls when it is long.
pub fn day(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let list = st.agenda(st.day);
    let times: Vec<(bool, String)> = list
        .iter()
        .map(|(start, end, _, _, own)| match part(*start, *end, st.day) {
            Part::Whole => (true, tr("All day").into()),
            // One of your own without a time is kept at midnight.
            Part::From(0) if own.is_some() => (true, tr("All day").into()),
            Part::From(m) => (false, st.clock(m)),
            Part::Until(m) => (false, format!("– {}", st.clock(m))),
        })
        .collect();
    // The titles stay in line, also behind a long time.
    let wide = times.iter().map(|t| ui.p.measure(&t.1, 12.5, 600) + 8.0).fold(62.0, f32::max);
    let bell = belled(st, &list);
    let mut a = ui.p.area();
    for (i, ((_, end, title, place, own), (all_day, when))) in list.iter().zip(&times).enumerate() {
        let open = bell == Some(i);
        let card = a.cut_top(if open { EVENT * 2.0 } else { EVENT }).inset(0.0, 2.0);
        ui.p.fill(card, 11.0, c.card);
        let mut r = rect(card.x, card.y, card.w, EVENT - 4.0);
        let past = st.day < st.today() || !all_day && *end < st.now;
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        ui.text(when, r.cut_left(wide), 12.5, 600, c.dim);
        if let Some(e) = own.and_then(|k| st.own.get(k)) {
            let k = own.unwrap_or(0);
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(k));
            let on = e.remind.before(e.start, st.cfg.alerts.remind);
            let text = match on {
                Some(900) if *all_day => tr("The day before").to_string(),
                Some(m) => before(st, m),
                None => String::new(),
            };
            let w = if text.is_empty() { 0.0 } else { ui.p.measure(&text, 11.5, 400) + 4.0 };
            let q = r.cut_right(26.0 + w).inset(0.0, 5.0);
            ui.p.icon(g::BELL, rect(q.x, q.y, 26.0, q.h), 13.0, if on.is_some() { c.accent } else { c.faint });
            ui.text(&text, rect(q.x + 24.0, q.y, w, q.h), 11.5, 400, c.dim);
            ui.spot(q, tr("Remind me"), 9.0, Act::EventBell(k)).tip = Some(tr("Remind me").into());
            r.cut_right(6.0);
            if open {
                let line = rect(card.x + 8.0, card.y + EVENT - 3.0, card.w - 16.0, 32.0);
                let items: Vec<_> = choices(st, *all_day).into_iter().map(|(label, v)| (label, v.before(e.start, -1) == on, Act::EventRemind(k, v))).collect();
                ui.segments(line, &items);
            }
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_platform::notify::Note;

    fn notes(n: u32) -> Vec<Note> {
        (1..=n).map(|id| Note { id, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: String::new(), at: 0, face: None, link: None, source: None, tray: None }).collect()
    }

    #[test]
    fn many_notifications_do_not_push_the_button_to_clear_them_out_of_sight() {
        let easel = Easel::new();
        let mut st = state();
        st.tab = Tab::Notes;
        let clear = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::NotesClear)).map(|s| s.r);
        let ctx = screen(1080.0);
        assert!(clear(&easel.draw(&st, ctx, size(&st, ctx), draw)).is_none(), "nothing to clear");
        st.notes = notes(5);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (list, total) = out.body.unwrap();
        assert!(clear(&out).unwrap().bottom() <= list.y);
        assert!(clear(&easel.draw(&st, ctx, (list.w, total), body)).is_none(), "one is enough");
    }
    #[test]
    fn the_list_grows_with_what_waits_in_it() {
        let mut st = state();
        let list = |st: &State, h: f32| parts(st, screen(h)).list.unwrap();
        let few = size(&st, screen(1080.0)).1;
        assert_eq!(list(&st, 1080.0), LIST);
        st.notes = notes(5);
        let five = 5.0 * row_height(Tab::Notes);
        assert_eq!((list(&st, 1080.0), size(&st, screen(1080.0)).1), (five, few + five - LIST));
        st.tab = Tab::Notes;
        assert_eq!(list(&st, 1080.0), five, "the tabs stay where they are, whichever is chosen");
        st.notes = notes(40);
        assert_eq!(list(&st, 1080.0), LIST_MOST);
        assert_eq!(list(&st, 680.0), LIST, "a low screen keeps it as it was");
    }
    #[test]
    fn every_event_of_a_full_day_can_be_reached() {
        let easel = Easel::new();
        let mut st = state();
        st.own = (8..15).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), remind: Default::default() }).collect();
        let ctx = screen(1080.0);
        let (list, total) = easel.draw(&st, ctx, size(&st, ctx), draw).day.unwrap();
        assert_eq!((list.h, total), (4.0 * EVENT, 7.0 * EVENT));
        let rows = easel.draw(&st, ctx, (list.w, total), day).spots;
        assert_eq!(rows.iter().filter(|s| matches!(s.act, Act::EventDelete(_))).count(), 7);
    }
    #[test]
    fn a_new_event_can_be_typed_on_a_low_screen() {
        let easel = Easel::new();
        let mut st = state();
        // More on that day than is ever shown.
        st.day = smooth_core::date::Date::new(2026, 8, 14);
        st.own = (8..14).map(|h| smooth_core::store::OwnEvent { title: "Lunch".into(), start: st.day.at(h * 60), remind: Default::default() }).collect();
        st.track = Some(smooth_platform::media::Track {
            app: String::new(),
            title: "Song".into(),
            artist: String::new(),
            album: String::new(),
            cover: None,
            playing: false,
            position: 0.0,
            duration: 60.0,
            at: std::time::Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: false,
            sources: 1,
        });
        // 1080 lines at 100, 125, 150, 175 and 200 %, and a small laptop.
        for h in [1080.0, 864.0, 768.0, 720.0, 617.0, 540.0] {
            for (month, floating) in [(false, false), (true, false), (false, true), (true, true)] {
                (st.month, st.cfg.bar.floating_panels) = (month, floating);
                let ctx = screen(h);
                assert!(month || !crowded_out(&st, ctx), "only the month takes the place of the list");
                if !month && h < 730.0 {
                    continue;
                }
                let (w, tall) = size(&st, ctx);
                let field = easel.draw(&st, ctx, (w, tall), draw).spots.into_iter().find(|s| matches!(s.act, Act::Field(Field::Agenda))).unwrap().r;
                let room = crate::layout::room(&st, ctx);
                // Beside a floating bar the lowest screen cuts a little of its edge.
                assert!(field.h >= 36.0 && field.bottom() <= tall && field.bottom() - 8.0 <= room, "{field:?} in {tall} of {room} on {h}, month: {month}");
            }
        }
    }
}
