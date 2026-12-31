use crate::effect::{source, Effect};
use crate::gfx::{Gfx, Layer};
use crate::ink;
use crate::lens;
use crate::magnifier::{origin, Magnifier, Seen as Found};
use crate::painter::Bitmap;
use crate::thumbs::Live;
use smooth_shapes::color::{Color, Haze};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::DirectComposition::{COMPOSITION_FRAME_ID_COMPLETED, COMPOSITION_FRAME_ID_TYPE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::UI::Composition::*;
use windows_future::{AsyncStatus, IAsyncOperation};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub(crate) const SHRINK: f32 = 3.0;
pub(crate) const STEP: f32 = 24.0;
const DETAIL: f32 = 0.5;

const TILE: f32 = 64.0;
const MARGIN: f32 = 24.0;
const SWING: f32 = 0.15;
const EVEN: f32 = 9.0;
const PATIENCE: Duration = Duration::from_millis(400);
const SLACK: f32 = 192.0;
const LOST: u8 = 3;
const STILL: u32 = 12;
const UNSEEN: u8 = 2;
const REST: Duration = Duration::from_millis(40);

static PICTURES: AtomicU64 = AtomicU64::new(0);

fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}
fn within(inner: Rect, outer: Rect) -> bool {
    around(inner, outer) == outer
}
fn swung(now: Rect, to: Rect) -> Rect {
    let far = |a: f32, b: f32, c: f32, d: f32| (a - b).abs().max((c - d).abs()) * SWING;
    around(now, to).inset(-far(now.x, to.x, now.right(), to.right()), -far(now.y, to.y, now.bottom(), to.bottom()))
}
fn tiled(r: Rect, size: (f32, f32)) -> Rect {
    let side = |from: f32, to: f32, all: f32| {
        let last = ((all - TILE).max(0.0) / TILE).floor() * TILE;
        let from = ((from / TILE).floor() * TILE).clamp(0.0, last);
        (from, ((to / TILE).ceil() * TILE).max(from + TILE).min(all) - from)
    };
    let ((x, w), (y, h)) = (side(r.x, r.right(), size.0), side(r.y, r.bottom(), size.1));
    rect(x, y, w, h)
}
fn next(last: Option<Rect>, need: Rect, moving: bool) -> Rect {
    match last {
        Some(l) if moving || !within(need, l) => around(l, need),
        _ => need,
    }
}
fn tired(since: Instant, now: Instant) -> bool {
    now.saturating_duration_since(since) >= PATIENCE
}
fn alike(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= UNSEEN)
}
fn pixels(area: Rect) -> SizeInt32 {
    let side = |all: f32| ((all * DETAIL) as i32).max(1);
    SizeInt32 { Width: side(area.w), Height: side(area.h) }
}

pub fn area(glass: impl Iterator<Item = (Rect, Rect)>, unit: f32, bend: f32, size: (f32, f32)) -> Option<Rect> {
    let more = lens::reach(unit, bend) + MARGIN * unit;
    glass.map(|(now, to)| swung(now, to)).reduce(around).map(|r| tiled(r.inset(-more, -more), size))
}

struct View {
    source: isize,
    at: Rect,
    live: Option<Live>,
}

#[derive(Clone)]
struct Ground {
    surface: ICompositionSurface,
    scale: Vector2,
}

struct Picture {
    surface: ICompositionSurface,
    scale: f32,
    from: (f32, f32),
    own: Option<Rc<Bitmap>>,
}

struct Sight {
    nothing: ICompositionSurface,
    picture: Option<Picture>,
    changes: u64,
    brushes: Vec<CompositionSurfaceBrush>,
    waits: bool,
    veiled: Vec<(ContainerVisual, SpriteVisual)>,
}

impl Sight {
    fn put(&self, brush: &CompositionSurfaceBrush) -> Result<()> {
        let Some(p) = &self.picture else { return brush.SetSurface(&self.nothing) };
        brush.SetScale(Vector2 { X: p.scale, Y: p.scale })?;
        brush.SetTransformMatrix(Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: p.from.0 / SHRINK, M32: p.from.1 / SHRINK })?;
        brush.SetSurface(&p.surface)
    }
    fn change(&mut self, picture: Option<Picture>) -> Result<()> {
        self.picture = picture;
        self.changes += 1;
        let done = self.brushes.iter().try_for_each(|b| self.put(b));
        self.unveil().and(done)
    }
    fn unveil(&mut self) -> Result<()> {
        self.waits = false;
        self.veiled.drain(..).try_for_each(|(glass, before)| glass.SetIsVisible(true).and_then(|_| before.SetIsVisible(false)))
    }
}

pub(crate) struct Seen {
    sight: Rc<RefCell<Sight>>,
    brush: CompositionSurfaceBrush,
}

impl Drop for Seen {
    fn drop(&mut self) {
        self.sight.borrow_mut().brushes.retain(|b| *b != self.brush);
    }
}

type Kind = (f32, [f32; 2]);
type Known = Vec<(Kind, Weak<Sheet>)>;
type Baking = (IAsyncOperation<ICompositionSurface>, u64, Rect);
type Half = (SpriteVisual, Vec<CompositionSurfaceBrush>);

#[derive(Clone)]
pub struct Scene {
    sight: Rc<RefCell<Sight>>,
    ground: Option<Ground>,
    size: Vector2,
    looks: Looks,
    sheets: Rc<RefCell<Known>>,
}

pub(crate) struct Sheet {
    pub place: CompositionPropertySet,
    stage: ContainerVisual,
    halves: [Half; 2],
    whole: Rect,
    live: ICompositionSurface,
    shown: RefCell<ICompositionSurface>,
    users: RefCell<Vec<Weak<Vec<CompositionSurfaceBrush>>>>,
    next: RefCell<Option<Baking>>,
    done: Cell<Option<(u64, Rect)>>,
    painted: RefCell<Option<Layer>>,
    _seen: Vec<Seen>,
}

impl Sheet {
    pub fn surface(&self) -> ICompositionSurface {
        self.shown.borrow().clone()
    }
    pub fn serve(&self, brushes: Vec<CompositionSurfaceBrush>) -> Rc<Vec<CompositionSurfaceBrush>> {
        let brushes = Rc::new(brushes);
        self.users.borrow_mut().push(Rc::downgrade(&brushes));
        brushes
    }
    fn put(&self, surface: ICompositionSurface, part: Rect) -> Result<()> {
        for (name, y) in [(SHARP, part.y), (BLURRED, part.y - part.h)] {
            self.place.InsertVector2(name, Vector2 { X: part.x * SHRINK, Y: y * SHRINK })?;
        }
        self.users.borrow_mut().retain(|u| u.strong_count() > 0);
        let done = self.users.borrow().iter().filter_map(Weak::upgrade).try_for_each(|u| u.iter().try_for_each(|b| b.SetSurface(&surface)));
        self.shown.replace(surface);
        done
    }
    fn bare(&self) -> Result<()> {
        if self.done.take().is_none() {
            return Ok(());
        }
        self.put(self.live.clone(), self.whole)
    }
    fn paint(&self, gfx: &Rc<Gfx>, change: u64, part: Option<Rect>, clear: &IGraphicsEffect, blur: [f32; 2], (b, scale, from): (&Bitmap, f32, (f32, f32))) -> Result<()> {
        let at = part.map_or(self.whole, |p| small(p, self.whole));
        if self.done.get().is_some_and(|(of, has)| of == change && within(at, has)) {
            return Ok(());
        }
        let mut slot = self.painted.borrow_mut();
        let layer = match &mut *slot {
            Some(l) => l,
            none => none.insert(gfx.layer()?),
        };
        let mut done = Ok(());
        layer.paint(at.w, at.h * 2.0, 1.0, |p| {
            done = blur.iter().zip([0.0, at.h]).try_for_each(|(sigma, y)| {
                let look = Effect::blur(clear.cast()?, *sigma).cast()?;
                p.effect(&look, b, scale, (from.0 / SHRINK - at.x, from.1 / SHRINK - at.y + y), rect(0.0, y, at.w, at.h))
            });
        })?;
        done?;
        self.done.set(Some((change, at)));
        self.put(layer.brush().Surface()?, at)
    }
    fn bake(&self, gfx: &Gfx, change: u64, part: Option<Rect>) -> Result<bool> {
        let at = part.map_or(self.whole, |p| small(p, self.whole));
        let next = self.next.take();
        if let Some((op, of, will)) = next {
            match op.Status()? {
                AsyncStatus::Started if within(at, will) => {
                    self.next.replace(Some((op, of, will)));
                    return Ok(true);
                }
                AsyncStatus::Started => {}
                AsyncStatus::Completed => {
                    self.put(op.GetResults()?, will)?;
                    self.done.set(Some((of, will)));
                }
                _ => return Err(op.ErrorCode()?.into()),
            }
        }
        if self.done.get().is_some_and(|(of, has)| of == change && within(at, has)) {
            return Ok(false);
        }
        for ((sprite, parts), y) in self.halves.iter().zip([0.0, at.h]) {
            sprite.SetOffset(Vector3 { X: 0.0, Y: y, Z: 0.0 })?;
            sprite.SetSize(Vector2 { X: at.w, Y: at.h })?;
            parts.iter().try_for_each(|b| b.SetOffset(Vector2 { X: -at.x, Y: -at.y }))?;
        }
        self.stage.SetSize(Vector2 { X: at.w, Y: at.h * 2.0 })?;
        let size = SizeInt32 { Width: at.w as i32, Height: at.h as i32 * 2 };
        self.next.replace(Some((gfx.capture(&self.stage, size)?, change, at)));
        PICTURES.fetch_add(1, Ordering::Relaxed);
        Ok(true)
    }
}

fn small(part: Rect, whole: Rect) -> Rect {
    let r = part.inset(-SLACK, -SLACK);
    let (x, y) = ((r.x / SHRINK).floor().max(whole.x), (r.y / SHRINK).floor().max(whole.y));
    rect(x, y, (r.right() / SHRINK).ceil().min(whole.right()) - x, (r.bottom() / SHRINK).ceil().min(whole.bottom()) - y)
}
#[derive(Clone)]
struct Looks {
    clear: IGraphicsEffect,
    inks: Option<Inks>,
}
#[derive(Clone)]
pub(crate) struct Inks {
    even: CompositionEffectFactory,
    pub bright: CompositionEffectFactory,
    pub dark: CompositionEffectFactory,
}

pub struct Patch {
    pub clear: CompositionEffectBrush,
    pub origin: [String; 2],
    pub size: [String; 2],
    pub(crate) seen: Seen,
}

pub(crate) const SHARP: &HSTRING = h!("sharp");
pub(crate) const BLURRED: &HSTRING = h!("blurred");
const WINDOWS: &HSTRING = h!("windows");
const GROUND: &HSTRING = h!("ground");

fn mirrored(name: &HSTRING) -> Result<IGraphicsEffectSource> {
    Effect::mirror(source(name)?).cast()
}

fn look(c: &Compositor, plain: Option<Color>, haze: Haze) -> Result<Looks> {
    let windows = mirrored(WINDOWS)?;
    let (tone, boost) = (haze.tone(), haze.boost());
    let windows = if haze.dark { Effect::tone(Effect::saturation(windows, boost).cast()?, tone) } else { Effect::saturation(Effect::tone(windows, tone).cast()?, boost) };
    let ground = match plain {
        Some(p) => Effect::fill([p.r, p.g, p.b, 1.0]).cast()?,
        None => mirrored(GROUND)?,
    };
    let clear = Effect::over(ground, windows.cast()?);
    let inks = |turns| -> Result<Inks> {
        let [bright, dark] = ink::masks(c, turns)?;
        Ok(Inks { even: c.CreateEffectFactory(&Effect::blur(clear.cast()?, EVEN))?, bright, dark })
    };
    Ok(Looks { inks: haze.turns.map(inks).transpose()?, clear })
}

fn floor(wall: Option<&CompositionBrush>, small: Vector2) -> Result<Option<Ground>> {
    let Some(w) = wall.and_then(|w| w.cast::<CompositionSurfaceBrush>().ok()) else { return Ok(None) };
    let surface = w.Surface()?;
    let own = surface.cast::<CompositionDrawingSurface>()?.Size()?;
    Ok(Some(Ground { surface, scale: Vector2 { X: small.X / own.Width, Y: small.Y / own.Height } }))
}

impl Scene {
    pub(crate) fn veil(&self, glass: &ContainerVisual, before: &SpriteVisual) -> Result<()> {
        let mut sight = self.sight.borrow_mut();
        if !sight.waits {
            return before.SetIsVisible(false);
        }
        glass.SetIsVisible(false)?;
        sight.veiled.push((glass.clone(), before.clone()));
        Ok(())
    }
    pub(crate) fn sheet(&self, c: &Compositor, reach: f32, blur: [f32; 2]) -> Result<Rc<Sheet>> {
        let margin = (reach / SHRINK).ceil() + 1.0;
        let mut sheets = self.sheets.borrow_mut();
        sheets.retain(|s| s.1.strong_count() > 0);
        if let Some(s) = sheets.iter().find(|s| s.0 == (margin, blur)).and_then(|s| s.1.upgrade()) {
            return Ok(s);
        }
        let whole = rect(0.0, 0.0, self.size.X, self.size.Y).inset(-margin, -margin);
        let (all, stage) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let mut seen = vec![];
        let mut half = |blur: f32, y: f32| -> Result<Half> {
            let look = c.CreateEffectFactory(&Effect::blur(self.looks.clear.cast()?, blur))?;
            let mut sprite = |onto: &ContainerVisual| -> Result<Half> {
                let parts = RefCell::new(vec![]);
                let (brush, s) = self.brush(c, &look, |b| {
                    parts.borrow_mut().push(b.clone());
                    b.SetOffset(Vector2 { X: margin, Y: margin })
                })?;
                seen.push(s);
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(&brush)?;
                v.SetSize(Vector2 { X: whole.w, Y: whole.h })?;
                v.SetOffset(Vector3 { X: 0.0, Y: y, Z: 0.0 })?;
                onto.Children()?.InsertAtTop(&v)?;
                Ok((v, parts.into_inner()))
            };
            sprite(&all)?;
            sprite(&stage)
        };
        let halves = [half(blur[0], 0.0)?, half(blur[1], whole.h)?];
        let live = c.CreateVisualSurface()?;
        live.SetSourceVisual(&all)?;
        live.SetSourceSize(Vector2 { X: whole.w, Y: whole.h * 2.0 })?;
        let live: ICompositionSurface = live.cast()?;
        let shown = RefCell::new(live.clone());
        let sheet = Rc::new(Sheet {
            place: c.CreatePropertySet()?,
            stage,
            halves,
            whole,
            shown,
            live: live.clone(),
            users: RefCell::default(),
            next: RefCell::default(),
            done: Cell::new(None),
            painted: RefCell::default(),
            _seen: seen,
        });
        sheet.put(live, whole)?;
        sheets.push(((margin, blur), Rc::downgrade(&sheet)));
        Ok(sheet)
    }
    fn sheets(&self) -> Vec<Rc<Sheet>> {
        self.sheets.borrow().iter().filter_map(|s| s.1.upgrade()).collect()
    }
    fn bake(&self, gfx: &Rc<Gfx>, part: Option<Rect>) -> Result<bool> {
        if !gfx.captures() {
            return self.paint(gfx, part).map(|_| false);
        }
        let change = self.sight.borrow().changes;
        self.sheets().iter().try_fold(false, |waits, s| Ok(s.bake(gfx, change, part)? || waits))
    }
    fn paint(&self, gfx: &Rc<Gfx>, part: Option<Rect>) -> Result<()> {
        let sight = self.sight.borrow();
        let sheets = self.sheets.borrow();
        sheets.iter().filter_map(|(kind, s)| s.upgrade().map(|s| (kind.1, s))).try_for_each(|(blur, s)| match &sight.picture {
            Some(Picture { own: Some(b), scale, from, .. }) => s.paint(gfx, sight.changes, part, &self.looks.clear, blur, (b, *scale, *from)),
            _ => s.bare(),
        })
    }
    pub(crate) fn inks(&self) -> Option<&Inks> {
        self.looks.inks.as_ref()
    }
    pub(crate) fn even(&self, c: &Compositor, inks: &Inks, more: f32, shape: impl Fn(&HSTRING) -> Result<ExpressionAnimation>) -> Result<Patch> {
        self.part(c, &inks.even, EVEN * SHRINK * 3.0 + more, shape)
    }
    fn part(&self, c: &Compositor, look: &CompositionEffectFactory, reach: f32, shape: impl Fn(&HSTRING) -> Result<ExpressionAnimation>) -> Result<Patch> {
        let margin = (reach / SHRINK).ceil() + 1.0;
        let sides = [("px", "w", "ax", self.size.X), ("py", "h", "ay", self.size.Y)];
        let near = |i: usize| format!("(g.{} - g.{} * g.{})", sides[i].0, sides[i].1, sides[i].2);
        let origin = [0, 1].map(|i| format!("(Floor({} / {SHRINK}) - {margin})", near(i)));
        let whole = sides.map(|(_, side, ..)| format!("(Ceil(g.{side} / {SHRINK} / {STEP}) * {STEP} + {})", margin * 2.0 + 1.0));

        let aim = |b: &CompositionSurfaceBrush| b.StartAnimation(h!("Offset"), &shape(&HSTRING::from(format!("Vector2(-{}, -{})", origin[0], origin[1])))?);
        let (clear, seen) = self.brush(c, look, aim)?;
        Ok(Patch { clear, origin, size: whole, seen })
    }
    fn brush(&self, c: &Compositor, look: &CompositionEffectFactory, place: impl Fn(&CompositionSurfaceBrush) -> Result<()>) -> Result<(CompositionEffectBrush, Seen)> {
        let aim = |b: &CompositionSurfaceBrush| crate::gfx::lay(b).and_then(|_| place(b));
        let clear = look.CreateBrush()?;
        let windows = c.CreateSurfaceBrush()?;
        aim(&windows)?;
        clear.SetSourceParameter(WINDOWS, &windows)?;
        if let Some(g) = &self.ground {
            let ground = c.CreateSurfaceBrushWithSurface(&g.surface)?;
            aim(&ground)?;
            ground.SetScale(g.scale)?;
            clear.SetSourceParameter(GROUND, &ground)?;
        }
        let mut sight = self.sight.borrow_mut();
        sight.put(&windows)?;
        sight.brushes.push(windows.clone());
        let seen = Seen { sight: self.sight.clone(), brush: windows };
        Ok((clear, seen))
    }
}

struct Flat {
    stage: ContainerVisual,
    next: Option<(IAsyncOperation<ICompositionSurface>, Rect)>,
    last: Option<Rect>,
    old: bool,
    shown: Option<(Vec<u8>, Rect)>,
    same: u32,
    magnifier: Option<(Magnifier, Layer)>,
}

pub struct Desktop {
    gfx: Rc<Gfx>,
    win: HWND,
    windows: ContainerVisual,
    flat: Option<Flat>,
    scene: Scene,
    worn: (Option<Color>, Haze),
    device: u64,
    since: Option<Instant>,
    lost: u8,
    views: Vec<View>,
}

type FrameId = unsafe extern "system" fn(COMPOSITION_FRAME_ID_TYPE, *mut u64) -> HRESULT;

pub fn frames() -> Option<u64> {
    static ASK: OnceLock<Option<FrameId>> = OnceLock::new();
    let ask = (*ASK.get_or_init(|| unsafe {
        let f = GetProcAddress(LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, s!("DCompositionGetFrameId"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, FrameId>(f))
    }))?;
    let mut n = 0;
    unsafe { ask(COMPOSITION_FRAME_ID_COMPLETED, &mut n) }.is_ok().then_some(n)
}

pub fn pictures() -> u64 {
    PICTURES.load(Ordering::Relaxed)
}

impl Desktop {
    pub fn new(gfx: &Rc<Gfx>, win: isize, size: (f32, f32), wall: Option<&CompositionBrush>, plain: Color, haze: Haze) -> Result<Desktop> {
        let c = &gfx.compositor;
        let small = Vector2 { X: (size.0 / SHRINK).ceil(), Y: (size.1 / SHRINK).ceil() };
        let windows = c.CreateContainerVisual()?;
        windows.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        windows.SetScale(Vector3 { X: DETAIL, Y: DETAIL, Z: 1.0 })?;
        let magnifier = if gfx.captures() { None } else { Magnifier::new().ok().zip(gfx.layer().ok()) };
        let sees = gfx.captures() || magnifier.is_some();
        let flat = Flat { stage: c.CreateContainerVisual()?, next: None, last: None, old: false, shown: None, same: 0, magnifier };
        flat.stage.Children()?.InsertAtTop(&windows)?;

        let ground = floor(wall, small)?;
        let bare = ground.is_none().then_some(plain);
        let looks = look(c, bare, haze)?;
        Ok(Desktop {
            gfx: gfx.clone(),
            win: HWND(win as _),
            windows,
            flat: sees.then_some(flat),
            scene: Scene {
                sight: Rc::new(RefCell::new(Sight { nothing: gfx.nothing()?, picture: None, changes: 0, brushes: vec![], waits: true, veiled: vec![] })),
                ground,
                size: small,
                looks,
                sheets: Rc::default(),
            },
            worn: (bare, haze),
            device: gfx.generation(),
            since: None,
            lost: 0,
            views: vec![],
        })
    }

    pub fn scene(&self) -> Scene {
        self.scene.clone()
    }
    pub fn lasts(&self) -> bool {
        self.device == self.gfx.generation()
    }
    pub fn dress(&mut self, wall: Option<&CompositionBrush>, plain: Color, haze: Haze) -> Result<()> {
        let ground = floor(wall, self.scene.size)?;
        let worn = (ground.is_none().then_some(plain), haze);
        if worn != self.worn {
            let c = &self.gfx.compositor;
            self.scene.looks = look(c, worn.0, haze)?;
            self.worn = worn;
        }
        self.scene.ground = ground;
        self.scene.sheets = Rc::default();
        Ok(())
    }
    pub fn rest(&mut self) {
        self.since = None;
        if self.views.is_empty() {
            return;
        }
        self.views.clear();
        let _ = self.stack();
        if let Some(f) = &mut self.flat {
            f.forget();
            f.old = true;
        }
    }
    pub fn place(&self) -> Option<Rect> {
        self.flat.as_ref().filter(|f| f.old).and_then(|f| f.last)
    }
    pub fn wait(&mut self, now: Instant) {
        let since = *self.since.get_or_insert(now);
        let mut sight = self.scene.sight.borrow_mut();
        if sight.waits && tired(since, now) {
            let _ = sight.unveil();
        }
    }

    pub fn blank(&self) -> bool {
        !self.views.is_empty() && self.scene.sight.borrow().picture.is_none() && self.flat.as_ref().is_some_and(|f| !f.waits())
    }
    pub fn covers(&self, need: Rect) -> bool {
        self.views.is_empty() || self.flat.as_ref().is_none_or(|f| !f.old && f.last.is_some_and(|l| within(need, l)))
    }
    pub fn look(&mut self, again: bool, need: Rect, moving: bool) -> bool {
        let again = again && !self.views.is_empty();
        let looked = self.flat.as_mut().map(|f| f.look(&self.gfx, self.win, &self.windows, &self.scene.sight, again.then(|| next(f.last, need, moving))));
        let part = self.flat.as_ref().and_then(|f| f.last).filter(|_| !moving);
        match looked.map(|l| l.and_then(|waits| Ok(self.scene.bake(&self.gfx, part)? || waits))) {
            Some(Ok(waits)) => {
                self.lost = if waits { self.lost } else { 0 };
                waits
            }
            Some(Err(_)) => {
                self.lose();
                false
            }
            None => false,
        }
    }
    fn lose(&mut self) {
        self.lost += 1;
        if let Some(f) = &mut self.flat {
            f.forget();
            f.old = true;
        }
        if self.lost < LOST {
            return;
        }
        self.flat = None;
        self.views.clear();
        let _ = self.stack();
        let _ = self.scene.sheets().iter().try_for_each(|s| s.put(s.live.clone(), s.whole));
        let _ = self.scene.sight.borrow_mut().change(None);
    }
    pub fn still(&self) -> bool {
        self.flat.as_ref().is_some_and(|f| f.same >= STILL)
    }
    pub fn magnified(&self) -> bool {
        self.magnifier().is_some()
    }
    pub fn pause(&self) -> Duration {
        self.magnifier().map_or(Duration::ZERO, |m| REST.max(m.took * 2))
    }
    fn magnifier(&self) -> Option<&Magnifier> {
        self.flat.as_ref()?.magnifier.as_ref().map(|m| &m.0)
    }

    pub fn show(&mut self, list: &[(isize, Rect)]) -> bool {
        if list.is_empty() && self.views.is_empty() {
            self.bare();
            return false;
        }
        if self.views.len() == list.len() && self.views.iter().zip(list).all(|(v, l)| v.source == l.0 && v.at == l.1) {
            return false;
        }
        let order: Vec<isize> = self.views.iter().map(|v| v.source).collect();
        let mut old = std::mem::take(&mut self.views);
        for (source, at) in list {
            let view = match old.iter().position(|v| v.source == *source) {
                Some(i) => {
                    let mut v = old.remove(i);
                    let _ = v.go(*at);
                    Some(v)
                }
                None => self.open(*source, *at).ok(),
            };
            self.views.extend(view);
        }
        if self.views.is_empty() {
            self.bare();
        }
        if !old.is_empty() || self.views.iter().map(|v| v.source).ne(order) {
            let _ = self.stack();
        }
        true
    }

    fn bare(&mut self) {
        let Some(f) = &mut self.flat else { return };
        (f.last, f.old) = (None, false);
        f.forget();
        let mut sight = self.scene.sight.borrow_mut();
        if sight.waits || sight.picture.is_some() {
            let _ = sight.change(None);
        }
    }

    fn stack(&self) -> Result<()> {
        let kids = self.windows.Children()?;
        kids.RemoveAll()?;
        self.views.iter().filter_map(|v| v.live.as_ref()).try_for_each(|l| kids.InsertAtTop(&l.visual))
    }

    fn open(&self, source: isize, at: Rect) -> Result<View> {
        if self.flat.as_ref().is_none_or(|f| f.magnifier.is_some()) {
            return Ok(View { source, at, live: None });
        }
        let live = Live::new(&self.gfx, self.win, source, POINT::default(), whole(at))?;
        live.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        Ok(View { source, at, live: Some(live) })
    }
}

impl Flat {
    fn waits(&self) -> bool {
        self.next.is_some() || self.magnifier.as_ref().is_some_and(|m| m.0.waits())
    }
    fn forget(&mut self) {
        self.next = None;
        if let Some((m, _)) = &mut self.magnifier {
            m.forget();
        }
    }
    fn look(&mut self, gfx: &Gfx, win: HWND, windows: &ContainerVisual, sight: &RefCell<Sight>, area: Option<Rect>) -> Result<bool> {
        if let Some((m, layer)) = &mut self.magnifier {
            let asked = m.waits();
            match m.look()? {
                Found::Waits => return Ok(true),
                Found::Same => self.same += asked as u32,
                Found::New(shot, at) => {
                    self.same = 0;
                    let (w, h) = (shot.w as f32, shot.h as f32);
                    let shot = Bitmap::new(shot.w, shot.h, shot.bgra);
                    layer.paint(w, h, 1.0, |p| p.image(&shot, p.area(), 0.0, 1.0))?;
                    sight.borrow_mut().change(Some(Picture { surface: layer.brush().Surface()?, scale: 1.0 / (SHRINK * DETAIL), from: (at.x, at.y), own: Some(shot) }))?;
                }
            }
            if let Some(area) = area {
                m.ask(origin(win), area, sight.borrow().picture.is_none())?;
                (self.last, self.old) = (Some(area), false);
                PICTURES.fetch_add(1, Ordering::Relaxed);
            }
            return Ok(area.is_some());
        }
        if let Some((op, seen)) = &self.next {
            match op.Status()? {
                AsyncStatus::Started => return Ok(true),
                AsyncStatus::Completed => {
                    let (surface, size) = (op.GetResults()?, pixels(*seen));
                    let px = gfx.read(&surface, size.Width as u32, size.Height as u32).ok();
                    let same = sight.borrow().picture.is_some() && px.as_ref().zip(self.shown.as_ref()).is_some_and(|(px, (last, at))| at == seen && alike(px, last));
                    if same {
                        self.same += 1;
                    } else {
                        self.same = 0;
                        self.shown = px.map(|px| (px, *seen));
                        sight.borrow_mut().change(Some(Picture { surface, scale: 1.0 / (SHRINK * DETAIL), from: (seen.x, seen.y), own: None }))?;
                    }
                }
                _ => return Err(op.ErrorCode()?.into()),
            }
            self.next = None;
        }
        if let Some(area) = area {
            let size = pixels(area);
            self.stage.SetSize(Vector2 { X: size.Width as f32, Y: size.Height as f32 })?;
            windows.SetOffset(Vector3 { X: -area.x * DETAIL, Y: -area.y * DETAIL, Z: 0.0 })?;
            self.next = Some((gfx.capture(&self.stage, size)?, area));
            (self.last, self.old) = (Some(area), false);
            PICTURES.fetch_add(1, Ordering::Relaxed);
        }
        Ok(area.is_some())
    }
}

fn whole(at: Rect) -> SIZE {
    SIZE { cx: at.w as i32, cy: at.h as i32 }
}

impl View {
    fn go(&mut self, at: Rect) -> Result<()> {
        let was = std::mem::replace(&mut self.at, at);
        let Some(live) = &self.live else { return Ok(()) };
        if (was.w, was.h) != (at.w, at.h) {
            live.resize(POINT::default(), whole(at))?;
        }
        live.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.windows.Children().and_then(|k| k.RemoveAll());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use smooth_shapes::color::rgb;

    const SCREEN: (f32, f32) = (2560.0, 1440.0);

    #[test]
    fn an_area_is_rounded_outward_and_ends_with_the_screen() {
        assert_eq!(tiled(rect(70.0, 130.0, 50.0, 70.0), SCREEN), rect(64.0, 128.0, 64.0, 128.0));
        assert_eq!(tiled(rect(64.0, 128.0, 64.0, 64.0), SCREEN), rect(64.0, 128.0, 64.0, 64.0));
        assert_eq!(tiled(rect(-300.0, 1380.0, 5000.0, 400.0), SCREEN), rect(0.0, 1344.0, 2560.0, 96.0));
        assert_eq!(tiled(rect(71.0, 131.0, 48.0, 68.0), SCREEN), tiled(rect(70.0, 130.0, 50.0, 70.0), SCREEN));
    }
    #[test]
    fn an_area_is_never_empty_and_starts_on_a_whole_pixel() {
        for size in [SCREEN, (1366.0, 768.0), (1921.0, 1081.0), (40.0, 1.0)] {
            for at in [-900.0, 0.0, 33.0, 700.0, 1365.5, 1920.0, 9000.0] {
                let r = tiled(rect(at, at, 0.0, 0.0), size);
                let p = pixels(r);
                assert!(p.Width > 0 && p.Height > 0 && within(r, rect(0.0, 0.0, size.0, size.1)), "{r:?}");
                assert_eq!(((r.x * DETAIL).fract(), (r.y * DETAIL).fract()), (0.0, 0.0));
            }
        }
        assert_eq!((pixels(rect(0.0, 0.0, 1366.0, 769.0)).Width, pixels(rect(0.0, 0.0, 1366.0, 769.0)).Height), (683, 384));
    }
    #[test]
    fn an_area_holds_all_glass_where_it_is_and_where_it_goes() {
        let bar = rect(900.0, 1380.0, 700.0, 48.0);
        let (small, large) = (rect(1200.0, 1380.0, 200.0, 48.0), rect(1000.0, 700.0, 600.0, 728.0));
        let all = |v: &[(Rect, Rect)]| area(v.iter().copied(), 1.0, 1.0, SCREEN);
        assert_eq!(all(&[]), None);
        let rest = all(&[(bar, bar)]).unwrap();
        assert!(rest.y > 1100.0 && rest.bottom() == 1440.0);
        let opens = all(&[(bar, bar), (small, large)]).unwrap();
        assert!(within(large, opens) && within(rest, opens));
        let past = rect(large.x - 20.0, large.y - 62.0, large.w + 40.0, large.h + 62.0);
        assert!(within(all(&[(bar, bar), (past, large)]).unwrap(), opens));
    }
    #[test]
    fn an_area_shrinks_only_at_rest() {
        let (small, large, other) = (rect(64.0, 64.0, 64.0, 64.0), rect(0.0, 0.0, 256.0, 256.0), rect(256.0, 0.0, 64.0, 64.0));
        assert!(within(small, large) && within(large, large) && !within(large, small) && !within(other, large));
        assert_eq!((next(None, small, true), next(Some(large), small, true), next(Some(large), small, false)), (small, large, small));
        assert_eq!((next(Some(small), large, false), next(Some(large), other, false)), (large, rect(0.0, 0.0, 320.0, 256.0)));
    }

    fn until<T>(op: &IAsyncOperation<T>) -> T
    where
        T: windows::core::RuntimeType + 'static,
    {
        use windows::Win32::UI::WindowsAndMessaging::*;
        for _ in 0..500 {
            let mut m = MSG::default();
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            if op.Status().unwrap() != AsyncStatus::Started {
                return op.GetResults().unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no picture");
    }

    #[test]
    fn a_part_shows_the_same_as_the_whole() {
        let (_queue, gfx) = stage();
        let c = &gfx.compositor;
        let size = (1280.0, 720.0);
        let mut d = Desktop::new(&gfx, 0, size, None, rgb(0x000000), Haze::full(true)).unwrap();
        for i in 0..80 {
            let v = c.CreateSpriteVisual().unwrap();
            let shade = (i * 37 % 200 + 40) as u32;
            v.SetBrush(&c.CreateColorBrushWithColor(crate::glass::ui_color(rgb(shade << 16 | (255 - shade) << 8 | (i * 91 % 255) as u32))).unwrap()).unwrap();
            v.SetSize(Vector2 { X: 61.0, Y: 47.0 }).unwrap();
            v.SetOffset(Vector3 { X: (i % 10) as f32 * 128.0 + 9.0, Y: (i / 10) as f32 * 90.0 + 5.0, Z: 0.0 }).unwrap();
            d.windows.Children().unwrap().InsertAtTop(&v).unwrap();
        }
        let glass = rect(700.0, 420.0, 240.0, 120.0);
        let shape = c.CreatePropertySet().unwrap();
        for (name, v) in [(h!("px"), glass.x), (h!("py"), glass.y), (h!("w"), glass.w), (h!("h"), glass.h), (h!("ax"), 0.0), (h!("ay"), 0.0)] {
            shape.InsertScalar(name, v).unwrap();
        }
        let patch = d
            .scene
            .part(c, &c.CreateEffectFactory(&d.scene.looks.clear).unwrap(), 20.0, |e| {
                let x = c.CreateExpressionAnimationWithExpression(e)?;
                x.SetReferenceParameter(h!("g"), &shape)?;
                Ok(x)
            })
            .unwrap();
        let sprite = c.CreateSpriteVisual().unwrap();
        let (w, h) = (90, 50);
        sprite.SetSize(Vector2 { X: w as f32, Y: h as f32 }).unwrap();
        let stage = c.CreateContainerVisual().unwrap();
        stage.SetSize(Vector2 { X: w as f32, Y: h as f32 }).unwrap();
        stage.Children().unwrap().InsertAtTop(&sprite).unwrap();
        let mut seen = |area: Rect| {
            let flat = d.flat.as_mut().unwrap();
            flat.look(&gfx, d.win, &d.windows, &d.scene.sight, Some(area)).unwrap();
            until(&flat.next.as_ref().unwrap().0);
            assert!(!flat.look(&gfx, d.win, &d.windows, &d.scene.sight, None).unwrap());
            let picture = until(&gfx.capture(&stage, SizeInt32 { Width: w, Height: h }).unwrap());
            gfx.read(&picture, w as u32, h as u32).unwrap()
        };
        sprite.SetBrush(&patch.clear).unwrap();
        let whole = seen(rect(0.0, 0.0, size.0, size.1));
        assert!(whole.iter().any(|b| *b > 100) && whole.chunks(4).any(|p| p != &whole[..4]));
        let part = seen(tiled(glass.inset(-60.0, -60.0), size));
        let most = whole.iter().zip(&part).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(most <= Some(UNSEEN), "{most:?}");
    }
    pub(crate) const SIZE: (f32, f32) = (1280.0, 720.0);
    const RED: usize = 2;
    const GREEN: usize = 1;
    const BLUE: usize = 0;

    const TRIES: usize = 50;
    pub(crate) fn stage() -> (windows::System::DispatcherQueueController, Rc<Gfx>) {
        use windows::Win32::System::WinRT::*;
        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        (unsafe { CreateDispatcherQueueController(options) }.unwrap(), Gfx::new().unwrap())
    }
    pub(crate) fn sheet(gfx: &Gfx, color: u32) -> SpriteVisual {
        let v = gfx.compositor.CreateSpriteVisual().unwrap();
        v.SetBrush(&gfx.compositor.CreateColorBrushWithColor(crate::glass::ui_color(rgb(color))).unwrap()).unwrap();
        v.SetSize(Vector2 { X: SIZE.0, Y: SIZE.1 }).unwrap();
        v
    }
    fn wall(gfx: &Rc<Gfx>, color: u32) -> (crate::Layer, CompositionBrush) {
        let l = gfx.layer().unwrap();
        l.paint(64.0, 36.0, 1.0, |p| p.fill(p.area(), 0.0, rgb(color))).unwrap();
        let b = l.brush().cast().unwrap();
        (l, b)
    }
    pub(crate) fn behind(d: &Desktop, v: &SpriteVisual) {
        d.windows.Children().unwrap().InsertAtTop(v).unwrap();
    }
    pub(crate) fn picture(d: &mut Desktop) {
        let flat = d.flat.as_mut().unwrap();
        for _ in 0..TRIES {
            flat.look(&d.gfx, d.win, &d.windows, &d.scene.sight, Some(rect(0.0, 0.0, SIZE.0, SIZE.1))).unwrap();
            until(&flat.next.as_ref().unwrap().0);
            flat.look(&d.gfx, d.win, &d.windows, &d.scene.sight, None).unwrap();
            if flat.shown.as_ref().is_some_and(|s| drawn(&s.0)) {
                break;
            }
        }
    }
    fn drawn(px: &[u8]) -> bool {
        px.iter().any(|b| *b > 0)
    }
    pub(crate) fn bake(d: &Desktop) {
        while d.scene.bake(&d.gfx, None).unwrap() {
            d.scene.sheets().iter().filter_map(|s| s.next.borrow().as_ref().map(|n| n.0.clone())).for_each(|op| {
                until(&op);
            });
        }
    }
    fn shot(gfx: &Gfx, v: &Visual, same: usize) -> Vec<u8> {
        let stage = gfx.compositor.CreateContainerVisual().unwrap();
        stage.SetSize(Vector2 { X: 400.0, Y: 300.0 }).unwrap();
        stage.Children().unwrap().InsertAtTop(v).unwrap();
        let (mut last, mut seen, mut far) = (vec![], 0, 0);
        for _ in 0..TRIES {
            let next = until(&gfx.capture(&stage, SizeInt32 { Width: 400, Height: 300 }).unwrap());
            let px = gfx.read(&next, 400, 300).unwrap();
            far = px.iter().zip(&last).map(|(a, b): (&u8, &u8)| a.abs_diff(*b)).max().unwrap_or(0);
            seen = if !drawn(&px) {
                0
            } else if far <= UNSEEN {
                seen + 1
            } else {
                1
            };
            last = px;
            if seen == same {
                break;
            }
        }
        stage.Children().unwrap().RemoveAll().unwrap();
        assert_eq!(seen, same, "the picture never rests, the last two are {far} apart");
        last
    }
    pub(crate) fn photo(gfx: &Gfx, v: &Visual) -> Vec<u8> {
        shot(gfx, v, 3)
    }
    fn pixel(gfx: &Gfx, v: &Visual, x: usize, y: usize) -> [u8; 4] {
        let look = || shot(gfx, v, 1)[(y * 400 + x) * 4..][..4].try_into().unwrap();
        (0..TRIES).map(|_| look()).find(|px: &[u8; 4]| px[..3] != [0; 3]).unwrap_or_default()
    }
    fn is(px: [u8; 4], color: usize) -> bool {
        (0..3).all(|i| i == color || px[color] > px[i].saturating_add(60))
    }

    #[test]
    fn waiting_has_an_end() {
        let since = Instant::now();
        assert!(!tired(since, since) && !tired(since, since + PATIENCE / 2) && tired(since, since + PATIENCE));
        assert!(!tired(since + PATIENCE, since));
    }
    #[test]
    fn the_windows_stay_in_the_glass_while_its_style_changes() {
        let (_queue, gfx) = stage();
        let c = &gfx.compositor;
        let (_a, blue) = wall(&gfx, 0x0000ff);
        let (_b, green) = wall(&gfx, 0x00ff00);
        let mut d = Desktop::new(&gfx, 0, SIZE, Some(&blue), rgb(0x0000ff), Haze::full(true)).unwrap();
        d.windows.Children().unwrap().InsertAtTop(&sheet(&gfx, 0xff0000)).unwrap();
        let shape = c.CreatePropertySet().unwrap();
        for (name, v) in [(h!("px"), 300.0), (h!("py"), 200.0), (h!("w"), 240.0), (h!("h"), 120.0), (h!("ax"), 0.0), (h!("ay"), 0.0)] {
            shape.InsertScalar(name, v).unwrap();
        }
        let shown = |d: &Desktop, color: usize| {
            let patch = d
                .scene()
                .part(c, &c.CreateEffectFactory(&d.scene.looks.clear).unwrap(), 20.0, |e| {
                    let x = c.CreateExpressionAnimationWithExpression(e)?;
                    x.SetReferenceParameter(h!("g"), &shape)?;
                    Ok(x)
                })
                .unwrap();
            let v = c.CreateSpriteVisual().unwrap();
            v.SetSize(Vector2 { X: 90.0, Y: 50.0 }).unwrap();
            v.SetBrush(&patch.clear).unwrap();
            let px = pixel(&gfx, &v.cast().unwrap(), 45, 25);
            assert!(is(px, color), "{px:?}");
        };
        shown(&d, BLUE);
        picture(&mut d);
        shown(&d, RED);
        for (wall, dark) in [(Some(&green), true), (Some(&green), false), (None, false), (Some(&blue), true)] {
            d.dress(wall, rgb(0x00ff00), Haze::full(dark)).unwrap();
            shown(&d, RED);
        }
        d.dress(Some(&green), rgb(0x00ff00), Haze::full(true)).unwrap();
        d.bare();
        shown(&d, GREEN);
    }
    #[test]
    fn a_still_picture_is_shown_once_and_a_new_one_at_once() {
        let (_queue, gfx) = stage();
        let mut d = Desktop::new(&gfx, 0, SIZE, None, rgb(0x0000ff), Haze::full(true)).unwrap();
        d.windows.Children().unwrap().InsertAtTop(&sheet(&gfx, 0xff0000)).unwrap();
        picture(&mut d);
        let first = d.scene.sight.borrow().changes;
        (0..STILL).for_each(|_| picture(&mut d));
        assert!(d.still() && d.scene.sight.borrow().changes == first);
        d.windows.Children().unwrap().InsertAtTop(&sheet(&gfx, 0x00ff00)).unwrap();
        picture(&mut d);
        assert!(!d.still() && d.scene.sight.borrow().changes == first + 1);
    }
    #[test]
    fn a_painted_sheet_looks_like_a_captured_one() {
        let (_queue, gfx) = stage();
        let px = (0..320 * 180).flat_map(|i| [(i % 320 / 2) as u8 + 60, (i / 320) as u8 + 40, if i / 24 % 2 == 0 { 220 } else { 30 }, 255]).collect();
        let shot = Bitmap::new(320, 180, px);
        let layer = gfx.layer().unwrap();
        layer.paint(320.0, 180.0, 1.0, |p| p.image(&shot, p.area(), 0.0, 1.0)).unwrap();
        for dark in [true, false] {
            let d = Desktop::new(&gfx, 0, SIZE, None, rgb(0x0000ff), Haze::full(dark)).unwrap();
            let picture = Picture { surface: layer.brush().Surface().unwrap(), scale: 1.0 / (SHRINK * DETAIL), from: (192.0, 128.0), own: Some(shot.clone()) };
            d.scene.sight.borrow_mut().change(Some(picture)).unwrap();
            let s = d.scene().sheet(&gfx.compositor, 20.0, [0.2, 3.0]).unwrap();
            let v = gfx.compositor.CreateSpriteVisual().unwrap();
            v.SetSize(Vector2 { X: 400.0, Y: 300.0 }).unwrap();
            let b = gfx.compositor.CreateSurfaceBrushWithSurface(&s.surface()).unwrap();
            crate::gfx::lay(&b).unwrap();
            v.SetBrush(&b).unwrap();
            let _users = s.serve(vec![b]);
            let part = Some(rect(420.0, 300.0, 60.0, 60.0));
            let look = || photo(&gfx, &v.cast().unwrap());
            assert!(d.scene.bake(&gfx, part).unwrap());
            until(&s.next.borrow().as_ref().unwrap().0);
            assert!(!d.scene.bake(&gfx, part).unwrap());
            let (captured, at) = (look(), s.done.take().unwrap().1);
            d.scene.paint(&gfx, part).unwrap();
            let painted = look();
            let mut far = vec![];
            for half in [0.0, at.h] {
                for (x, y) in [(80, 70), (100, 80), (90, 75)] {
                    let i = ((y + half as usize) * 400 + x) * 4;
                    if i + 4 <= painted.len() {
                        assert!(captured[i + 3] == 255, "nothing there");
                        far.extend((0..4).map(|c| captured[i + c].abs_diff(painted[i + c])));
                    }
                }
            }
            assert!(far.len() >= 12 && far.iter().all(|f| *f <= 3), "{at:?} {far:?}");
        }
    }
    #[test]
    fn a_part_of_a_sheet_has_room_to_grow_and_ends_with_the_sheet() {
        let whole = rect(-30.0, -30.0, 914.0, 540.0);
        let strip = small(rect(0.0, 1216.0, 2560.0, 224.0), whole);
        assert_eq!((strip.x, strip.right(), strip.bottom()), (whole.x, whole.right(), whole.bottom()));
        assert!(strip.y * SHRINK <= 1216.0 - SLACK && strip.y > whole.y);
        assert_eq!(small(rect(0.0, 0.0, 2560.0, 1440.0), whole), whole);
    }
    #[test]
    fn the_blurred_picture_follows_what_is_behind() {
        let (_queue, gfx) = stage();
        let c = &gfx.compositor;
        let mut d = Desktop::new(&gfx, 0, SIZE, None, rgb(0x0000ff), Haze::full(true)).unwrap();
        let sheet_of = |d: &Desktop| {
            let s = d.scene().sheet(c, 20.0, [0.2, 1.0]).unwrap();
            let v = c.CreateSpriteVisual().unwrap();
            v.SetSize(Vector2 { X: 90.0, Y: 300.0 }).unwrap();
            let b = c.CreateSurfaceBrushWithSurface(&s.surface()).unwrap();
            crate::gfx::lay(&b).unwrap();
            v.SetBrush(&b).unwrap();
            (v, s.serve(vec![b]), s)
        };
        let baked = |d: &Desktop, (v, _, s): &(SpriteVisual, Rc<Vec<CompositionSurfaceBrush>>, Rc<Sheet>), color: usize| {
            assert!(d.scene.bake(&gfx, Some(rect(0.0, 0.0, 90.0, 50.0))).unwrap());
            until(&s.next.borrow().as_ref().unwrap().0);
            assert!(!d.scene.bake(&gfx, Some(rect(0.0, 0.0, 90.0, 50.0))).unwrap() && s.surface() != s.live);
            for y in [25, 125] {
                let px = pixel(&gfx, &v.cast().unwrap(), 45, y);
                assert!(is(px, color), "{y} {px:?}");
            }
        };
        let seen = sheet_of(&d);
        baked(&d, &seen, BLUE);
        for (color, wanted) in [(0xff0000, RED), (0x00ff00, GREEN)] {
            behind(&d, &sheet(&gfx, color));
            picture(&mut d);
            baked(&d, &seen, wanted);
        }
        d.dress(None, rgb(0x0000ff), Haze::full(false)).unwrap();
        let fresh = sheet_of(&d);
        assert!(!Rc::ptr_eq(&seen.2, &fresh.2));
        baked(&d, &fresh, GREEN);
        d.bare();
        baked(&d, &fresh, BLUE);
        assert!(d.scene.bake(&gfx, None).unwrap());
    }
    #[test]
    fn glass_keeps_what_was_behind_it_until_something_better_comes() {
        use crate::{Backdrop, Glass, GlassStyle, Shape};
        use smooth_shapes::color::Palette;
        let (_queue, gfx) = stage();
        let (_a, blue) = wall(&gfx, 0x0000ff);
        let clear = |dark| Palette { tint: (rgb(0).alpha(0.0), rgb(0).alpha(0.0)), ..Palette::liquid(dark, rgb(0x0091ff), 0.5) };
        let style = |b: Backdrop, liquid: bool, fade: u64| {
            let mut s = GlassStyle::new(&gfx, b, 1.0, (0.5, 1.0), (0.0, 1.0)).unwrap();
            (s.liquid, s.fade) = (liquid.then_some(1.0), Duration::from_millis(fade));
            s
        };
        let glass = Glass::new(&gfx, (400.0, 300.0)).unwrap();
        glass.move_to(Shape { rect: rect(50.0, 50.0, 300.0, 200.0), radius: 20.0 }, None).unwrap();
        glass.show().unwrap();
        let solid = Palette { solid: rgb(0x00ff00), ..clear(true) };
        let seen = |color: usize| {
            for (x, y) in [(200, 150), (56, 150)] {
                let px = pixel(&gfx, &glass.root.cast().unwrap(), x, y);
                assert!(is(px, color), "{px:?} at {x} {y}");
            }
        };
        glass.style(&style(Backdrop::Solid, false, 0), &solid).unwrap();
        seen(GREEN);

        let mut d = Desktop::new(&gfx, 0, SIZE, Some(&blue), rgb(0), Haze::full(true)).unwrap();
        d.windows.Children().unwrap().InsertAtTop(&sheet(&gfx, 0xff0000)).unwrap();
        for _ in 0..2 {
            glass.style(&style(Backdrop::Desktop(d.scene()), true, 0), &solid).unwrap();
            seen(GREEN);
        }
        picture(&mut d);
        seen(RED);

        for dark in [false, true, true] {
            d.dress(Some(&blue), rgb(0), Haze::full(dark)).unwrap();
            glass.style(&style(Backdrop::Desktop(d.scene()), true, 400), &clear(dark)).unwrap();
            seen(RED);
        }

        glass.style(&style(Backdrop::Solid, false, 0), &solid).unwrap();
        seen(GREEN);
        let mut late = Desktop::new(&gfx, 0, SIZE, Some(&blue), rgb(0), Haze::full(true)).unwrap();
        glass.style(&style(Backdrop::Desktop(late.scene()), true, 0), &solid).unwrap();
        let now = Instant::now();
        late.wait(now);
        seen(GREEN);
        late.wait(now + PATIENCE);
        seen(BLUE);
    }
    #[test]
    #[ignore = "makes windows, though nobody can see them"]
    fn a_new_window_is_there_in_its_first_picture() {
        use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, WPARAM};
        use windows::Win32::Graphics::{Dwm::*, Gdi::*};
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let make = |color: u32, class: PCWSTR| unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, hbrBackground: CreateSolidBrush(COLORREF(color)), ..Default::default() });
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 100, 100, 400, 300, None, None, None, None).unwrap();
            let on = BOOL(1);
            DwmSetWindowAttribute(h, DWMWA_CLOAK, &on as *const _ as _, 4).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(h);
            h
        };
        let (_queue, gfx) = stage();
        let (own, red, green) = (make(0, w!("SmoothTestOwn")), make(0x0000ff, w!("SmoothTestRed")), make(0x00ff00, w!("SmoothTestGreen")));
        std::thread::sleep(Duration::from_millis(300));
        let (a, b) = ((red.0 as isize, rect(0.0, 0.0, 400.0, 300.0)), (green.0 as isize, rect(600.0, 0.0, 400.0, 300.0)));
        for _ in 0..5 {
            let mut d = Desktop::new(&gfx, own.0 as isize, SIZE, None, rgb(0), Haze::full(true)).unwrap();
            let shot = |d: &Desktop| {
                let s = d.scene.sight.borrow().picture.as_ref().map(|p| p.surface.clone()).unwrap();
                let px = gfx.read(&s, 640, 360).unwrap();
                [(100, RED), (400, GREEN)].map(|(x, color)| px[(75 * 640 + x) * 4 + color] > 200)
            };
            d.show(&[a]);
            picture(&mut d);
            assert_eq!(shot(&d), [true, false]);
            d.show(&[b, a]);
            assert_eq!(shot(&d), [true, false]);
            picture(&mut d);
            assert_eq!(shot(&d), [true, true]);
            d.show(&[a, b]);
            picture(&mut d);
            assert_eq!(shot(&d), [true, true]);

            let all = rect(0.0, 0.0, SIZE.0, SIZE.1);
            assert!(d.covers(all) && d.place().is_none());
            d.rest();
            let _ = unsafe { ShowWindow(own, SW_HIDE) };
            assert!(d.views.is_empty() && shot(&d) == [true, true] && d.place() == Some(all));
            std::thread::sleep(Duration::from_millis(100));
            let _ = unsafe { ShowWindow(own, SW_SHOWNOACTIVATE) };
            d.show(&[a]);
            assert!(!d.covers(all) && !d.blank() && shot(&d) == [true, true]);
            picture(&mut d);
            assert!(d.covers(all) && shot(&d) == [true, false]);
            d.rest();
            d.show(&[]);
            assert!(d.scene.sight.borrow().picture.is_none());
        }
        for h in [own, red, green] {
            unsafe { DestroyWindow(h) }.unwrap();
        }
    }
}
