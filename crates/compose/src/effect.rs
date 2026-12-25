//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;

const NAME: &str = "fx";
const WEIGHT: &str = "Weight";
pub const MIXED: &HSTRING = h!("fx.Weight");

pub enum Value {
    F32(f32),
    U32(u32),
    Bool(bool),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
}

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Saturation, values: vec![Value::F32(amount)], sources: vec![source] }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source] }.into()
    }
    pub fn tone(source: IGraphicsEffectSource, (amplitude, exponent, offset): (f32, f32, f32)) -> IGraphicsEffect {
        let colour = || [Value::F32(amplitude), Value::F32(exponent), Value::F32(offset), Value::Bool(false)];
        let alpha = [Value::F32(1.0), Value::F32(1.0), Value::F32(0.0), Value::Bool(true)];
        let values = colour().into_iter().chain(colour()).chain(colour()).chain(alpha).chain([Value::Bool(true)]).collect();
        Effect { id: CLSID_D2D1GammaTransfer, values, sources: vec![source] }.into()
    }
    pub fn mix(from: IGraphicsEffectSource, to: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1CrossFade, values: vec![Value::F32(0.0)], sources: vec![from, to] }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(if self.id == CLSID_D2D1CrossFade { NAME.into() } else { HSTRING::new() })
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        let known = self.id == CLSID_D2D1CrossFade && unsafe { name.to_string() }.is_ok_and(|n| n == WEIGHT);
        if !known || index.is_null() || mapping.is_null() {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            Some(Value::Bool(v)) => PropertyValue::CreateBoolean(*v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::UI::Composition::CompositionEffectSourceParameter;
    #[test]
    fn a_chain_has_no_name_twice() {
        let source = || CompositionEffectSourceParameter::Create(h!("s")).unwrap().cast::<IGraphicsEffectSource>().unwrap();
        let soft = Effect::blur(source(), 2.0);
        let rich = Effect::saturation(soft.cast().unwrap(), 1.5);
        let toned = Effect::tone(rich.cast().unwrap(), (1.0, 1.0, 0.0));
        for e in [&soft, &rich, &toned] {
            assert!(e.Name().unwrap().is_empty());
        }
        assert_eq!(Effect::mix(source(), source()).Name().unwrap(), NAME);
    }
}
