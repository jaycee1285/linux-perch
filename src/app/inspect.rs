//! Read-only snapshots are assembled on the UI thread, without activating panels.
use super::*;
use crate::ipc::Query;
use clap::ValueEnum;
use serde_json::json;

impl App {
    pub(super) fn inspect(&self, query: Query) -> String {
        let modules = panel_order(&self.cfg.panels, self.compact())
            .into_iter()
            .filter(|id| self.panels.get(*id).is_some())
            .map(PanelId::config_name)
            .collect::<Vec<_>>();
        if matches!(query, Query::Config) {
            let mut cfg = self.cfg.clone();
            cfg.island.compact = self.compact();
            cfg.general.backend = self.runtime_backend;
            cfg.panels = modules.iter().map(|id| id.to_string()).collect();
            return toml::to_string_pretty(&cfg).unwrap_or_default();
        }
        let theme = self.palette();
        let active = self.active_palette.is_some();
        let name = if active {
            self.palette_name.as_deref()
        } else {
            Some(self.cfg.theme.preset.as_str())
        };
        let menu = self.menu.as_ref().and_then(|m| m.kind.to_possible_value());
        let notices = &self.panels.notifications;
        json!({
            "pid": std::process::id(),
            "version": crate::version(),
            "config_path": config::config_path(),
            "backend": self.runtime_backend,
            "compact": self.compact(),
            "dock": self.cfg.dock.enabled,
            "daylight": self.daylight,
            "modules": modules,
            "open": self.open,
            "panel": self.open.then(|| self.active_panel.config_name()),
            "menu": menu.as_ref().map(|v|v.get_name()),
            "focus": self.focus_id,
            "theme": {
                "name": name,
                "path": active.then(config::active::path).flatten(),
                "watching": self.theme_watcher.is_some(),
                "background": theme.tint.to_hex(),
                "foreground": theme.text.to_hex(),
                "icons": self.cfg.general.icon_theme
            },
            "notifications": {
                "owner": self.server.is_some(),
                "paused": self.readings.paused,
                "enabled": notices.is_some() && self.cfg.popups.notifications,
                "visible": self.notice_rect.is_some(),
                "pending": self.server.as_ref().map_or(0, |s| s.pending()),
                "unread": notices.as_ref().map_or(0, |p| p.unread_count()),
                "dnd": self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
            },
            "tray": self.tray.ids(),
            "battery": self.readings.battery,
            "warnings": {"ram": self.readings.ram, "swap": self.readings.swap},
            "cues": {
                "wifi": self.readings.wifi,
                "tailscale": self.readings.tailscale,
                "nordvpn": self.readings.nordvpn,
                "error": self.readings.error
            }
        })
        .to_string()
    }
}
