//! Additional OLE Automation conversions omitted by standalone Bindgen.

use crate::{
    Win32::System::Variant::{
        VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR, VT_I4, VariantClear,
    },
    core::BSTR,
};
use std::mem::ManuallyDrop;

impl VARIANT {
    fn from_value(vt: VARENUM, value: VARIANT_0_0_0) -> Self {
        Self {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt,
                    Anonymous: value,
                    ..Default::default()
                }),
            },
        }
    }
}

impl From<i32> for VARIANT {
    fn from(value: i32) -> Self {
        Self::from_value(VT_I4, VARIANT_0_0_0 { lVal: value })
    }
}

impl From<&str> for VARIANT {
    fn from(value: &str) -> Self {
        Self::from_value(
            VT_BSTR,
            VARIANT_0_0_0 {
                bstrVal: ManuallyDrop::new(BSTR::from(value)),
            },
        )
    }
}

impl Drop for VARIANT {
    fn drop(&mut self) {
        // OLE owns the contained value, including allocated BSTRs.
        unsafe { _ = VariantClear(self) };
    }
}

impl From<bool> for crate::Win32::Foundation::VARIANT_BOOL {
    fn from(value: bool) -> Self {
        Self(if value { -1 } else { 0 })
    }
}
