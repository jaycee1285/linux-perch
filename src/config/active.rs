//! Base16 palette published by Fokus and base16changer.
use super::{Backdrop, Rgba, ThemeColors};
use std::path::PathBuf;

pub fn path() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join("syncthing/themes/active.json"))
}

pub fn read() -> Option<ThemeColors> {
    parse(&std::fs::read_to_string(path()?).ok()?)
}

fn luminance(Rgba(r, g, b, _): Rgba) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}
fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

// Keep the hue of small warning labels legible against very light palettes.
fn readable(mut color: Rgba, bg: Rgba, ratio: f32) -> Rgba {
    let ink = if contrast(Rgba::BLACK, bg) > contrast(Rgba::WHITE, bg) {
        Rgba::BLACK
    } else {
        Rgba::WHITE
    };
    for _ in 0..32 {
        if contrast(color, bg) >= ratio {
            break;
        }
        color = color.lerp(ink, 0.12);
    }
    color
}

fn parse(text: &str) -> Option<ThemeColors> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let colors = &value["colors"];
    let get = |key: &str| Rgba::parse(colors[key].as_str()?).map(|c| c.with_alpha(255));
    let bg = get("background")?;
    let fg = readable(get("foreground")?, bg, 4.5);
    Some(ThemeColors {
        backdrop: Backdrop::Solid,
        tint: bg,
        text: fg,
        subtext: readable(fg.lerp(bg, 0.22), bg, 4.5),
        card_bg: get("surface").unwrap_or_else(|| bg.lerp(fg, 0.08)),
        card_hover: bg.lerp(fg, 0.13),
        border: bg.lerp(fg, 0.2),
        accent: readable(get("accent").or_else(|| get("base0d"))?, bg, 3.0),
        success: readable(get("base0b")?, bg, 3.0),
        warning: readable(get("base09")?, bg, 4.5),
        danger: readable(get("base08")?, bg, 4.5),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_and_dark() {
        for (bg, fg) in [("#fafafb", "#4a4e51"), ("#151515", "#eeeeee")] {
            let data = serde_json::json!({"colors":{"background":bg,"foreground":fg,
                "base0b":"#6CBF49","base09":"#FA8D3E","base08":"#F07171","base0d":"#399EE6"}});
            let theme = parse(&data.to_string()).unwrap();
            assert!(contrast(theme.warning, theme.tint) >= 4.5);
            assert!(contrast(theme.success, theme.tint) >= 3.);
        }
        assert!(parse("{}").is_none());
    }
}
