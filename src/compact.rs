//! The compact island keeps its base centered while each side changes independently.
use crate::config::{IslandCfg, ThemeColors};
use crate::geometry::{RectF, SizeClass, shoulder_dip};
use crate::ui::{
    icons::{self, Icon},
    painter::{FontWeight, Painter, TextAlign},
};
use chrono::Local;

pub(crate) type AppIcon = (Vec<u8>, u32, u32);
pub(crate) fn draw_app_icon(
    p: &mut Painter,
    x: f32,
    y: f32,
    icon: Option<&AppIcon>,
    theme: &ThemeColors,
) {
    let app = RectF::new(x, y - 10.0, 20.0, 20.0);
    if let Some((rgba, w, h)) = icon {
        p.draw_image_rounded(app, 4.0, rgba, *w, *h);
    } else {
        icons::draw_icon(p, Icon::AppsGrid, app, theme.text);
    }
}

const WARNING: f32 = 72.0;
const CUE: f32 = 24.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Readings {
    pub paused: bool,
    pub tray_slots: u8,
    pub dictation: Option<crate::tray::Phase>,
    pub ram: Option<u8>,
    pub swap: Option<u8>,
    pub battery: Option<u8>,
    pub wifi: Option<bool>,
    pub error: Option<&'static str>,
    pub tailscale: Option<bool>,
    pub nordvpn: Option<bool>,
}

pub(crate) fn memory(text: &str) -> (Option<u8>, Option<u8>) {
    let field = |name: &str| -> Option<u64> {
        text.lines()
            .find_map(|line| line.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let warning = |total: &str, available: &str| {
        let total = field(total)?;
        let used = total.checked_sub(field(available)?)?;
        // Test the raw fraction first. Even 50.1% must warn.
        (used > total / 2).then(|| (100.0 * used as f64 / total as f64).round() as u8)
    };
    (
        warning("MemTotal:", "MemAvailable:"),
        warning("SwapTotal:", "SwapFree:"),
    )
}

impl Readings {
    pub fn preview(seconds: u64) -> Self {
        let t = seconds % 16;
        Self {
            dictation: match t {
                1..=3 => Some(crate::tray::Phase::Recording),
                4 => Some(crate::tray::Phase::Processing),
                5 => Some(crate::tray::Phase::Correcting),
                6 => Some(crate::tray::Phase::Injecting),
                7..=8 => Some(crate::tray::Phase::Complete),
                11..=13 => Some(crate::tray::Phase::Error),
                _ => None,
            },
            paused: false,
            tray_slots: 0,
            ram: (2..12).contains(&t).then_some(68),
            swap: (4..14).contains(&t).then_some(54),
            battery: Some(72),
            wifi: (5..8).contains(&t).then_some(true),
            error: None,
            tailscale: match t {
                6..=8 => Some(true),
                11..=13 => Some(false),
                _ => None,
            },
            nordvpn: match t {
                7..=9 => Some(true),
                12..=14 => Some(false),
                _ => None,
            },
        }
    }

    fn base(clock: bool) -> f32 {
        if clock { 164.0 } else { 92.0 }
    }

    // Total width and displacement of the shell center from the screen center.
    pub fn layout(self, cfg: &IslandCfg) -> (f32, f32) {
        let left = WARNING * (self.ram.is_some() as u8 + self.swap.is_some() as u8) as f32;
        let right = CUE
            * (self.tray_slots
                + self.paused as u8
                + self.dictation.is_some() as u8
                + self.wifi.is_some() as u8
                + self.tailscale.is_some() as u8
                + self.nordvpn.is_some() as u8) as f32
            + if self.error.is_some() { 86.0 } else { 0.0 };
        let padding = 10.0 + shoulder_dip(cfg, SizeClass::Collapsed);
        (
            Self::base(cfg.compact_clock) + 2.0 * padding + left + right,
            (right - left) * 0.5,
        )
    }

    pub fn tray_strip(self, width: f32, rect: RectF, cfg: &IslandCfg) -> RectF {
        let x = (width + Self::base(cfg.compact_clock)) * 0.5;
        let available = (rect.right() - shoulder_dip(cfg, SizeClass::Collapsed) - x).max(0.);
        RectF::new(
            x,
            rect.y,
            (self.tray_slots as f32).min((available / CUE).floor()) * CUE,
            rect.h,
        )
    }

    pub fn draw(
        self,
        p: &mut Painter,
        rect: RectF,
        cfg: &IslandCfg,
        theme: &ThemeColors,
        icon: Option<&AppIcon>,
        demo: bool,
    ) {
        let y = rect.cy();
        let base = Self::base(cfg.compact_clock);
        let x = (p.width_dip() - base) * 0.5;
        draw_app_icon(p, x, y, icon, theme);
        let battery = RectF::new(x + 31.0, y - 5.5, 20.0, 11.0);
        let color = if self.battery.is_some_and(|n| n <= 15) {
            theme.danger
        } else {
            theme.text
        };
        p.stroke_rounded_rect(battery, 3.0, 1.3, color);
        p.fill_rounded_rect(RectF::new(x + 52.0, y - 2.0, 2.0, 4.0), 1.0, color);
        if let Some(n) = self.battery {
            let fraction = (n as f32 / cfg.charge_ceiling.clamp(1, 100) as f32).min(1.0);
            p.fill_rounded_rect(
                RectF::new(x + 33.5, y - 3.0, 15.0 * fraction, 6.0),
                1.0,
                color,
            );
        }
        let label = self.battery.map_or_else(|| "—".into(), |n| format!("{n}%"));
        p.draw_text(
            RectF::new(x + 56.0, y - 10.0, 36.0, 20.0),
            &label,
            12.0,
            FontWeight::SemiBold,
            color,
            TextAlign::Center,
        );
        if cfg.compact_clock {
            let time = if demo {
                "11:42 AM".into()
            } else {
                Local::now().format("%-I:%M %p").to_string()
            };
            p.draw_text(
                RectF::new(x + 95.0, y - 10.0, 69.0, 20.0),
                &time,
                13.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Center,
            );
        }
        let shoulder = shoulder_dip(cfg, SizeClass::Collapsed);
        let mut edge = x;
        for (name, value) in [("RAM", self.ram), ("SWP", self.swap)] {
            let Some(n) = value else { continue };
            edge -= WARNING;
            if edge < rect.x + shoulder {
                break;
            }
            p.draw_text(
                RectF::new(edge - 2.0, y - 10.0, WARNING, 20.0),
                &format!("{name} {n}%"),
                11.0,
                FontWeight::Bold,
                theme.warning,
                TextAlign::Center,
            );
        }
        let mut right = x + base + self.tray_slots as f32 * CUE;
        if self.paused {
            if right + CUE <= rect.right() - shoulder {
                icons::draw_icon(
                    p,
                    Icon::Pause,
                    RectF::new(right + 3., y - 9., 18., 18.),
                    theme.warning,
                );
            }
            right += CUE;
        }
        if let Some(phase) = self.dictation {
            use crate::tray::Phase::*;
            if right + CUE <= rect.right() - shoulder {
                let r = RectF::new(right + 3., y - 9., 18., 18.);
                match phase {
                    Recording => p.fill_circle(right + 12., y, 6., theme.danger),
                    Processing => icons::draw_icon(p, Icon::Refresh, r, theme.accent),
                    Correcting => icons::draw_icon(p, Icon::Notes, r, theme.accent),
                    Injecting => icons::draw_icon(p, Icon::Clipboard, r, theme.accent),
                    Complete => icons::draw_icon(p, Icon::Check, r, theme.success),
                    Error => {
                        p.stroke_rounded_rect(r, 9., 1.6, theme.danger);
                        p.draw_text(
                            r,
                            "!",
                            13.,
                            FontWeight::Bold,
                            theme.danger,
                            TextAlign::Center,
                        );
                    }
                }
            }
            right += CUE;
        }
        if let Some(connected) = self.wifi {
            if right + CUE <= rect.right() - shoulder {
                icons::draw_icon(
                    p,
                    Icon::Wifi,
                    RectF::new(right + 4.0, y - 9.0, 18.0, 18.0),
                    if connected { theme.text } else { theme.warning },
                );
                if !connected {
                    p.draw_line(
                        right + 5.0,
                        y + 8.0,
                        right + 21.0,
                        y - 8.0,
                        2.0,
                        theme.warning,
                    );
                }
            }
            right += CUE;
        }
        if let Some(online) = self.tailscale {
            if right + CUE <= rect.right() - shoulder {
                let x = right + 12.0;
                let color = if online { theme.accent } else { theme.warning };
                let nodes = [(x, y - 6.0), (x - 7.0, y + 5.0), (x + 7.0, y + 5.0)];
                if online {
                    p.draw_polyline(&nodes, 1.6, color, true);
                } else {
                    p.draw_line(x - 8.0, y + 8.0, x + 8.0, y - 8.0, 1.8, color);
                }
                for (nx, ny) in nodes {
                    p.fill_circle(nx, ny, 3.0, color);
                }
            }
            right += CUE;
        }
        if let Some(connected) = self.nordvpn
            && right + CUE <= rect.right() - shoulder
        {
            let color = if connected {
                theme.success
            } else {
                theme.warning
            };
            let x = right + 12.0;
            // Leave the right end of the shackle visibly clear of the body when open.
            let top = if connected { y - 8.0 } else { y - 10.0 };
            p.draw_polyline(
                &[
                    (x - 4.5, y + 1.0),
                    (x - 4.5, top + 3.0),
                    (x - 2.0, top),
                    (x + 2.0, top),
                    (x + 4.5, top + 3.0),
                    (x + 4.5, if connected { y + 1.0 } else { y - 5.0 }),
                ],
                2.0,
                color,
                false,
            );
            p.fill_rounded_rect(RectF::new(x - 7.5, y - 1.0, 15.0, 10.0), 2.0, color);
            p.fill_circle(x, y + 3.5, 1.6, theme.tint);
            right += CUE;
        }
        if let Some(message) = self.error
            && right + 86.0 <= rect.right() - shoulder
        {
            p.draw_text(
                RectF::new(right, y - 10.0, 86.0, 20.0),
                message,
                11.0,
                FontWeight::Bold,
                theme.danger,
                TextAlign::Center,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_threshold_and_missing_swap() {
        for (free, want) in [(510, None), (500, None), (499, Some(50)), (490, Some(51))] {
            let data = format!(
                "MemTotal: 1000 kB\nMemAvailable: {free} kB\nSwapTotal: 0 kB\nSwapFree: 0 kB"
            );
            assert_eq!(memory(&data), (want, None));
        }
        assert_eq!(memory("SwapTotal: 200\nSwapFree: 60"), (None, Some(70)));
        assert_eq!(memory("MemTotal: 1\nMemAvailable: 2"), (None, None));
    }
    #[test]
    fn sides_are_independent() {
        let cfg = IslandCfg::default();
        let (base, _) = Readings::default().layout(&cfg);
        for t in 0..16 {
            let r = Readings::preview(t);
            let (width, offset) = r.layout(&cfg);
            let left = if (4..12).contains(&t) {
                2.0
            } else if (2..14).contains(&t) {
                1.0
            } else {
                0.0
            };
            let right = match t {
                5 | 9 | 11 | 14 => 1.0,
                6 | 8 | 12 | 13 => 2.0,
                7 => 3.0,
                _ => 0.0,
            };
            let right = right + if matches!(t,1..=8|11..=13) { 1.0 } else { 0.0 };
            assert_eq!(offset - width / 2.0, -base / 2.0 - left * WARNING);
            assert_eq!(offset + width / 2.0, base / 2.0 + right * CUE);
        }
    }
}
