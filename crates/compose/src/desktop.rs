use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::lens;
use crate::thumbs::Live;
use smooth_shapes::color::{boost, tone, Color};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectComposition::{DCompositionGetFrameId, COMPOSITION_FRAME_ID_COMPLETED};
use windows::UI::Composition::*;
use windows_future::{AsyncStatus, IAsyncOperation};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub(crate) const SHRINK: f32 = 3.0;
pub(crate) const STEP: f32 = 24.0;
const DETAIL: f32 = 0.5;

const TILE: f32 = 64.0;
const MARGIN: f32 = 24.0;
const SWING: f32 = 0.15;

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
    live: Live,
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
}

struct Sight {
    nothing: ICompositionSurface,
    picture: Option<Picture>,
    brushes: Vec<(CompositionSurfaceBrush, f32)>,
}

impl Sight {
    fn put(&self, (brush, scale): &(CompositionSurfaceBrush, f32)) -> Result<()> {
        let Some(p) = &self.picture else { return brush.SetSurface(&self.nothing) };
        brush.SetScale(Vector2 { X: p.scale * scale, Y: p.scale * scale })?;
        brush.SetTransformMatrix(Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: p.from.0 / SHRINK * scale, M32: p.from.1 / SHRINK * scale })?;
        brush.SetSurface(&p.surface)
    }
    fn change(&mut self, picture: Option<Picture>) -> Result<()> {
        self.picture = picture;
        self.brushes.iter().try_for_each(|b| self.put(b))
    }
}

pub(crate) struct Seen {
    sight: Rc<RefCell<Sight>>,
    brushes: Vec<CompositionSurfaceBrush>,
}

impl Drop for Seen {
    fn drop(&mut self) {
        self.sight.borrow_mut().brushes.retain(|b| !self.brushes.contains(&b.0));
    }
}

#[derive(Clone)]
pub struct Scene {
    sight: Rc<RefCell<Sight>>,
    ground: Option<Ground>,
    size: Vector2,
    clear: CompositionEffectFactory,
    split: CompositionEffectFactory,
}

pub struct Patch {
    pub clear: CompositionEffectBrush,
    pub split: CompositionEffectBrush,
    pub origin: [String; 2],
    pub size: [String; 2],
    pub(crate) seen: Seen,
}

struct Part {
    windows: &'static HSTRING,
    ground: &'static HSTRING,
    share: [f32; 3],
    side: f32,
}

impl Part {
    fn scale(&self, amount: f32) -> f32 {
        1.0 + self.side * SPREAD * amount
    }
}

const SPREAD: f32 = 0.016;
const CLEAR: [Part; 1] = [Part { windows: h!("windows"), ground: h!("ground"), share: [1.0, 1.0, 1.0], side: 0.0 }];
const SPLIT: [Part; 2] =
    [Part { windows: h!("warm"), ground: h!("warmground"), share: [1.0, 0.5, 0.0], side: 1.0 }, Part { windows: h!("cold"), ground: h!("coldground"), share: [0.0, 0.5, 1.0], side: -1.0 }];

fn joined(parts: &[Part], name: impl Fn(&Part) -> &'static HSTRING) -> Result<IGraphicsEffectSource> {
    let seen = |p: &Part| Effect::mirror(CompositionEffectSourceParameter::Create(name(p))?.cast()?).cast::<IGraphicsEffectSource>();
    match parts {
        [one] => seen(one),
        _ => Effect::sum(parts.iter().map(|p| Effect::only(seen(p)?, p.share, parts.len()).cast()).collect::<Result<_>>()?).cast(),
    }
}

fn look(c: &Compositor, parts: &[Part], plain: Option<Color>, dark: bool) -> Result<CompositionEffectFactory> {
    let windows = joined(parts, |p| p.windows)?;
    let windows = if dark { Effect::tone(Effect::saturation(windows, boost(dark)).cast()?, tone(dark)) } else { Effect::saturation(Effect::tone(windows, tone(dark)).cast()?, boost(dark)) };
    let ground = match plain {
        Some(p) => Effect::fill([p.r, p.g, p.b, 1.0]).cast()?,
        None => joined(parts, |p| p.ground)?,
    };
    c.CreateEffectFactory(&Effect::over(ground, windows.cast()?))
}

impl Scene {
    pub fn patch(&self, c: &Compositor, reach: f32, fringe: f32, shape: impl Fn(&HSTRING) -> Result<ExpressionAnimation>) -> Result<Patch> {
        let margin = (reach / SHRINK).ceil() + 1.0;
        let sides = [("px", "w", "ax", self.size.X), ("py", "h", "ay", self.size.Y)];
        let near = |i: usize| format!("(g.{} - g.{} * g.{})", sides[i].0, sides[i].1, sides[i].2);
        let origin = [0, 1].map(|i| format!("(Floor({} / {SHRINK}) - {margin})", near(i)));
        let whole = sides.map(|(_, side, ..)| format!("(Ceil(g.{side} / {SHRINK} / {STEP}) * {STEP} + {})", margin * 2.0 + 1.0));

        let aim = |b: &CompositionSurfaceBrush, scale: f32| -> Result<()> {
            b.SetStretch(CompositionStretch::None)?;
            b.SetHorizontalAlignmentRatio(0.0)?;
            b.SetVerticalAlignmentRatio(0.0)?;
            let at = [0, 1].map(|i| format!("(({} + g.{} / 2) / {SHRINK} - {}) * {} - {} * {scale}", near(i), sides[i].1, origin[i], 1.0 - scale, origin[i]));
            b.StartAnimation(h!("Offset"), &shape(&HSTRING::from(format!("Vector2({}, {})", at[0], at[1])))?)
        };
        let mut seen = Seen { sight: self.sight.clone(), brushes: vec![] };
        let mut brush = |factory: &CompositionEffectFactory, parts: &[Part]| -> Result<CompositionEffectBrush> {
            let b = factory.CreateBrush()?;
            for p in parts {
                let windows = c.CreateSurfaceBrush()?;
                let scale = p.scale(fringe);
                aim(&windows, scale)?;
                let entry = (windows.clone(), scale);
                let mut sight = self.sight.borrow_mut();
                sight.put(&entry)?;
                b.SetSourceParameter(p.windows, &windows)?;
                sight.brushes.push(entry);
                seen.brushes.push(windows);
                if let Some(g) = &self.ground {
                    let ground = c.CreateSurfaceBrushWithSurface(&g.surface)?;
                    aim(&ground, scale)?;
                    ground.SetScale(Vector2 { X: g.scale.X * scale, Y: g.scale.Y * scale })?;
                    b.SetSourceParameter(p.ground, &ground)?;
                }
            }
            Ok(b)
        };
        let (clear, split) = (brush(&self.clear, &CLEAR)?, brush(&self.split, &SPLIT)?);
        Ok(Patch { clear, split, origin, size: whole, seen })
    }
}

struct Flat {
    stage: ContainerVisual,
    next: Option<(IAsyncOperation<ICompositionSurface>, Rect)>,
    last: Option<Rect>,
}

pub struct Desktop {
    gfx: Rc<Gfx>,
    win: HWND,
    windows: ContainerVisual,
    flat: Option<Flat>,
    scene: Scene,
    views: Vec<View>,
}

pub fn frames() -> u64 {
    unsafe { DCompositionGetFrameId(COMPOSITION_FRAME_ID_COMPLETED) }.unwrap_or(0)
}

pub fn pictures() -> u64 {
    PICTURES.load(Ordering::Relaxed)
}

impl Desktop {
    pub fn new(gfx: &Rc<Gfx>, win: isize, size: (f32, f32), wall: Option<&CompositionBrush>, plain: Color, dark: bool) -> Result<Desktop> {
        let c = &gfx.compositor;
        let small = Vector2 { X: (size.0 / SHRINK).ceil(), Y: (size.1 / SHRINK).ceil() };
        let windows = c.CreateContainerVisual()?;
        windows.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        windows.SetScale(Vector3 { X: DETAIL, Y: DETAIL, Z: 1.0 })?;
        let flat = Flat { stage: c.CreateContainerVisual()?, next: None, last: None };
        flat.stage.Children()?.InsertAtTop(&windows)?;

        let ground = match wall.and_then(|w| w.cast::<CompositionSurfaceBrush>().ok()) {
            Some(w) => {
                let surface = w.Surface()?;
                let own = surface.cast::<CompositionDrawingSurface>()?.Size()?;
                Some(Ground { surface, scale: Vector2 { X: small.X / own.Width, Y: small.Y / own.Height } })
            }
            None => None,
        };
        let bare = ground.is_none().then_some(plain);
        let (clear, split) = (look(c, &CLEAR, bare, dark)?, look(c, &SPLIT, bare, dark)?);
        Ok(Desktop {
            gfx: gfx.clone(),
            win: HWND(win as _),
            windows,
            flat: Some(flat),
            scene: Scene { sight: Rc::new(RefCell::new(Sight { nothing: gfx.nothing()?, picture: None, brushes: vec![] })), ground, size: small, clear, split },
            views: vec![],
        })
    }

    pub fn scene(&self) -> Scene {
        self.scene.clone()
    }

    pub fn blank(&self) -> bool {
        !self.views.is_empty() && self.scene.sight.borrow().picture.is_none() && self.flat.as_ref().is_some_and(|f| f.next.is_none())
    }
    pub fn covers(&self, need: Rect) -> bool {
        self.views.is_empty() || self.flat.as_ref().is_none_or(|f| f.last.is_some_and(|l| within(need, l)))
    }
    pub fn look(&mut self, again: bool, need: Rect, moving: bool) -> bool {
        let again = again && !self.views.is_empty();
        match self.flat.as_mut().map(|f| f.look(&self.gfx, &self.windows, &self.scene.sight, again.then(|| next(f.last, need, moving)))) {
            Some(Ok(waits)) => waits,
            Some(Err(_)) => self.direct().is_err(),
            None => false,
        }
    }
    fn direct(&mut self) -> Result<()> {
        let Some(flat) = self.flat.take() else { return Ok(()) };
        flat.stage.Children()?.RemoveAll()?;
        self.windows.SetScale(Vector3 { X: 1.0 / SHRINK, Y: 1.0 / SHRINK, Z: 1.0 })?;
        self.windows.SetOffset(Vector3::default())?;
        let c = &self.gfx.compositor;
        let (whole, live) = (c.CreateContainerVisual()?, c.CreateVisualSurface()?);
        whole.SetSize(self.scene.size)?;
        whole.Children()?.InsertAtTop(&self.windows)?;
        live.SetSourceVisual(&whole)?;
        live.SetSourceSize(self.scene.size)?;
        self.scene.sight.borrow_mut().change(Some(Picture { surface: live.cast()?, scale: 1.0, from: (0.0, 0.0) }))
    }

    pub fn show(&mut self, list: &[(isize, Rect)]) -> bool {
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
        if let Some(f) = self.flat.as_mut().filter(|_| self.views.is_empty()) {
            (f.next, f.last) = (None, None);
            let _ = self.scene.sight.borrow_mut().change(None);
        }
        if !old.is_empty() || self.views.iter().map(|v| v.source).ne(order) {
            let _ = self.stack();
        }
        true
    }

    fn stack(&self) -> Result<()> {
        let kids = self.windows.Children()?;
        kids.RemoveAll()?;
        self.views.iter().try_for_each(|v| kids.InsertAtTop(&v.live.visual))
    }

    fn open(&self, source: isize, at: Rect) -> Result<View> {
        let live = Live::new(&self.gfx, self.win, source, at.w as i32, at.h as i32)?;
        live.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        Ok(View { source, at, live })
    }
}

impl Flat {
    fn look(&mut self, gfx: &Gfx, windows: &ContainerVisual, sight: &RefCell<Sight>, area: Option<Rect>) -> Result<bool> {
        if let Some((op, seen)) = &self.next {
            match op.Status()? {
                AsyncStatus::Started => return Ok(true),
                AsyncStatus::Completed => sight.borrow_mut().change(Some(Picture { surface: op.GetResults()?, scale: 1.0 / (SHRINK * DETAIL), from: (seen.x, seen.y) }))?,
                _ => return Err(op.ErrorCode()?.into()),
            }
            self.next = None;
        }
        if let Some(area) = area {
            let size = pixels(area);
            self.stage.SetSize(Vector2 { X: size.Width as f32, Y: size.Height as f32 })?;
            windows.SetOffset(Vector3 { X: -area.x * DETAIL, Y: -area.y * DETAIL, Z: 0.0 })?;
            self.next = Some((gfx.capture(&self.stage, size)?, area));
            self.last = Some(area);
            PICTURES.fetch_add(1, Ordering::Relaxed);
        }
        Ok(area.is_some())
    }
}

impl View {
    fn go(&mut self, at: Rect) -> Result<()> {
        let was = std::mem::replace(&mut self.at, at);
        if (was.w, was.h) != (at.w, at.h) {
            self.live.resize(at.w as i32, at.h as i32)?;
        }
        self.live.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.windows.Children().and_then(|k| k.RemoveAll());
    }
}

#[cfg(test)]
mod tests {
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
        use windows::Win32::System::WinRT::*;
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options) }.unwrap();
        let gfx = Gfx::new().unwrap();
        let c = &gfx.compositor;
        let size = (1280.0, 720.0);
        let mut d = Desktop::new(&gfx, 0, size, None, rgb(0x000000), true).unwrap();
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
            .patch(c, 20.0, 1.0, |e| {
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
        let mut seen = |area: Rect, brush: &CompositionEffectBrush| {
            let flat = d.flat.as_mut().unwrap();
            flat.look(&gfx, &d.windows, &d.scene.sight, Some(area)).unwrap();
            until(&flat.next.as_ref().unwrap().0);
            assert!(!flat.look(&gfx, &d.windows, &d.scene.sight, None).unwrap());
            sprite.SetBrush(brush).unwrap();
            let picture = until(&gfx.capture(&stage, SizeInt32 { Width: w, Height: h }).unwrap());
            gfx.read(&picture, w as u32, h as u32).unwrap()
        };
        for brush in [&patch.clear, &patch.split] {
            let whole = seen(rect(0.0, 0.0, size.0, size.1), brush);
            assert!(whole.iter().any(|b| *b > 100) && whole.chunks(4).any(|p| p != &whole[..4]));
            let part = seen(tiled(glass.inset(-60.0, -60.0), size), brush);
            let most = whole.iter().zip(&part).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most <= Some(2), "{most:?}");
        }
    }
    #[test]
    fn no_fringe_means_no_split() {
        assert!(SPLIT.iter().all(|p| p.scale(0.0) == 1.0));
        assert_eq!(SPLIT.each_ref().map(|p| p.scale(1.0)), [1.0 + SPREAD, 1.0 - SPREAD]);
        assert_eq!(CLEAR[0].scale(2.0), 1.0);
    }
}
