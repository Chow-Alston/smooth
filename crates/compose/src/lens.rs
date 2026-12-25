use crate::desktop::{Patch, Seen, SHRINK, STEP};
use crate::effect::Effect;
use crate::glass::Amount;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const EDGES: [f32; 15] = [0.0, 1.2, 2.4, 3.8, 5.4, 7.2, 9.4, 12.0, 15.0, 18.5, 22.5, 27.0, 32.0, 37.5, 44.0];
const BAND: f32 = 44.0;
const BEND: f32 = 52.0;
const FOLD: f32 = 6.5;
const SPLIT: f32 = 6.5;
const CRISP: usize = 7;
const WHOLE: Vector2 = Vector2 { X: 1.0, Y: 1.0 };
const COARSE: usize = 2;
const FINE: f32 = 0.6;
const SOFTEN: f32 = 4.5;
const SHARPEST: f32 = 0.15;
const SPARE: f32 = 9.0;
const SHARE: f32 = 0.38;
const MOST: f32 = 0.49;
pub(crate) const SWELL: f32 = 2.0;
fn bend(depth: f32) -> f32 {
    let u = (1.0 - depth / BAND).max(0.0);
    let f = (depth / FOLD).min(1.0);
    BEND * u * u * (0.2 + 0.8 * f * f * (3.0 - 2.0 * f))
}

pub(crate) fn reach(unit: f32, amount: f32) -> f32 {
    BEND * SWELL * unit * amount
}

pub(crate) struct Refraction {
    pub visual: ContainerVisual,
    _thick: CompositionPropertySet,
    _seen: Seen,
}

struct Ring<'a> {
    c: &'a Compositor,
    shape: &'a CompositionPropertySet,
    thick: CompositionPropertySet,
    amount: Amount,
}

impl Ring<'_> {
    fn expr(&self, e: impl Into<String>) -> Result<ExpressionAnimation> {
        let x = self.c.CreateExpressionAnimationWithExpression(&HSTRING::from(e.into()))?;
        x.SetReferenceParameter(h!("g"), self.shape)?;
        x.SetReferenceParameter(h!("b"), &self.thick)?;
        Ok(x)
    }
    fn clip(&self, from: f32) -> Result<RectangleClip> {
        let clip = self.c.CreateRectangleClip()?;
        let inset = format!("{from} * b.t");
        for (name, e) in [(h!("Left"), inset.clone()), (h!("Top"), inset.clone()), (h!("Right"), format!("g.w - {inset}")), (h!("Bottom"), format!("g.h - {inset}"))] {
            clip.StartAnimation(name, &self.expr(e)?)?;
        }
        let round = self.expr(format!("Max(b.r - {inset}, 0)"))?;
        for corner in ["TopLeft", "TopRight", "BottomLeft", "BottomRight"] {
            for axis in ["X", "Y"] {
                clip.StartAnimation(&HSTRING::from(format!("{corner}Radius{axis}")), &round)?;
            }
        }
        Ok(clip)
    }
    fn cut(&self, i: usize, patch: &Patch) -> Result<ContainerVisual> {
        let from = EDGES[i];
        let middle = EDGES.get(i + 1).map_or(BAND, |to| (from + to) / 2.0);
        let (ring, seen) = (self.c.CreateContainerVisual()?, self.c.CreateSpriteVisual()?);
        ring.SetRelativeSizeAdjustment(WHOLE)?;
        seen.SetRelativeSizeAdjustment(WHOLE)?;
        seen.SetBrush(if middle < SPLIT { &patch.split } else { &patch.clear })?;
        let f = format!("(b.half - {middle} * b.deep) / (b.half - {} * b.deep)", middle - self.amount.bend * bend(middle));
        seen.StartAnimation(h!("Scale.XY"), &self.expr(format!("Vector2({SHRINK}, {SHRINK}) * {f}"))?)?;
        seen.StartAnimation(h!("Offset.XY"), &self.expr(format!("b.half + b.from * {f}"))?)?;
        ring.Children()?.InsertAtTop(&seen)?;
        if !i.is_multiple_of(COARSE) && i != CRISP {
            ring.StartAnimation(h!("Opacity"), &self.expr(format!("b.t < {FINE} ? 0 : 1"))?)?;
        }
        if i > 0 {
            ring.SetClip(&self.clip(from)?)?;
        }
        Ok(ring)
    }
    fn soft(&self, rings: &ContainerVisual, unit: f32) -> Result<SpriteVisual> {
        let soft = self.amount.blur.max(SHARPEST);
        let (c, spare) = (self.c, SPARE * unit * soft);
        rings.SetScale(Vector3 { X: 1.0 / SHRINK, Y: 1.0 / SHRINK, Z: 1.0 })?;
        rings.SetOffset(Vector3 { X: spare / SHRINK, Y: spare / SHRINK, Z: 0.0 })?;
        let room = c.CreateContainerVisual()?;
        room.Children()?.InsertAtTop(rings)?;
        let size = self.expr(format!("Vector2(Ceil((g.w + {0}) / {SHRINK} / {STEP}) * {STEP}, Ceil((g.h + {0}) / {SHRINK} / {STEP}) * {STEP})", spare * 2.0))?;
        room.StartAnimation(h!("Size"), &size)?;
        let bent = c.CreateVisualSurface()?;
        bent.SetSourceVisual(&room)?;
        bent.StartAnimation(h!("SourceSize"), &size)?;
        let source = c.CreateSurfaceBrushWithSurface(&bent)?;
        source.SetStretch(CompositionStretch::Fill)?;
        let blur = Effect::blur(CompositionEffectSourceParameter::Create(h!("bent"))?.cast()?, SOFTEN * unit * soft / SHRINK);
        let brush = c.CreateEffectFactory(&blur)?.CreateBrush()?;
        brush.SetSourceParameter(h!("bent"), &source)?;
        let sheet = c.CreateSpriteVisual()?;
        sheet.SetBrush(&brush)?;
        sheet.SetScale(Vector3 { X: SHRINK, Y: SHRINK, Z: 1.0 })?;
        sheet.SetOffset(Vector3 { X: -spare, Y: -spare, Z: 0.0 })?;
        sheet.StartAnimation(h!("Size"), &size)?;
        Ok(sheet)
    }
}

impl Refraction {
    pub fn new(c: &Compositor, shape: &CompositionPropertySet, patch: Patch, unit: f32, amount: Amount) -> Result<Refraction> {
        let r = Ring { c, shape, thick: c.CreatePropertySet()?, amount };
        r.thick.InsertScalar(h!("t"), 1.0)?;
        r.thick.InsertScalar(h!("r"), 0.0)?;
        for name in [h!("half"), h!("deep"), h!("from")] {
            r.thick.InsertVector2(name, Vector2::default())?;
        }
        let [x, y] = &patch.origin;
        let thick = format!("Min(Min({unit}, Min(g.w, g.h) * {}) * g.k, Min(g.w, g.h) * {})", SHARE / BAND, MOST / BAND);
        let from = format!("Vector2({SHRINK} * {x} - g.px + g.w * (g.ax - 0.5), {SHRINK} * {y} - g.py + g.h * (g.ay - 0.5))");
        for (name, e) in [(h!("t"), thick.as_str()), (h!("r"), "Min(g.r, g.h / 2)"), (h!("half"), "Vector2(g.w / 2, g.h / 2)"), (h!("deep"), "Vector2(b.t, b.t)"), (h!("from"), &from)] {
            r.thick.StartAnimation(name, &r.expr(e)?)?;
        }

        let [w, h] = &patch.size;
        let size = r.expr(format!("Vector2({w}, {h})"))?;
        let (edge, deep) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        for rings in [&edge, &deep] {
            rings.StartAnimation(h!("Size"), &size)?;
        }
        for i in 0..EDGES.len() {
            (if i < CRISP { &edge } else { &deep }).Children()?.InsertAtTop(&r.cut(i, &patch)?)?;
        }
        let visual = c.CreateContainerVisual()?;
        visual.StartAnimation(h!("Offset"), &r.expr("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)")?)?;
        visual.Children()?.InsertAtTop(&edge)?;
        visual.Children()?.InsertAtTop(&r.soft(&deep, unit)?)?;
        Ok(Refraction { visual, _thick: r.thick, _seen: patch.seen })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_bend_ends_where_the_middle_begins() {
        assert_eq!(bend(BAND), 0.0);
        assert!(EDGES.windows(2).all(|e| e[0] < e[1]));
        let most = (0..440).map(|i| bend(i as f32 / 10.0)).fold(0.0, f32::max);
        assert!(bend(0.0) < most * 0.5 && most < BEND);
        assert!(reach(1.0, 1.0) > most * SWELL);
    }
    #[test]
    fn the_strongest_edge_stays_within_reach() {
        const STEPS: usize = 440;
        const STRONGEST: f32 = 2.0;
        for amount in [0.0, 0.5, 1.0, 1.5, STRONGEST] {
            let from = |i: usize| {
                let depth = BAND * i as f32 / STEPS as f32;
                (depth, depth - amount * bend(depth))
            };
            assert_eq!(from(STEPS), (BAND, BAND));
            for (depth, seen) in (0..=STEPS).map(from) {
                assert!(seen <= depth && seen * SWELL >= -reach(1.0, amount));
                let half = BAND / MOST / 2.0;
                let shrunk = (half - depth) / (half - seen);
                assert!(shrunk > 0.0 && shrunk <= 1.0);
            }
            let inner = STEPS / 4..STEPS;
            assert!(inner.map(|i| from(i + 1).1 - from(i).1).all(|d| d > 0.0));
        }
    }
}
