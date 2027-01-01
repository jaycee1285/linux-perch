//! Notification ownership, presentation and dismissal. History belongs to the panel.
use super::*;

impl App {
    pub(super) fn sync_notifications(&mut self) {
        let compact = self.compact();
        let Some(workers) = &mut self.workers else {
            return;
        };
        if self.panels.notifications.is_none() {
            self.readings.paused = false;
        }
        let claim =
            compact && self.cfg.notifications.claim_daemon && self.panels.notifications.is_some();
        if claim && self.server.is_none() {
            workers.notifications = None;
            match crate::notify::Server::start(self.tx.clone()) {
                Ok(server) => self.server = Some(server),
                Err(e) => log::warn!("Notification service unavailable, monitoring only: {e}"),
            }
        } else if !claim {
            self.server = None;
        }
        if self.panels.notifications.is_some() && self.server.is_none() {
            workers
                .notifications
                .get_or_insert_with(|| dbus::spawn_notification_monitor(self.tx.clone()));
        } else {
            workers.notifications = None;
        }
    }
    pub(super) fn control_banners(&mut self, pause: bool) {
        if pause {
            self.readings.paused = !self.readings.paused;
            log::debug!("Banners paused: {}", self.readings.paused);
        } else {
            if let Some(server) = &self.server {
                server.dismiss(None, 2);
            }
            self.panels.notifications.as_mut().unwrap().mark_read();
        }
        if matches!(
            self.popups.active,
            Some((PopupKind::Notification { .. }, _))
        ) {
            self.popups.active = None;
        }
        self.popups
            .queue
            .retain(|item| !matches!(item, PopupKind::Notification { .. }));
    }
    pub(super) fn present_notification(&mut self, event: &AppEvent) {
        match event {
            AppEvent::ReminderFired { title } => {
                if self.cfg.popups.reminders
                    && !self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                {
                    self.popups.push(
                        PopupKind::Reminder {
                            title: title.clone(),
                        },
                        self.open,
                    );
                    self.island_dirty = true;
                }
            }
            AppEvent::NativeNotice(n) => {
                if let Some(server) = &self.server {
                    if !self.cfg.popups.notifications
                        || self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                    {
                        server.dismiss(Some(n.id), 1);
                    }
                    log::debug!("Notification {} received", n.id);
                    self.island_dirty = true;
                }
            }
            AppEvent::NotificationAdded { app, title, body } => {
                if self.panels.notifications.is_none() {
                    return;
                }
                if !self.readings.paused
                    && self.cfg.popups.notifications
                    && !self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                {
                    self.popups.push(
                        PopupKind::Notification {
                            app: app.clone(),
                            title: title.clone(),
                            body: body.clone(),
                        },
                        self.open,
                    );
                }
                self.island_dirty = true;
            }

            _ => {}
        }
    }
    pub(super) fn draw_banners(&mut self, rect: RectF, theme: &ThemeColors) {
        if !self.readings.paused
            && let Some(server) = &mut self.server
        {
            self.notice_rect = server.draw(&mut self.island_painter, rect, theme);
        }
    }
}
