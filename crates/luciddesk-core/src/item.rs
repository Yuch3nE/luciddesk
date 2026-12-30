//! Desktop items and their workspace placement.
use crate::{GridPosition, MonitorId, PanelId, PointDip, ShellIdentity};

#[derive(Clone, Debug, PartialEq)]
pub enum DesktopPlacement {
    FreeDesktop {
        monitor: MonitorId,
        position: PointDip,
    },
    Pane {
        pane_id: PanelId,
        position: GridPosition,
    },
}

impl Default for DesktopPlacement {
    fn default() -> Self {
        Self::FreeDesktop {
            monitor: MonitorId::default(),
            position: PointDip::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopItem {
    identity: ShellIdentity,
    display_name: String,
    placement: DesktopPlacement,
    pane_position: Option<PointDip>,
    pane_layer: u64,
}

impl DesktopItem {
    #[must_use]
    pub fn new(identity: ShellIdentity, display_name: impl Into<String>) -> Self {
        Self {
            identity,
            display_name: display_name.into(),
            placement: DesktopPlacement::default(),
            pane_position: None,
            pane_layer: 0,
        }
    }

    #[must_use]
    pub const fn identity(&self) -> &ShellIdentity {
        &self.identity
    }

    #[must_use]
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    #[must_use]
    pub const fn placement(&self) -> &DesktopPlacement {
        &self.placement
    }

    #[must_use]
    pub const fn pane_position(&self) -> Option<PointDip> { self.pane_position }

    pub fn set_pane_position(&mut self, position: Option<PointDip>) {
        self.pane_position = position.filter(|p| matches!(self.placement, DesktopPlacement::Pane { .. })
            && p.x.is_finite() && p.y.is_finite() && p.x >= 0.0 && p.y >= 0.0);
        if self.pane_position.is_none() {
            self.pane_layer = 0;
        }
    }

    /// Visual stacking in free layout. Zero retains the original grid order.
    #[must_use]
    pub const fn pane_layer(&self) -> u64 { self.pane_layer }

    pub const fn set_pane_layer(&mut self, layer: u64) {
        if self.pane_position.is_some() {
            self.pane_layer = layer;
        }
    }

    pub fn set_display_name(&mut self, display_name: impl Into<String>) {
        self.display_name = display_name.into();
    }

    pub fn set_placement(&mut self, placement: DesktopPlacement) {
        self.placement = placement;
        self.pane_position = None;
        self.pane_layer = 0;
    }

    pub fn copy_placement_from(&mut self, source: &Self) {
        self.placement.clone_from(&source.placement);
        self.pane_position = source.pane_position;
        self.pane_layer = source.pane_layer;
    }
}
