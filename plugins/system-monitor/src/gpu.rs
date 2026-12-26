//! Adapter identity and aggregation shared by native performance counters.
use super::sampling::Device;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Debug)]
pub(super) struct Adapter {
    pub device: Device,
    pub instances: Vec<String>,
}
static ALIASES: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(super) fn aliases() -> HashMap<String, String> {
    ALIASES.lock().unwrap().clone()
}
pub(super) fn set_aliases(aliases: HashMap<String, String>) {
    *ALIASES.lock().unwrap() = aliases;
}
pub(super) fn resolve(id: &str) -> String {
    ALIASES
        .lock()
        .unwrap()
        .get(&id.to_ascii_lowercase())
        .cloned()
        .unwrap_or_else(|| id.to_owned())
}

pub(super) fn adapters() -> Vec<Adapter> {
    let mut result = Vec::<Adapter>::new();
    let mut aliases = HashMap::new();
    for adapter in windows::gpu::hardware_adapters().unwrap_or_default() {
        let desc = &adapter.desc;
        let instance = format!(
            "luid_0x{:08x}_0x{:08x}_phys_0",
            desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
        );
        let id = adapter.physical_id.unwrap_or_else(|| instance.clone());
        aliases.insert(instance.clone(), id.clone());
        if let Some(existing) = result.iter_mut().find(|a| a.device.id == id) {
            if !existing.instances.contains(&instance) {
                existing.instances.push(instance);
            }
            continue;
        }
        result.push(Adapter {
            instances: vec![instance],
            device: Device {
                id,
                name: windows::gpu::name(desc),
                total: desc.DedicatedVideoMemory as u64,
                rate: None,
                used: None,
                usage: None,
            },
        });
    }
    set_aliases(aliases);
    result
}

pub(super) fn engine_usage(adapter: &str, values: &[(String, f64)]) -> Option<f64> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, value) in values {
        let Some(start) = name.find("luid_").or_else(|| name.find("LUID_")) else {
            continue;
        };
        let Some(identity) = name.get(start..start + adapter.len()) else {
            continue;
        };
        if !identity.eq_ignore_ascii_case(adapter) {
            continue;
        }
        let suffix = &name[start + adapter.len()..];
        if !suffix
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("_eng_"))
        {
            continue;
        }
        let engine = &suffix[5..];
        // Sum process contributions per engine and select the busiest engine.
        // Compare the LUID without allocating a lowercase copy of every counter row.
        *engines.entry(engine).or_default() += value;
    }
    engines
        .values()
        .copied()
        .reduce(f64::max)
        .map(|v| v.clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_counter_luid_matching_ignores_hex_letter_case() {
        let id = "luid_0x00000000_0x00015f88_phys_0";
        assert_eq!(
            engine_usage(
                id,
                &[(
                    "pid_42_luid_0x00000000_0x00015F88_phys_0_eng_0_engtype_3D".into(),
                    17.0
                )]
            ),
            Some(17.0)
        );
    }
    #[test]
    fn counter_aliases_resolve_to_the_same_physical_adapter() {
        let a = String::from("pnp:example");
        set_aliases(HashMap::from([
            ("luid_old".into(), a.clone()),
            ("luid_new".into(), a.clone()),
        ]));
        assert_eq!(resolve("LUID_OLD"), a);
        assert_eq!(resolve("luid_new"), a);
        assert_eq!(resolve("missing"), "missing");
    }

    #[test]
    #[ignore = "Reads native GPU counters; run outside the restricted sandbox"]
    fn native_physical_gpu_inventory_and_readings() {
        let mut adapters = adapters();
        let mut counters = crate::counters::Counters::new(false, true).unwrap();
        counters.sample(&mut adapters);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        counters.sample(&mut adapters);
        for adapter in &adapters {
            println!(
                "{} id={} aliases={} usage={:?} used={:?}",
                adapter.device.name,
                adapter.device.id,
                adapter.instances.len(),
                adapter.device.usage,
                adapter.device.used
            );
        }
        if let Ok(name) = std::env::var("LUCIDDESK_TEST_GPU") {
            let matched: Vec<_> = adapters
                .iter()
                .filter(|a| a.device.name.contains(&name))
                .collect();
            assert_eq!(
                matched.len(),
                1,
                "one physical GPU must have one settings entry"
            );
            assert!(
                matched[0].device.usage.is_some(),
                "expected GPU usage counter"
            );
            assert!(
                matched[0].device.used.is_some(),
                "expected GPU memory counter"
            );
        }
    }
    #[test]
    fn gpu_usage_sums_processes_per_engine_and_selects_busiest_for_one_adapter() {
        let id = "luid_0x00000000_0x00000001_phys_0";
        let rows = vec![
            (format!("pid_1_{id}_eng_0_engtype_3D"), 40.0),
            (format!("pid_2_{id}_eng_0_engtype_3D"), 30.0),
            (format!("pid_2_{id}_eng_1_engtype_Copy"), 90.0),
            (
                "pid_2_luid_0x00000000_0x00000002_phys_0_eng_0_engtype_3D".into(),
                100.0,
            ),
        ];
        assert_eq!(engine_usage(id, &rows), Some(90.0));
        assert_eq!(engine_usage("missing", &rows), None);
        assert_eq!(
            engine_usage(id, &[(format!("pid_3_{id}_eng_0_engtype_3D"), 101.0)]),
            Some(100.0)
        );
    }
}
