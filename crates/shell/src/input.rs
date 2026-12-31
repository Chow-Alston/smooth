use crate::acts::At;
use crate::app::{App, Tick};
use crate::drop::{self, Does, Hint, Load};
use crate::jobs::Msg;
use crate::layout::{middle, GAP};
use crate::overlay::{in_the_middle, movable, Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::{DragIcon, Place, Poke, Pull};
use crate::take::Beat;
use crate::ui::{g, Role};
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev, Touch};
use smooth_core::config::{Area, Bar, General, Island, Look, Merge, Scrolling, TrayDrop, Wheel};
use smooth_core::edit::{Move, TextBox};
use smooth_core::fan::{pulled, Swing, STRIDE};
use smooth_core::finger::{self, Finger, Lift, Step, Under};
use smooth_core::i18n::{plural, tr};
use smooth_core::layout::{drop_at, drop_index, move_item, Item, Seat};
use smooth_core::places::Places;
use smooth_core::search::{other_layout, score, score_exact};
use smooth_core::start::{Drag, Target, Tile};
use smooth_core::{rect, Rect};
use smooth_motion::{Animated, Spring};
use smooth_platform::{apps, audio, clipboard, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

mod dragging;
mod fields;
mod fingers;
mod focus;
mod peeking;
mod pointing;
mod sliding;
mod switcher;

pub enum Grab {
    None,
    Press { win: isize, slot: Slot, place: Place, label: String, window: Option<isize>, button: Button, shift: bool, x: f32, y: f32, drag: Option<String>, pin: Option<Tile>, take: Option<u64> },
    Slide(Slide, Rect, bool),
    Text(Field, Slot),
    Scroll(Slot, f32),
    App(String, isize),
    Out { id: String, key: String, win: isize },
    Start { win: isize, slot: Slot, icons: Vec<DragIcon> },
    Tray,
    Rim(Island, f32, f32),
    Island(Island, f32),
    Window,
    Beside,
    Sheet((f32, f32)),
    Cards(Tug),
}

pub struct Tug {
    from: f32,
    at: f32,
    last: (f32, Instant),
    pace: f32,
}

pub struct Touching {
    win: isize,
    finger: Finger,
    from: (i32, i32),
    on: Option<(Slot, Option<Place>)>,
    felt: bool,
}
pub const RESTS: Duration = Duration::from_secs(4);
const TURN: f32 = 0.02;
const GUEST_STAYS: u64 = 20_000;
impl App {
    pub fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(..) | Ev::Leave(_) if self.finger.is_some() => {}
            Ev::Move(h, x, y) if matches!(self.grab, Grab::None) => {
                self.touched = None;
                self.moved(h, x, y)
            }
            Ev::Move(h, x, y) => {
                self.touched = None;
                self.late = Some((h, x, y));
                match (&self.beat, self.index(h)) {
                    (None, Some(n)) => self.beat = Some((Beat::start(&self.link, self.screens[n].m.id, self.st.hertz), false)),
                    (Some((_, true)), _) => return,
                    _ => {}
                }
                self.catch_up();
            }
            Ev::Guest(at) => {
                self.guest = at;
                match at {
                    Some(_) => self.later(Tick::Guest, GUEST_STAYS),
                    None => self.cancel(Tick::Guest),
                }
            }
            Ev::Leave(h) => {
                if matches!(self.grab, Grab::None) && !self.run.hands_off && self.guest.is_none() && !self.dropping {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Touch(h, t, x, y) => self.touch(h, t, x, y),
            Ev::Keyboard(h, at) if self.keyboard == Some(h) => self.make_room(h, at),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            Ev::Ime(ime) => self.ime(ime),
            _ => {}
        }
    }
    pub fn beat(&mut self) {
        if let Some(b) = &mut self.beat {
            b.1 = true;
            self.catch_up();
        }
    }
    fn catch_up(&mut self) {
        if let Some((h, x, y)) = self.late.take() {
            self.moved(h, x, y);
            let _ = self.gfx.compositor.RequestCommitAsync();
        }
    }
}

#[derive(Debug, PartialEq)]
enum Peek {
    Wait,
    Switch,
    Keep,
    Gap,
    End,
}

fn beside(open: Option<&What>, hit: Option<(Slot, Option<Place>)>) -> bool {
    open == Some(&What::Switcher) && !matches!(hit, Some((Slot::Pop, _)))
}

fn window_of(act: &Act) -> Option<isize> {
    match act {
        Act::Window(h) | Act::CloseWindow(h) => Some(*h),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_beside_the_switcher_closes_it() {
        let switcher = Some(&What::Switcher);
        assert!(beside(switcher, None) && beside(switcher, Some((Slot::Bar(Island::Apps), Some(Place::Chrome(0))))));
        assert!(!beside(switcher, Some((Slot::Pop, None))), "between two windows of the list");
        assert!(!beside(None, None) && !beside(Some(&What::Start), None));
    }
}
