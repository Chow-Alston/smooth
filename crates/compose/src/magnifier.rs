use smooth_shapes::Rect;
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, SetEvent, INFINITE};
use windows::Win32::UI::Magnification::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TRIES: usize = 4;
const BETWEEN: Duration = Duration::from_millis(16);

pub(crate) struct Shot {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

struct Ask {
    from: RECT,
    anew: bool,
}

struct Answer {
    shot: Result<Option<Shot>>,
    took: Duration,
}

struct Wake(HANDLE);
unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}
impl Drop for Wake {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(crate) enum Seen {
    Waits,
    Same,
    New(Shot, Rect),
}

pub(crate) struct Magnifier {
    asks: Option<Sender<Ask>>,
    answers: Receiver<Answer>,
    wake: Arc<Wake>,
    owed: usize,
    next: Option<Rect>,
    pub took: Duration,
}

impl Magnifier {
    pub fn new() -> Result<Magnifier> {
        let wake = Arc::new(Wake(unsafe { CreateEventW(None, false, false, None) }?));
        let ((asks, asked), (answer, answers)) = (channel(), channel());
        let woken = wake.clone();
        std::thread::Builder::new().name("magnifier".into()).spawn(move || work(&asked, &answer, &woken))?;
        Ok(Magnifier { asks: Some(asks), answers, wake, owed: 0, next: None, took: Duration::ZERO })
    }
    pub fn waits(&self) -> bool {
        self.next.is_some()
    }
    pub fn forget(&mut self) {
        self.next = None;
    }
    pub fn ask(&mut self, origin: (i32, i32), area: Rect, anew: bool) -> Result<()> {
        let (left, top) = (origin.0 + area.x as i32, origin.1 + area.y as i32);
        let from = RECT { left, top, right: left + area.w as i32, bottom: top + area.h as i32 };
        self.asks.as_ref().and_then(|a| a.send(Ask { from, anew }).ok()).ok_or(E_FAIL)?;
        unsafe { SetEvent(self.wake.0) }?;
        (self.owed, self.next) = (self.owed + 1, Some(area));
        Ok(())
    }
    pub fn look(&mut self) -> Result<Seen> {
        loop {
            let answer = match self.answers.try_recv() {
                Ok(a) => a,
                Err(TryRecvError::Empty) if self.waits() => return Ok(Seen::Waits),
                Err(TryRecvError::Empty) => return Ok(Seen::Same),
                Err(TryRecvError::Disconnected) => return Err(E_FAIL.into()),
            };
            self.owed -= 1;
            let Some(area) = (if self.owed == 0 { self.next.take() } else { None }) else { continue };
            self.took = answer.took;
            let shot = answer.shot?;
            return Ok(shot.map_or(Seen::Same, |s| Seen::New(s, area)));
        }
    }
}

impl Drop for Magnifier {
    fn drop(&mut self) {
        self.asks = None;
        let _ = unsafe { SetEvent(self.wake.0) };
    }
}

thread_local! {
    static TAKEN: RefCell<Option<Shot>> = const { RefCell::new(None) };
}

fn halved(px: &[u8], stride: usize, w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let (a, b) = (&px[y * 2 * stride..], &px[(y * 2 + 1) * stride..]);
        for (a, b) in a[..w * 8].as_chunks::<8>().0.iter().zip(b[..w * 8].as_chunks::<8>().0) {
            let mid = |i: usize| ((a[i] as u16 + a[i + 4] as u16 + b[i] as u16 + b[i + 4] as u16 + 2) / 4) as u8;
            out.extend([mid(0), mid(1), mid(2), 255]);
        }
    }
    out
}

unsafe extern "system" fn take(_: HWND, px: *mut c_void, about: MAGIMAGEHEADER, _: *mut c_void, _: MAGIMAGEHEADER, _: RECT, _: RECT, _: HRGN) -> BOOL {
    let (w, h, stride) = (about.width as usize / 2, about.height as usize / 2, about.stride as usize);
    if !px.is_null() && w > 0 && h > 0 && stride >= w * 8 {
        let all = unsafe { std::slice::from_raw_parts((px as *const u8).add(about.offset as usize), stride * (h * 2 - 1) + w * 8) };
        TAKEN.set(Some(Shot { w: w as u32, h: h as u32, bgra: halved(all, stride, w, h) }));
    }
    true.into()
}

fn own() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == GetCurrentProcessId() && IsWindowVisible(h).as_bool() {
                (*(list.0 as *mut Vec<HWND>)).push(h);
            }
        }
        true.into()
    }
    let mut list = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut list as *mut Vec<HWND> as isize)) };
    list
}

struct Eye {
    host: HWND,
    lens: HWND,
    hidden: Vec<HWND>,
    from: RECT,
    last: Vec<u8>,
}

impl Eye {
    fn new() -> Result<Eye> {
        unsafe {
            MagInitialize().ok()?;
            let host = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("Static"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
            let mut eye = Eye { host, lens: HWND::default(), hidden: vec![], from: RECT::default(), last: vec![] };
            eye.lens = CreateWindowExW(Default::default(), WC_MAGNIFIER, None, WS_CHILD | WS_VISIBLE, 0, 0, 1, 1, Some(host), None, None, None)?;
            #[allow(deprecated)]
            MagSetImageScalingCallback(eye.lens, Some(take)).ok()?;
            Ok(eye)
        }
    }
    fn once(&self) -> Result<Shot> {
        TAKEN.set(None);
        unsafe { MagSetWindowSource(self.lens, self.from) }.ok()?;
        TAKEN.take().ok_or_else(|| E_FAIL.into())
    }
    fn look(&mut self, ask: &Ask) -> Result<Option<Shot>> {
        let hidden = own();
        if hidden != self.hidden && !hidden.is_empty() {
            unsafe { MagSetWindowFilterList(self.lens, MW_FILTERMODE_EXCLUDE, hidden.len() as i32, hidden.as_ptr() as *mut _) }.ok()?;
            self.hidden = hidden;
        }
        let moved = ask.from != self.from;
        if moved {
            let (w, h) = (ask.from.right - ask.from.left, ask.from.bottom - ask.from.top);
            for win in [self.host, self.lens] {
                unsafe { SetWindowPos(win, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) }?;
            }
            self.from = ask.from;
        }
        let mut shot = self.once()?;
        for _ in 1..if moved { TRIES } else { 1 } {
            if !doubtful(&shot.bgra, &self.last) {
                break;
            }
            std::thread::sleep(BETWEEN);
            shot = self.once()?;
        }
        if !moved && !ask.anew && shot.bgra == self.last {
            return Ok(None);
        }
        self.last.clone_from(&shot.bgra);
        Ok(Some(shot))
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.host);
            let _ = MagUninitialize();
        }
    }
}

fn doubtful(new: &[u8], last: &[u8]) -> bool {
    new == last || new.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3])
}

fn work(asks: &Receiver<Ask>, answers: &Sender<Answer>, wake: &Wake) {
    let mut eye = Eye::new();
    loop {
        unsafe { MsgWaitForMultipleObjects(Some(&[wake.0]), false, INFINITE, QS_ALLINPUT) };
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        loop {
            let ask = match asks.try_recv() {
                Ok(a) => a,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            };
            let start = Instant::now();
            let shot = eye.as_mut().map_err(|e| e.clone()).and_then(|e| e.look(&ask));
            if answers.send(Answer { shot, took: start.elapsed() }).is_err() {
                return;
            }
        }
    }
}

pub(crate) fn origin(win: HWND) -> (i32, i32) {
    use windows::Win32::Graphics::Gdi::*;
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(win, MONITOR_DEFAULTTONEAREST), &mut about) };
    (about.rcMonitor.left, about.rcMonitor.top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    #[test]
    fn a_picture_is_halved_and_opaque() {
        let px: Vec<u8> = [[10, 20, 30, 0], [30, 40, 50, 0], [9, 9, 9, 9], [10, 20, 30, 0], [30, 40, 50, 0], [9, 9, 9, 9]].concat();
        assert_eq!(halved(&px, 12, 1, 1), [20, 30, 40, 255]);
    }
    #[test]
    fn a_black_or_old_picture_is_not_believed_after_a_move() {
        assert!(doubtful(&[0, 0, 0, 255], &[]) && doubtful(&[1, 0, 0, 255], &[1, 0, 0, 255]) && !doubtful(&[1, 0, 0, 255], &[]));
    }
    #[test]
    #[ignore = "looks at the screen"]
    fn the_screen_is_seen_and_a_still_one_only_once() {
        let mut m = Magnifier::new().unwrap();
        let mut look = |area: Rect, anew| {
            m.ask((0, 0), area, anew).unwrap();
            for _ in 0..200 {
                match m.look().unwrap() {
                    Seen::Waits => std::thread::sleep(Duration::from_millis(5)),
                    Seen::Same => return (None, m.took),
                    Seen::New(s, a) => return (Some((s.w, s.h, a, s.bgra.len())), m.took),
                }
            }
            panic!("no picture");
        };
        for area in [rect(0.0, 0.0, 640.0, 128.0), rect(64.0, 64.0, 320.0, 256.0)] {
            let (seen, took) = look(area, false);
            let (w, h) = (area.w as u32 / 2, area.h as u32 / 2);
            assert_eq!(seen, Some((w, h, area, (w * h * 4) as usize)));
            println!("{took:?} {:?}", look(area, true).1);
        }
    }
}
