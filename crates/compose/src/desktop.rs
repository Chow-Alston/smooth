use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::glass::ui_color;
use crate::thumbs::{shared, whole};
use smooth_shapes::color::{tone, Color, VIVID};
use smooth_shapes::Rect;
use std::rc::Rc;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Win32::Foundation::{E_NOINTERFACE, HWND};
use windows::Win32::Graphics::Dwm::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub(crate) const SHRINK: f32 = 3.0;
const MARGIN: f32 = 8.0;
const SOFTEN: f32 = 2.5;

struct View {
    source: isize,
    at: Rect,
    id: isize,
    visual: Visual,
}

#[derive(Clone)]
pub struct Scene {
    windows: ContainerVisual,
    ground: CompositionBrush,
    size: Vector2,
    tone: CompositionEffectFactory,
}

pub struct Patch {
    pub surface: CompositionVisualSurface,
    pub origin: [String; 2],
}

impl Scene {
    pub fn patch(&self, c: &Compositor, shape: impl Fn(&HSTRING) -> Result<ExpressionAnimation>) -> Result<Patch> {
        let origin = [("px", "w", "ax"), ("py", "h", "ay")].map(|(at, side, rest)| format!("(Floor((g.{at} - g.{side} * g.{rest}) / {SHRINK}) - {MARGIN})"));
        let [x, y] = &origin;
        let place = shape(&HSTRING::from(format!("Vector2({x}, {y})")))?;
        let size = shape(&HSTRING::from(format!("Vector2(Ceil(g.w / {SHRINK}) + {0}, Ceil(g.h / {SHRINK}) + {0})", MARGIN * 2.0 + 1.0)))?;

        let live = c.CreateVisualSurface()?;
        live.SetSourceVisual(&self.windows)?;
        live.StartAnimation(h!("SourceOffset"), &place)?;
        live.StartAnimation(h!("SourceSize"), &size)?;
        let live = c.CreateSurfaceBrushWithSurface(&live)?;
        live.SetStretch(CompositionStretch::Fill)?;
        let toned = self.tone.CreateBrush()?;
        toned.SetSourceParameter(h!("windows"), &live)?;

        let all = c.CreateContainerVisual()?;
        let (ground, windows) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        ground.SetSize(self.size)?;
        ground.SetBrush(&self.ground)?;
        ground.StartAnimation(h!("Offset"), &shape(&HSTRING::from(format!("Vector3(-{x}, -{y}, 0)")))?)?;
        windows.StartAnimation(h!("Size"), &size)?;
        windows.SetBrush(&toned)?;
        all.StartAnimation(h!("Size"), &size)?;
        all.Children()?.InsertAtTop(&ground)?;
        all.Children()?.InsertAtTop(&windows)?;
        let surface = c.CreateVisualSurface()?;
        surface.SetSourceVisual(&all)?;
        surface.StartAnimation(h!("SourceSize"), &size)?;
        Ok(Patch { surface, origin })
    }
}

pub struct Desktop {
    gfx: Rc<Gfx>,
    win: HWND,
    windows: ContainerVisual,
    scene: Scene,
    views: Vec<View>,
}

impl Desktop {
    pub fn new(gfx: &Rc<Gfx>, win: isize, size: (f32, f32), wall: Option<&CompositionBrush>, plain: Color, dark: bool) -> Result<Desktop> {
        let c = &gfx.compositor;
        let small = Vector2 { X: (size.0 / SHRINK).ceil(), Y: (size.1 / SHRINK).ceil() };
        let stage = c.CreateContainerVisual()?;
        stage.SetSize(small)?;
        let windows = c.CreateContainerVisual()?;
        windows.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        windows.SetScale(Vector3 { X: 1.0 / SHRINK, Y: 1.0 / SHRINK, Z: 1.0 })?;
        stage.Children()?.InsertAtTop(&windows)?;

        let source = CompositionEffectSourceParameter::Create(h!("windows"))?;
        let soft = Effect::blur(source.cast::<IGraphicsEffectSource>()?, SOFTEN);
        let rich = Effect::saturation(soft.cast()?, VIVID);
        let tone = c.CreateEffectFactory(&Effect::tone(rich.cast()?, tone(dark)))?;
        let ground = match wall {
            Some(w) => w.clone(),
            None => c.CreateColorBrushWithColor(ui_color(plain))?.cast()?,
        };
        Ok(Desktop { gfx: gfx.clone(), win: HWND(win as _), windows, scene: Scene { windows: stage, ground, size: small, tone }, views: vec![] })
    }

    pub fn scene(&self) -> Scene {
        self.scene.clone()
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
        let gone = !old.is_empty();
        for v in old {
            v.close();
        }
        if gone || self.views.iter().map(|v| v.source).ne(order) {
            let _ = self.stack();
        }
        true
    }

    fn stack(&self) -> Result<()> {
        let kids = self.windows.Children()?;
        kids.RemoveAll()?;
        self.views.iter().try_for_each(|v| kids.InsertAtTop(&v.visual))
    }

    fn open(&self, source: isize, at: Rect) -> Result<View> {
        let (Some(make), Some(device)) = (shared(), self.gfx.device()) else { return Err(E_NOINTERFACE.into()) };
        let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
        unsafe {
            make(self.win, HWND(source as _), 2, &whole(at.w as i32, at.h as i32), device.as_raw(), &mut v, &mut id).ok()?;
            if v.is_null() {
                return Err(E_NOINTERFACE.into());
            }
            let placed = IUnknown::from_raw(v).cast::<Visual>().and_then(|visual| {
                visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
                Ok(View { source, at, id, visual })
            });
            if placed.is_err() {
                let _ = DwmUnregisterThumbnail(id);
            }
            placed
        }
    }
}

impl View {
    fn go(&mut self, at: Rect) -> Result<()> {
        let was = std::mem::replace(&mut self.at, at);
        if (was.w, was.h) != (at.w, at.h) {
            unsafe { DwmUpdateThumbnailProperties(self.id, &whole(at.w as i32, at.h as i32))? };
        }
        self.visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })
    }
    fn close(self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.windows.Children().and_then(|k| k.RemoveAll());
        for v in std::mem::take(&mut self.views) {
            v.close();
        }
    }
}
