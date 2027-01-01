//! Keyboard and IPC actions, including panel availability and focus policy.
use super::*;

impl App {
    pub(super) fn shortcut(&mut self, action: crate::ipc::Action) {
        use crate::ipc::Action as Cmd;
        log::debug!("Shortcut {action:?}");
        let target = match action {
            Cmd::Dismiss | Cmd::PauseNotifications | Cmd::Notifications => {
                Some(PanelId::Notifications)
            }
            Cmd::Append | Cmd::Scratchpad => Some(PanelId::Notes),
            Cmd::Search => Some(PanelId::Search),
            Cmd::TaskAdd => Some(PanelId::Todo),
            _ => None,
        };
        if let Some(id) = target
            && self.panels.get(id).is_none()
        {
            log::debug!("Disabled panel {id:?}");
            return;
        }
        self.island_dirty = true;
        let previous = if !matches!(action, Cmd::Dismiss | Cmd::PauseNotifications) {
            self.hover_enter_at = None;
            self.hover_leave_at = None;
            self.menu.take()
        } else {
            None
        };
        match action {
            Cmd::Status => unreachable!("queries bypass shortcuts"),
            Cmd::Dismiss | Cmd::PauseNotifications => {
                self.control_banners(action == Cmd::PauseNotifications);
            }
            Cmd::Append => {
                self.panels
                    .notes
                    .as_mut()
                    .unwrap()
                    .append(&self.cfg.general.scratchpad_file);
                self.keyboard_modules = true;
                self.opened_by_click = true;
                self.switch_panel(PanelId::Notes);
            }
            Cmd::Modules if self.open => self.set_open(false),
            Cmd::Reveal | Cmd::Modules => {
                self.keyboard_modules = true;
                self.set_open(true);
                self.opened_by_click = true;
            }
            Cmd::Search | Cmd::TaskAdd | Cmd::Scratchpad | Cmd::Notifications => {
                let panel = match action {
                    Cmd::Notifications => PanelId::Notifications,
                    Cmd::Search => {
                        self.panels.search.as_mut().unwrap().open_search();
                        PanelId::Search
                    }
                    Cmd::TaskAdd => {
                        self.panels.todo.as_mut().unwrap().input.focused = true;
                        PanelId::Todo
                    }
                    _ => {
                        self.panels.notes.as_mut().unwrap().editor.focused = true;
                        PanelId::Notes
                    }
                };
                self.keyboard_modules = true;
                self.opened_by_click = true;
                self.switch_panel(panel);
            }
            Cmd::Quit => self.quit = true,
            Cmd::Power | Cmd::Server | Cmd::Toggle | Cmd::Tray | Cmd::Windows => {
                if action == Cmd::Tray {
                    self.tray.root();
                }
                self.set_open(false);
                if previous.is_some_and(|old| old.kind == action) {
                    return;
                }
                self.menu_generation += 1;
                match crate::menu::Menu::open(
                    action,
                    self.menu_generation,
                    &self.cfg.island,
                    &self.tx,
                ) {
                    Ok(menu) => self.menu = Some(menu),
                    Err(msg) => self.error_cue(msg),
                }
            }
            Cmd::Network => {
                self.set_open(false);
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Err(e) = crate::connections::network_picker() {
                        tx.send(AppEvent::CompactError(e))
                    }
                });
            }
            Cmd::Wg => {
                self.set_open(false);
                if self.nord_busy || self.nord_guard.is_some_and(|until| until > Instant::now()) {
                    return;
                }
                self.nord_busy = true;
                self.cue_error = None;
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    tx.send(AppEvent::NordResult(crate::connections::toggle_nord()))
                });
            }
        }
    }
}
