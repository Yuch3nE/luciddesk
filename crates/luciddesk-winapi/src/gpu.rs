//! DXGI discovery shared by rendering and the system monitor.
use crate::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
    IDXGIAdapter1, IDXGIFactory1,
};

pub struct Adapter {
    pub native: IDXGIAdapter1,
    pub desc: DXGI_ADAPTER_DESC1,
    pub physical_id: Option<String>,
}

#[must_use]
pub fn name(desc: &DXGI_ADAPTER_DESC1) -> String {
    let raw = desc
        .Description
        .split(|&c| c == 0)
        .next()
        .unwrap_or_default();
    String::from_utf16_lossy(raw).trim().to_owned()
}

#[must_use]
pub fn is_software(desc: &DXGI_ADAPTER_DESC1) -> bool {
    desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0
}

/// List hardware adapters without initializing a Direct3D device.
///
/// # Errors
/// Returns the DXGI error if the factory cannot be created or enumeration fails.
pub fn hardware_adapters() -> crate::core::Result<Vec<Adapter>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut result = Vec::new();
    for index in 0.. {
        let native = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => return Err(error),
        };
        let Ok(desc) = (unsafe { native.GetDesc1() }) else {
            continue;
        };
        if !is_software(&desc) {
            result.push(Adapter {
                native,
                physical_id: physical_id(desc.AdapterLuid),
                desc,
            });
        }
    }
    Ok(result)
}

// Query the PnP instance, rather than grouping by model name: two identical
// physical cards must remain separate while virtual aliases of one card merge.
fn physical_id(luid: crate::Win32::Foundation::LUID) -> Option<String> {
    use crate::Wdk::Graphics::Direct3D::{
        D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_PNP_KEY_HARDWARE,
        D3DKMT_QUERY_PHYSICAL_ADAPTER_PNP_KEY, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter,
        D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, KMTQAITYPE_PHYSICALADAPTERPNPKEY,
    };
    struct Handle(u32);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 });
            }
        }
    }
    let mut opened = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: luid,
        ..Default::default()
    };
    if unsafe { D3DKMTOpenAdapterFromLuid(&raw mut opened) }.0 < 0 {
        return None;
    }
    let handle = Handle(opened.hAdapter);
    let mut buffer = [0_u16; 2048];
    let mut count = 2048_u32;
    let mut key = D3DKMT_QUERY_PHYSICAL_ADAPTER_PNP_KEY {
        PhysicalAdapterIndex: 0,
        PnPKeyType: D3DKMT_PNP_KEY_HARDWARE,
        pDest: crate::core::PWSTR(buffer.as_mut_ptr()),
        pCchDest: &raw mut count,
    };
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle.0,
        Type: KMTQAITYPE_PHYSICALADAPTERPNPKEY,
        pPrivateDriverData: (&raw mut key).cast(),
        PrivateDriverDataSize: u32::try_from(size_of_val(&key)).ok()?,
    };
    if unsafe { D3DKMTQueryAdapterInfo(&raw mut query) }.0 < 0 {
        return None;
    }
    let length = buffer.iter().position(|c| *c == 0)?;
    pnp_id(&String::from_utf16_lossy(&buffer[..length]))
}
fn pnp_id(path: &str) -> Option<String> {
    let path = path.to_ascii_lowercase();
    let (_, instance) = path.split_once("\\enum\\")?;
    let instance = instance
        .strip_suffix("\\device parameters")
        .unwrap_or(instance);
    (!instance.is_empty()).then(|| format!("pnp:{instance}"))
}

#[cfg(test)]
mod tests {
    use super::pnp_id;

    #[test]
    fn physical_identity_survives_control_set_changes_and_keeps_identical_cards_separate() {
        let a = pnp_id(r"\REGISTRY\MACHINE\SYSTEM\ControlSet001\Enum\PCI\VEN_10DE&DEV_2702\CARD1\Device Parameters").unwrap();
        assert_eq!(
            Some(a.clone()),
            pnp_id(
                r"\registry\machine\system\controlset002\enum\pci\ven_10de&dev_2702\card1\device parameters"
            )
        );
        assert_ne!(
            Some(a.clone()),
            pnp_id(
                r"\REGISTRY\MACHINE\SYSTEM\ControlSet001\Enum\PCI\VEN_10DE&DEV_2702\CARD2\Device Parameters"
            )
        );
        assert_eq!(pnp_id(""), None);
    }
}
