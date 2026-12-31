//! Keyboard-only compact menus. Commands come from the user's local TOML, never IPC.
use crate::{
    config::{self, IslandCfg, ThemeColors},
    events::{AppEvent, EventSender},
    geometry::RectF,
    ipc::Action,
    panels::Key,
    platform::PlatformInput,
    ui::painter::{FontWeight, Painter, TextAlign},
};
use serde::Deserialize;
use std::process::{Command, Stdio};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Commands {
    power: Power,
    server: Servers,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Power {
    lock_cmd: String,
    suspend_cmd: String,
    reboot_cmd: String,
    shutdown_cmd: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Servers {
    processes: Vec<Service>,
}
#[derive(Clone, Debug, Deserialize)]
struct Service {
    nickname: String,
    launch_command: String,
    #[serde(default)]
    status_command: String,
    #[serde(default)]
    unit_name: String,
}

impl Commands {
    fn load() -> Result<Self, &'static str> {
        let mut path = config::config_dir().join("commands.toml");
        if !path.exists() {
            path = dirs::config_dir()
                .ok_or("No config")?
                .join("ferritebar/config.toml");
        }
        let text = std::fs::read_to_string(path).map_err(|_| "No config")?;
        toml::from_str(&text).map_err(|_| "Bad config")
    }
}

impl Service {
    fn unit(&self) -> String {
        let slug = self
            .nickname
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_ascii_lowercase();
        let unit = if self.unit_name.trim().is_empty() {
            format!(
                "serverbar-{}",
                if slug.is_empty() { "process" } else { &slug }
            )
        } else {
            self.unit_name.trim().to_owned()
        };
        format!("{}.service", unit.trim_end_matches(".service"))
    }
    fn mesh(&self) -> bool {
        self.nickname.eq_ignore_ascii_case("tailscale")
    }
    fn running(&self) -> Option<bool> {
        if self.mesh() {
            return crate::connections::tailscale();
        }
        let unit = self.unit();
        let active = quiet("systemctl", &["--user", "is-active", "--quiet", &unit])?;
        if active || self.status_command.trim().is_empty() {
            return Some(active);
        }
        quiet("sh", &["-lc", &self.status_command])
    }
    fn toggle(&self) -> bool {
        // Tailscale is the remote control path. Only report its status.
        if self.mesh() {
            return false;
        }
        let unit = self.unit();
        (match self.running() {
            Some(true) => quiet("systemctl", &["--user", "stop", &unit]),
            Some(false) => quiet(
                "systemd-run",
                &[
                    "--user",
                    "--unit",
                    unit.trim_end_matches(".service"),
                    "--collect",
                    "--property",
                    "KillMode=control-group",
                    "--property",
                    "Restart=no",
                    "sh",
                    "-lc",
                    &self.launch_command,
                ],
            ),
            None => None,
        }) == Some(true)
    }
}

fn quiet(program: &str, args: &[&str]) -> Option<bool> {
    let status = Command::new("timeout")
        .args(["-k", "1s", "5s", program])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    match status.code() {
        Some(124..=127 | 137) | None => None,
        _ => Some(status.success()),
    }
}

pub(crate) struct Menu {
    pub kind: Action,
    pub generation: u64,
    pub states: Vec<Option<bool>>,
    pub busy: bool,
    selected: usize,
    rows: Vec<String>,
    apps: Vec<(String, String)>,
    icons: std::collections::HashMap<String, Option<crate::compact::AppIcon>>,
    pub picked: Option<usize>,
    power: Vec<String>,
    services: Vec<Service>,
    visible: [bool; 4],
}

impl Menu {
    pub fn open(
        kind: Action,
        generation: u64,
        cfg: &IslandCfg,
        tx: &EventSender,
    ) -> Result<Self, &'static str> {
        let mut menu = Self {
            kind,
            generation,
            states: vec![],
            busy: false,
            selected: 0,
            rows: vec![],
            apps: vec![],
            icons: Default::default(),
            picked: None,
            power: vec![],
            services: vec![],
            visible: [
                cfg.compact_clock,
                cfg.show_wifi,
                cfg.show_mesh,
                cfg.show_privacy,
            ],
        };
        match kind {
            Action::Tray | Action::Windows => {}
            Action::Power => {
                let power = Commands::load()?.power;
                menu.rows = ["Lock", "Suspend", "Reboot", "Shut down"]
                    .map(String::from)
                    .into();
                menu.power = vec![
                    power.lock_cmd,
                    power.suspend_cmd,
                    power.reboot_cmd,
                    power.shutdown_cmd,
                ];
            }
            Action::Server => {
                menu.services = Commands::load()?.server.processes;
                if menu.services.is_empty() {
                    return Err("No servers");
                }
                menu.rows = menu.services.iter().map(|s| s.nickname.clone()).collect();
                menu.refresh(None, tx);
            }
            Action::Toggle => {
                menu.rows = [
                    "Clock",
                    "Wi-Fi changes",
                    "Tailscale access",
                    "NordVPN privacy",
                ]
                .map(String::from)
                .into()
            }
            _ => unreachable!(),
        }
        Ok(menu)
    }
    pub fn set_windows(
        &mut self,
        rows: Vec<crate::platform::WindowRow>,
        icons: std::collections::HashMap<String, Option<crate::compact::AppIcon>>,
    ) {
        self.icons = icons;
        (self.rows, self.apps) = rows
            .into_iter()
            .map(|r| (r.title, (r.app_id, r.status)))
            .unzip();
        self.selected = 0;
    }
    fn refresh(&mut self, toggle: Option<usize>, tx: &EventSender) {
        self.busy = true;
        let generation = self.generation;
        let services = self.services.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let failed = toggle.is_some_and(|i| !services[i].toggle());
            let states = services.iter().map(Service::running).collect();
            tx.send(AppEvent::ServiceStates {
                generation,
                states,
                failed,
            });
        });
    }

    // True closes the menu. Edits stay local until Enter.
    pub fn input(&mut self, event: &PlatformInput, cfg: &mut IslandCfg, tx: &EventSender) -> bool {
        let n = self.rows.len();
        if n == 0 {
            return matches!(event, PlatformInput::Key(Key::Escape));
        }
        match event {
            PlatformInput::Key(Key::Escape) => return true,
            PlatformInput::Key(Key::Up | Key::BackTab) => {
                self.selected = (self.selected + n - 1) % n
            }
            PlatformInput::Key(Key::Down | Key::Tab) => self.selected = (self.selected + 1) % n,
            PlatformInput::Char(' ') | PlatformInput::Key(Key::Left | Key::Right)
                if self.kind == Action::Toggle =>
            {
                self.visible[self.selected] ^= true
            }
            PlatformInput::Char(c @ '1'..='9') if self.kind != Action::Toggle => {
                let mut index = (*c as u8 - b'1') as usize;
                if self.kind == Action::Windows {
                    if index >= 8 {
                        return false;
                    }
                    index += self.selected / 8 * 8;
                }
                if index < n {
                    self.selected = index;
                    return self.activate(cfg, tx);
                }
            }
            PlatformInput::Key(Key::Enter) => return self.activate(cfg, tx),
            _ => {}
        }
        false
    }
    fn activate(&mut self, cfg: &mut IslandCfg, tx: &EventSender) -> bool {
        match self.kind {
            Action::Windows => self.picked = Some(self.selected),
            Action::Toggle => {
                let Ok(mut saved) = config::load_config_from(&config::config_path()) else {
                    tx.send(AppEvent::CompactError("Bad config"));
                    return true;
                };
                let apply = |c: &mut IslandCfg| {
                    [c.compact_clock, c.show_wifi, c.show_mesh, c.show_privacy] = self.visible;
                };
                apply(&mut saved.island);
                if config::save_config(&saved).is_ok() {
                    apply(cfg)
                } else {
                    tx.send(AppEvent::CompactError("Save failed"))
                }
            }
            Action::Power => {
                let cmd = self.power[self.selected].clone();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    if cmd.is_empty()
                        || !Command::new("sh")
                            .args(["-lc", &cmd])
                            .status()
                            .is_ok_and(|s| s.success())
                    {
                        tx.send(AppEvent::CompactError("Power failed"))
                    }
                });
            }
            Action::Server => {
                if !self.busy && !self.services[self.selected].mesh() {
                    self.refresh(Some(self.selected), tx)
                }
                return false;
            }
            _ => {}
        }
        true
    }

    pub fn draw(&self, p: &mut Painter, rect: RectF, t: &ThemeColors, tray: &crate::tray::Tray) {
        if rect.h < 190.0 || rect.w < 400.0 {
            return;
        }
        let tray_rows = (self.kind == Action::Tray).then(|| tray.rows());
        let selected = if tray_rows.is_some() {
            tray.selected
        } else {
            self.selected
        };
        let (title, hint) = match self.kind {
            Action::Windows => ("Windows", "↑ ↓   Select     Enter   Focus     Esc   Cancel"),
            Action::Tray => (
                tray.title(),
                "Enter   Open     ←   Back     Space   Activate     Esc   Close",
            ),
            Action::Server => ("Servers", "↑ ↓   Select     Enter   Toggle     Esc   Close"),
            Action::Power => ("Power", "↑ ↓   Select     Enter   Run     Esc   Cancel"),
            _ => (
                "Visibility",
                "Space   Change     Enter   Save     Esc   Cancel",
            ),
        };
        let x = rect.x + 32.0;
        let w = rect.w - 64.0;
        p.draw_text(
            RectF::new(x, rect.y + 12.0, w, 26.0),
            title,
            17.0,
            FontWeight::Bold,
            t.text,
            TextAlign::Left,
        );
        let n = tray_rows.as_ref().map_or(self.rows.len(), Vec::len);
        if n == 0 {
            p.draw_text(
                RectF::new(x, rect.y + 52., w, 28.),
                if self.kind == Action::Windows {
                    "No windows"
                } else {
                    "No tray entries"
                },
                13.,
                FontWeight::Medium,
                t.subtext,
                TextAlign::Left,
            );
        }
        let h = ((rect.h - 82.0) / n.clamp(1, 8) as f32).min(38.0);
        let start = (selected / 8) * 8;
        for i in start..(start + 8).min(n) {
            let row = tray_rows.as_ref().map(|r| &r[i]);
            let label = row.map_or_else(|| self.rows[i].as_str(), |r| r.label.as_str());
            let y = rect.y + 44.0 + (i - start) as f32 * h;
            if i == selected {
                p.fill_rounded_rect(RectF::new(x - 6.0, y, w + 12.0, h - 1.0), 6.0, t.card_hover);
                p.fill_rounded_rect(RectF::new(x - 6.0, y + 2.0, 3.0, h - 5.0), 1.5, t.accent);
            }
            let number = if self.kind == Action::Toggle {
                String::new()
            } else {
                format!(
                    "{}    ",
                    if row.is_some() || self.kind == Action::Windows {
                        i - start + 1
                    } else {
                        i + 1
                    }
                )
            };
            let mut indent = 0.;
            if self.kind == Action::Windows {
                let icon = self.icons.get(&self.apps[i].0).and_then(Option::as_ref);
                crate::compact::draw_app_icon(p, x + 5., y + h * 0.5, icon, t);
                indent = 28.;
            } else if let Some((rgba, iw, ih)) = row.and_then(|r| r.image) {
                p.draw_image_rounded(
                    RectF::new(x + 5., y + (h - 18.) / 2., 18., 18.),
                    2.,
                    rgba,
                    *iw,
                    *ih,
                );
                indent = 26.;
            }
            p.draw_text(
                RectF::new(x + 6.0 + indent, y, w - 136.0 - indent, h),
                &format!("{number}{label}"),
                13.0,
                FontWeight::SemiBold,
                t.text,
                TextAlign::Left,
            );
            let status = match self.kind {
                Action::Windows => self.apps[i].1.as_str(),
                Action::Tray => row.map_or("", |r| r.status),
                Action::Toggle => {
                    if self.visible[i] {
                        "Shown"
                    } else {
                        "Hidden"
                    }
                }
                Action::Server if self.busy => "Checking…",
                Action::Server => match self.states.get(i).copied().flatten() {
                    Some(true) if self.services[i].mesh() => "Online · read only",
                    Some(false) if self.services[i].mesh() => "Offline · read only",
                    Some(true) => "Running",
                    Some(false) => "Stopped",
                    None => "Unknown",
                },
                _ => "",
            };
            p.draw_text(
                RectF::new(x + w - 132.0, y, 126.0, h),
                status,
                12.0,
                FontWeight::Medium,
                t.text,
                TextAlign::Right,
            );
        }
        p.draw_text(
            RectF::new(x, rect.bottom() - 32.0, w, 20.0),
            hint,
            11.5,
            FontWeight::Medium,
            t.subtext,
            TextAlign::Right,
        );
    }
}
