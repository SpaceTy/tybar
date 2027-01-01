use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, Bounds};
use serde::Serialize;

use crate::tray::TrayItem;

pub(super) const BAR_HEIGHT: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum PopupKind {
    AppMenu,
    Language,
    Network,
    Bluetooth,
    Hardware,
    Clock,
    Quickfiles,
    Clipboard,
    Recording,
    Updates,
    Audio,
    Battery,
    Theme,
    Exit,
}

impl PopupKind {
    pub(super) const ALL: [Self; 14] = [
        Self::AppMenu,
        Self::Language,
        Self::Network,
        Self::Bluetooth,
        Self::Hardware,
        Self::Clock,
        Self::Quickfiles,
        Self::Clipboard,
        Self::Recording,
        Self::Updates,
        Self::Audio,
        Self::Battery,
        Self::Theme,
        Self::Exit,
    ];

    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::AppMenu => "appmenu",
            Self::Language => "language",
            Self::Network => "network",
            Self::Bluetooth => "bluetooth",
            Self::Hardware => "hardware",
            Self::Clock => "clock",
            Self::Quickfiles => "quickfiles",
            Self::Clipboard => "clipboard",
            Self::Recording => "recording",
            Self::Updates => "updates",
            Self::Audio => "audio",
            Self::Battery => "battery",
            Self::Theme => "theme",
            Self::Exit => "exit",
        }
    }

    pub(super) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

pub(super) fn track_pill_bounds(
    kind: PopupKind,
    pill_bounds: Arc<Mutex<HashMap<PopupKind, Bounds<gpui::Pixels>>>>,
) -> impl IntoElement {
    div().absolute().inset_0().child(
        gpui::canvas(
            move |bounds, _, _| {
                if let Ok(mut map) = pill_bounds.lock() {
                    map.insert(kind, bounds);
                }
            },
            |_, _, _, _| {},
        )
        .size_full(),
    )
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ElementPosition {
    pub name: String,
    pub click_x: f32,
    pub click_y: f32,
    pub bar_width: f32,
    pub bar_height: f32,
    pub right_distance: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkspaceInfo {
    pub id: u64,
    pub idx: u64,
    pub is_focused: bool,
    pub is_urgent: bool,
    pub has_windows: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct BarState {
    pub workspaces: Vec<WorkspaceInfo>,
    pub language: String,
    pub network: String,
    pub network_connected: bool,
    pub network_signal: Option<u32>,
    pub updates: u32,
    pub volume_pct: u32,
    pub volume_muted: bool,
    pub bt_status: String,
    pub battery_pct: u32,
    pub battery_charging: bool,
    pub battery_plugged: bool,
    pub cpu_pct: u32,
    pub mem_pct: u32,
    pub disk_pct: u32,
    pub power_watts: String,
    pub clock: String,
    pub tray_items: Vec<TrayItem>,
}

#[cfg(test)]
mod tests {
    use super::PopupKind;
    use std::collections::HashSet;

    #[test]
    fn popup_kind_ids_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for kind in PopupKind::ALL {
            assert!(seen.insert(kind.id()), "duplicate PopupKind id: {}", kind.id());
            assert_eq!(PopupKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(PopupKind::from_id("nonexistent"), None);
    }
}
