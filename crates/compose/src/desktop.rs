use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::thumbs::Live;
use smooth_shapes::color::{boost, tone, Color};
use smooth_shapes::Rect;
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
use windows_numerics::{Vector2, Vector3};

pub(crate) const SHRINK: f32 = 3.0;
pub(crate) const STEP: f32 = 24.0;
const DETAIL: f32 = 0.5;

static PICTURES: AtomicU64 = AtomicU64::new(0);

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

struct Sight {
    nothing: ICompositionSurface,
    picture: Option<(ICompositionSurface, f32)>,
    brushes: Vec<(CompositionSurfaceBrush, f32)>,
}

impl Sight {
    fn put(&self, (brush, scale): &(CompositionSurfaceBrush, f32)) -> Result<()> {
        let Some((picture, own)) = &self.picture else { return brush.SetSurface(&self.nothing) };
        brush.SetScale(Vector2 { X: own * scale, Y: own * scale })?;
        brush.SetSurface(picture)
    }
    fn change(&mut self, picture: Option<(ICompositionSurface, f32)>) -> Result<()> {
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
    size: SizeInt32,
    next: Option<IAsyncOperation<ICompositionSurface>>,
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
        let flat = Flat { stage: c.CreateContainerVisual()?, size: SizeInt32 { Width: (size.0 * DETAIL) as i32, Height: (size.1 * DETAIL) as i32 }, next: None };
        flat.stage.SetSize(Vector2 { X: flat.size.Width as f32, Y: flat.size.Height as f32 })?;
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
    pub fn look(&mut self, again: bool) -> bool {
        let again = again && !self.views.is_empty();
        match self.flat.as_mut().map(|f| f.look(&self.gfx, &self.scene.sight, again)) {
            Some(Ok(waits)) => waits,
            Some(Err(_)) => self.direct().is_err(),
            None => false,
        }
    }
    fn direct(&mut self) -> Result<()> {
        let Some(flat) = self.flat.take() else { return Ok(()) };
        flat.stage.Children()?.RemoveAll()?;
        self.windows.SetScale(Vector3 { X: 1.0 / SHRINK, Y: 1.0 / SHRINK, Z: 1.0 })?;
        let c = &self.gfx.compositor;
        let (whole, live) = (c.CreateContainerVisual()?, c.CreateVisualSurface()?);
        whole.SetSize(self.scene.size)?;
        whole.Children()?.InsertAtTop(&self.windows)?;
        live.SetSourceVisual(&whole)?;
        live.SetSourceSize(self.scene.size)?;
        self.scene.sight.borrow_mut().change(Some((live.cast()?, 1.0)))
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
            f.next = None;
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
    fn look(&mut self, gfx: &Gfx, sight: &RefCell<Sight>, again: bool) -> Result<bool> {
        if let Some(op) = &self.next {
            match op.Status()? {
                AsyncStatus::Started => return Ok(true),
                AsyncStatus::Completed => sight.borrow_mut().change(Some((op.GetResults()?, 1.0 / (SHRINK * DETAIL))))?,
                _ => return Err(op.ErrorCode()?.into()),
            }
            self.next = None;
        }
        if again {
            self.next = Some(gfx.capture(&self.stage, self.size)?);
            PICTURES.fetch_add(1, Ordering::Relaxed);
        }
        Ok(again)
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
    #[test]
    fn no_fringe_means_no_split() {
        assert!(SPLIT.iter().all(|p| p.scale(0.0) == 1.0));
        assert_eq!(SPLIT.each_ref().map(|p| p.scale(1.0)), [1.0 + SPREAD, 1.0 - SPREAD]);
        assert_eq!(CLEAR[0].scale(2.0), 1.0);
    }
}
