//! Compact layout, desktop palette, focus icons and time-limited cues.
use super::*;

impl App {
    pub(super) fn sync_palette(&mut self) {
        if !self.compact() || !self.cfg.island.follow_theme {
            self.active_palette = None;
            self.palette_name = None;
            self.theme_watcher = None;
            return;
        }
        if self.theme_watcher.is_none()
            && let Some(path) = config::active::path()
        {
            self.theme_watcher = config::watch::ConfigWatcher::watch(
                path,
                self.tx.clone(),
                AppEvent::PaletteChanged,
            );
        }
        if let Some((name, theme)) = config::active::read() {
            self.palette_name = name;
            log::debug!("Compact theme {}", theme.tint.to_hex());
            self.active_palette = Some(theme);
        }
    }

    pub(super) fn palette(&self) -> ThemeColors {
        self.active_palette
            .clone()
            .unwrap_or_else(|| self.cfg.theme_colors())
    }

    pub fn enable_compact(&mut self, preview: bool) {
        self.compact_override = true;
        self.sync_modules();
        self.sync_palette();

        if preview {
            self.preview_start = Some(Instant::now());
            self.readings = Readings::preview(0);
            self._watcher = None;
        }
        self.sync_spring_targets();
    }

    pub(super) fn compact(&self) -> bool {
        self.compact_override || self.cfg.island.compact
    }

    pub(super) fn update_focus(&mut self, id: Option<String>) {
        if self.focus_id == id {
            return;
        }
        self.focus_id = id;
        self.refresh_focus_icon();
    }

    pub(super) fn app_icon(&mut self, id: &str) -> Option<crate::compact::AppIcon> {
        let app = self
            .desktop_apps
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(id) || a.startup_wm_class.eq_ignore_ascii_case(id))
            .or_else(|| {
                self.desktop_apps
                    .iter()
                    .find(|a| pin_matches_desktop_app(id, a))
            });
        let names = [
            app.map_or("", |a| a.icon_name.as_str()),
            app.map_or("", |a| a.id.as_str()),
            id,
        ];
        if let Some(icon) =
            self.dock
                .themed_icon(&self.cfg.general.icon_theme, &names, self.palette().text)
        {
            return Some(icon);
        }
        let path = match app.and_then(|a| a.icon_path.as_ref()) {
            Some(path) => path.clone(),
            None if !id.contains('/') => desktop::resolve_icon_path(id)?,
            None => return None,
        };
        self.dock.load_cached_icon(&path)
    }

    pub(super) fn refresh_compact_icons(&mut self) {
        self.refresh_focus_icon();
        let ink = self.palette().text;
        self.tray
            .refresh_icons(&mut self.dock, &self.cfg.general.icon_theme, ink);
    }

    pub(super) fn refresh_focus_icon(&mut self) {
        if !self.compact() {
            return;
        }
        self.focus_icon = self.focus_id.clone().and_then(|id| self.app_icon(&id));
        log::debug!(
            "Compact focus {:?}, icon loaded: {}",
            self.focus_id,
            self.focus_icon.is_some()
        );
        self.island_dirty = true;
    }

    pub(super) fn error_cue(&mut self, message: &'static str) {
        log::warn!("{message}");
        self.cue_error = Some((message, Instant::now() + Duration::from_secs(3)));
        self.island_dirty = true;
    }

    pub(super) fn draw_bar(&mut self, rect: RectF, surf_w: f32, theme: &ThemeColors) {
        self.readings.draw(
            &mut self.island_painter,
            rect,
            &self.cfg.island,
            theme,
            self.focus_icon.as_ref(),
            self.preview_start.is_some(),
        );
        self.tray_strip = self.readings.tray_strip(surf_w, rect, &self.cfg.island);
        self.tray
            .draw_strip(&mut self.island_painter, self.tray_strip, theme);
        self.draw_banners(rect, theme);
    }
    pub(super) fn update_bar(&mut self, event: &AppEvent) {
        match event {
            AppEvent::CompactError(message) => self.error_cue(message),
            AppEvent::WifiState(ssid) => self.wifi.observe(ssid.clone(), Instant::now()),
            AppEvent::NordResult(result) => {
                self.nord_busy = false;
                let now = Instant::now();
                self.nord_guard = Some(now + Duration::from_millis(800));
                match result {
                    Ok(active) => {
                        self.nordvpn.confirm(*active, now);
                        log::debug!("NordVPN confirmed connected={active}");
                    }
                    Err(msg) => self.error_cue(msg),
                }
            }
            AppEvent::ConnectionSample { tailscale, nordvpn } => {
                let now = Instant::now();
                self.tailscale.observe(*tailscale, now);
                if !self.nord_busy && self.nord_guard.is_none_or(|until| now >= until) {
                    self.nordvpn.observe(*nordvpn, now);
                }
            }
            AppEvent::CompactSample { ram, swap, battery } => {
                let next = Readings {
                    ram: *ram,
                    swap: *swap,
                    battery: *battery,
                    ..self.readings
                };
                if self.readings != next {
                    log::debug!("Compact readings: {next:?}");
                    self.readings = next;
                    self.island_dirty = true;
                }
            }
            AppEvent::PaletteChanged => {
                self.sync_palette();
                self.refresh_compact_icons();
                self.island_dirty = true;
                self.dock.dirty = true;
            }
            _ => {}
        }
    }

    pub(super) fn tick_bar(&mut self) -> bool {
        let mut changed = false;
        if self.compact() {
            let now = Instant::now();
            let next = if let Some(start) = self.preview_start {
                Readings::preview(start.elapsed().as_secs())
            } else {
                Readings {
                    tray_slots: self.tray.slots(),
                    dictation: self.tray.visible(now),
                    wifi: self.wifi.visible(now).filter(|_| self.cfg.island.show_wifi),
                    tailscale: self
                        .tailscale
                        .visible(now)
                        .filter(|_| self.cfg.island.show_mesh),
                    nordvpn: self
                        .nordvpn
                        .visible(now)
                        .filter(|_| self.cfg.island.show_privacy && !self.nord_busy),
                    error: self
                        .cue_error
                        .filter(|(_, until)| now < *until)
                        .map(|(msg, _)| msg),
                    ..self.readings
                }
            };
            if next != self.readings {
                if next.wifi != self.readings.wifi {
                    log::debug!("Wi-Fi cue {:?}", next.wifi);
                }
                self.readings = next;
                self.island_dirty = true;
                changed = true;
            }
        }

        changed
    }
}
