use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::thumbs::Live;
use smooth_shapes::color::{boost, tone, Color};
use smooth_shapes::Rect;
use std::rc::Rc;
use windows::core::*;
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Win32::Foundation::HWND;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub(crate) const SHRINK: f32 = 3.0;
pub(crate) const STEP: f32 = 24.0;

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

#[derive(Clone)]
pub struct Scene {
    windows: ContainerVisual,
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
}

struct Part {
    windows: &'static HSTRING,
    ground: &'static HSTRING,
    share: [f32; 3],
    scale: f32,
}

const SPREAD: f32 = 0.016;
const CLEAR: [Part; 1] = [Part { windows: h!("windows"), ground: h!("ground"), share: [1.0, 1.0, 1.0], scale: 1.0 }];
const SPLIT: [Part; 2] = [
    Part { windows: h!("warm"), ground: h!("warmground"), share: [1.0, 0.5, 0.0], scale: 1.0 + SPREAD },
    Part { windows: h!("cold"), ground: h!("coldground"), share: [0.0, 0.5, 1.0], scale: 1.0 - SPREAD },
];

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
    pub fn patch(&self, c: &Compositor, reach: f32, shape: impl Fn(&HSTRING) -> Result<ExpressionAnimation>) -> Result<Patch> {
        let margin = (reach / SHRINK).ceil() + 1.0;
        let sides = [("px", "w", "ax", self.size.X), ("py", "h", "ay", self.size.Y)];
        let near = |i: usize| format!("(g.{} - g.{} * g.{})", sides[i].0, sides[i].1, sides[i].2);
        let origin = [0, 1].map(|i| format!("(Floor({} / {SHRINK}) - {margin})", near(i)));
        let whole = sides.map(|(_, side, ..)| format!("(Ceil(g.{side} / {SHRINK} / {STEP}) * {STEP} + {})", margin * 2.0 + 1.0));
        let first = [0, 1].map(|i| format!("Clamp({}, 0, {})", origin[i], sides[i].3 - 2.0));
        let end = [0, 1].map(|i| format!("Clamp({} + {}, 2, {})", origin[i], whole[i], sides[i].3));
        let [x, y] = &first;

        let live = c.CreateVisualSurface()?;
        live.SetSourceVisual(&self.windows)?;
        live.StartAnimation(h!("SourceOffset"), &shape(&HSTRING::from(format!("Vector2({x}, {y})")))?)?;
        live.StartAnimation(h!("SourceSize"), &shape(&HSTRING::from(format!("Vector2({} - {x}, {} - {y})", end[0], end[1])))?)?;

        let seen = |surface: &ICompositionSurface, size: Vector2, from: &[String; 2], scale: f32| -> Result<CompositionSurfaceBrush> {
            let b = c.CreateSurfaceBrushWithSurface(surface)?;
            b.SetStretch(CompositionStretch::None)?;
            b.SetHorizontalAlignmentRatio(0.0)?;
            b.SetVerticalAlignmentRatio(0.0)?;
            b.SetScale(Vector2 { X: size.X * scale, Y: size.Y * scale })?;
            let at = [0, 1].map(|i| format!("({} - {}) * {scale} + (({} + g.{} / 2) / {SHRINK} - {}) * {}", from[i], origin[i], near(i), sides[i].1, origin[i], 1.0 - scale));
            b.StartAnimation(h!("Offset"), &shape(&HSTRING::from(format!("Vector2({}, {})", at[0], at[1])))?)?;
            Ok(b)
        };
        let live = live.cast()?;
        let zero = ["0".to_string(), "0".to_string()];
        let brush = |factory: &CompositionEffectFactory, parts: &[Part]| -> Result<CompositionEffectBrush> {
            let b = factory.CreateBrush()?;
            for p in parts {
                b.SetSourceParameter(p.windows, &seen(&live, Vector2 { X: 1.0, Y: 1.0 }, &first, p.scale)?)?;
                if let Some(g) = &self.ground {
                    b.SetSourceParameter(p.ground, &seen(&g.surface, g.scale, &zero, p.scale)?)?;
                }
            }
            Ok(b)
        };
        Ok(Patch { clear: brush(&self.clear, &CLEAR)?, split: brush(&self.split, &SPLIT)?, origin, size: whole })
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
        Ok(Desktop { gfx: gfx.clone(), win: HWND(win as _), windows, scene: Scene { windows: stage, ground, size: small, clear, split }, views: vec![] })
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
