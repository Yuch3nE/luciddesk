//! General settings for the panel renderer. The UI stores only IDs and labels.
use super::{Action, PaneApp, Rc, RefCell, SettingsForm, monitor, native_graphics, window};
use crate::i18n::{format, text};
use luciddesk_core::{GraphicsPreferences, RenderMode};
use luciddesk_window::composition::{self, AdapterChoice, GraphicsStatus};

fn adapter_labels() -> Vec<AdapterChoice> {
    let mut choices = composition::adapter_choices().unwrap_or_default();
    // Number identical models before the name, where a narrow combo cannot truncate it.
    for i in (0..choices.len()).rev() {
        let ordinal = choices[..i]
            .iter()
            .filter(|a| a.name == choices[i].name)
            .count()
            + 1;
        if ordinal > 1 {
            choices[i].name = format!("{ordinal} · {}", choices[i].name);
        }
    }
    choices
}

#[derive(Default)]
pub(super) struct View<'a> {
    mode: RenderMode,
    selected: &'a str,
    adapters: &'a [AdapterChoice],
    active: Option<GraphicsStatus>,
}

impl<'a> View<'a> {
    pub(super) fn capture(
        prefs: &'a GraphicsPreferences,
        choices: &'a mut Option<Vec<AdapterChoice>>,
    ) -> Self {
        // General can be the first window to paint after a settings change.
        if !composition::has_cached_gpu_device() {
            let _ = native_graphics::gpu_device();
        }
        let adapters: &[AdapterChoice] = if prefs.mode == RenderMode::Software {
            &[]
        } else {
            choices.get_or_insert_with(adapter_labels)
        };
        Self {
            mode: prefs.mode,
            selected: &prefs.adapter,
            adapters,
            active: composition::graphics_status(),
        }
    }

    fn description(&self) -> String {
        let Some(active) = &self.active else {
            return text("graphics-mode-hint").into();
        };
        if active.forced {
            return text("graphics-forced").into();
        }
        let device = if active.software {
            "WARP".into()
        } else {
            active.name.clone()
        };
        let key = if active.fallback {
            "graphics-fallback"
        } else {
            "graphics-active"
        };
        format(key, &[("device", device)])
    }

    pub(super) fn draw(&self, form: &mut SettingsForm<'_>) {
        form.section(text("graphics-section"));
        form.group(|form| {
            let modes = [
                (RenderMode::Auto, "graphics-auto"),
                (RenderMode::Hardware, "graphics-hardware"),
                (RenderMode::Software, "graphics-software"),
            ];
            form.dropdown(
                text("graphics-mode"),
                &self.description(),
                modes
                    .into_iter()
                    .map(|(mode, key)| (text(key), Action::GraphicsMode(mode), mode == self.mode))
                    .collect(),
            );
            if self.mode == RenderMode::Software {
                return;
            }
            let mut options = vec![(
                text("graphics-auto"),
                Action::GraphicsAdapter(String::new()),
                self.selected.is_empty(),
            )];
            options.extend(self.adapters.iter().map(|gpu| {
                (
                    gpu.name.as_str(),
                    Action::GraphicsAdapter(gpu.id.clone()),
                    gpu.id == self.selected,
                )
            }));
            form.dropdown_with_placeholder(
                text("graphics-adapter"),
                text(if self.adapters.is_empty() {
                    "graphics-no-adapters"
                } else {
                    "graphics-adapter-hint"
                }),
                options,
                text("graphics-missing"),
            );
        });
    }
}

pub(super) fn save(state: &Rc<RefCell<PaneApp>>, key: &str, value: &str) -> Result<(), String> {
    {
        let owner = state.borrow();
        owner
            .store
            .save_preference(key, value)
            .map_err(|e| e.to_string())?;
        if !native_graphics::load(&owner.store)? {
            return Ok(());
        }
        for view in &owner.views {
            window::common::invalidate(view.window.hwnd().cast());
        }
        if let Some((_, panel)) = &owner.panel_settings {
            window::common::invalidate(panel.hwnd());
        }
        owner.invalidate_organizer();
    }
    monitor::process::configure(state)
}
