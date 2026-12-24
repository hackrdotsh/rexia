//! What the compositor does to rexia's windows, read once at startup.
//!
//! How it blurs what's behind translucent windows, so rexia can blur what's behind its own
//! floating panels the same way. niri, umbriel and Hyprland all describe a dual Kawase blur:
//! passes, how far apart each samples, then noise and color adjustments. Any other
//! compositor gets a moderate blur.
//!
//! And how far it rounds a window's corners, for panes that reach them to follow.
use gpui::{Pixels, Size, px};
use gpui_wgpu::BlurStyle;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The radius the compositor cuts from the corners of a window's content, where it's known.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowRadius(pub Option<Pixels>);

impl gpui::Global for WindowRadius {}

/// A blur like most compositors' defaults.
const DEFAULT: BlurStyle = BlurStyle {
    passes: 3,
    offset: 3.,
    noise: 0.02,
    saturation: 1.,
    brightness: 1.,
    contrast: 1.,
};

fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase()
}

/// How far the running compositor rounds a window's content, or `None` for one rexia can't
/// ask.
pub fn window_radius() -> Option<Pixels> {
    let desktop = desktop();
    if desktop.contains("umbriel") {
        let option = |name: &str| {
            let output = Command::new("umbriel")
                .args(["config", "get", &format!("appearance.{name}")])
                .output()
                .ok()?;
            String::from_utf8(output.stdout).ok()?.trim().parse().ok()
        };
        let borders = ["border_width", "outer_border_width"].map(option);
        return Some(inside_borders(option("corner_radius")?, borders));
    }
    if desktop.contains("niri") {
        let text = std::fs::read_to_string(config_dir().join("niri/config.kdl")).ok()?;
        return niri_radius(&text).map(px);
    }
    if desktop.contains("hyprland") {
        return hyprland_option("decoration:rounding").map(px);
    }
    None
}

/// Whether a maximized `window` reaches the edges of its `display`, where compositors make it
/// square. Maximizing can also fill the space inside the gaps, which keeps the corners round,
/// and a window is told the same state for both. A bar takes from only one of the
/// dimensions.
///
/// GPUI divides a Wayland display's size by the whole scale above the window's fractional
/// `scale`, so the size is also compared with that undone.
pub fn spans(window: Size<Pixels>, display: Size<Pixels>, scale: f32) -> bool {
    // Fractional scales round.
    const NEAR: Pixels = px(1.5);
    [1., scale.ceil() / scale].into_iter().any(|by| {
        (display.width * by - window.width).abs() < NEAR
            || (display.height * by - window.height).abs() < NEAR
    })
}

/// umbriel's radius is the whole decorated window's, so its borders take from the content's.
fn inside_borders(radius: f32, borders: [Option<f32>; 2]) -> Pixels {
    let borders: f32 = borders.into_iter().flatten().sum();
    px((radius - borders).max(0.))
}

/// The last `geometry-corner-radius` in one of niri's window rules that match every window.
fn niri_radius(config: &str) -> Option<f32> {
    let mut depth = 0usize;
    let mut found = None;
    let (mut in_rule, mut matches_all, mut radius) = (false, true, None);
    for line in config.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        if depth == 0 && code.starts_with("window-rule") {
            (in_rule, matches_all, radius) = (true, true, None);
        } else if in_rule && depth == 1 {
            let mut words = code.split_whitespace();
            match words.next() {
                Some("match" | "exclude") => matches_all = false,
                Some("geometry-corner-radius") => {
                    radius = words.next().and_then(|word| word.parse().ok());
                }
                _ => {}
            }
        }
        depth += code.matches('{').count();
        depth = depth.saturating_sub(code.matches('}').count());
        if in_rule && depth == 0 && code.ends_with('}') {
            in_rule = false;
            if matches_all {
                found = radius.or(found);
            }
        }
    }
    found
}

/// The running compositor's blur, or `None` when it has blur turned off.
pub fn blur() -> Option<BlurStyle> {
    let desktop = desktop();
    let config = config_dir();
    if desktop.contains("umbriel") {
        let text = std::fs::read_to_string(config.join("umbriel/config.toml")).ok();
        return text.map_or(Some(DEFAULT), |text| umbriel(&text));
    }
    if desktop.contains("niri") {
        let text = std::fs::read_to_string(config.join("niri/config.kdl")).ok();
        return text.map_or(Some(DEFAULT), |text| niri(&text));
    }
    if desktop.contains("hyprland") {
        return hyprland();
    }
    Some(DEFAULT)
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
        .unwrap_or_default()
}

/// umbriel's `[appearance.blur]` table: `enabled`, `passes`, `radius`, `noise`,
/// `saturation`, `brightness` and `contrast`.
fn umbriel(config: &str) -> Option<BlurStyle> {
    let Ok(config) = config.parse::<toml::Table>() else {
        return Some(DEFAULT);
    };
    let Some(blur) = config
        .get("appearance")
        .and_then(|a| a.get("blur"))
        .and_then(|b| b.as_table())
    else {
        return Some(DEFAULT);
    };
    if blur.get("enabled").and_then(|e| e.as_bool()) == Some(false) {
        return None;
    }
    let number = |key: &str, default: f32| {
        blur.get(key)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map_or(default, |v| v as f32)
    };
    Some(BlurStyle {
        passes: number("passes", DEFAULT.passes as f32).max(1.) as u32,
        offset: number("radius", DEFAULT.offset),
        noise: number("noise", DEFAULT.noise),
        saturation: number("saturation", DEFAULT.saturation),
        brightness: number("brightness", DEFAULT.brightness),
        contrast: number("contrast", DEFAULT.contrast),
    })
}

/// niri's top-level `blur { … }` block: `passes`, `offset`, `noise` and `saturation`, or
/// `off`. Window rules' `blur true` lines aren't it.
fn niri(config: &str) -> Option<BlurStyle> {
    let mut depth = 0usize;
    let mut block: Option<Vec<&str>> = None;
    for line in config.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        if let Some(lines) = &mut block {
            if code.starts_with('}') && depth == 1 {
                break;
            }
            lines.push(code);
        } else if depth == 0 && code.starts_with("blur") && code.ends_with('{') {
            block = Some(Vec::new());
        }
        depth += code.matches('{').count();
        depth = depth.saturating_sub(code.matches('}').count());
    }
    let Some(lines) = block else {
        return Some(DEFAULT);
    };
    let mut style = DEFAULT;
    for line in lines {
        let mut words = line.split_whitespace();
        let (Some(key), value) = (words.next(), words.next()) else {
            continue;
        };
        let value = value.and_then(|v| v.parse::<f32>().ok());
        match (key, value) {
            ("off", _) => return None,
            ("passes", Some(v)) => style.passes = v.max(1.) as u32,
            ("offset", Some(v)) => style.offset = v,
            ("noise", Some(v)) => style.noise = v,
            ("saturation", Some(v)) => style.saturation = v,
            _ => {}
        }
    }
    Some(style)
}

fn hyprland_option(name: &str) -> Option<f32> {
    let output = Command::new("hyprctl")
        .args(["getoption", name, "-j"])
        .output()
        .ok()?;
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    value
        .get("float")
        .or_else(|| value.get("int"))
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
}

/// Hyprland's `decoration:blur` options, from `hyprctl`.
fn hyprland() -> Option<BlurStyle> {
    let option = |name: &str| hyprland_option(&format!("decoration:blur:{name}"));
    if option("enabled") == Some(0.) {
        return None;
    }
    Some(BlurStyle {
        passes: option("passes").map_or(DEFAULT.passes, |p| p.max(1.) as u32),
        offset: option("size").unwrap_or(DEFAULT.offset),
        noise: option("noise").unwrap_or(DEFAULT.noise),
        saturation: 1. + option("vibrancy").unwrap_or(0.),
        brightness: option("brightness").unwrap_or(DEFAULT.brightness),
        contrast: option("contrast").unwrap_or(DEFAULT.contrast),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximized_windows_reach_the_edges_or_keep_their_gaps() {
        let size = |w: f32, h: f32| gpui::size(px(w), px(h));
        let display = size(5120., 2160.);
        // Under a bar, to the edges.
        assert!(spans(size(5120., 2118.), display, 1.));
        assert!(spans(size(1920., 1238.), size(1440., 960.), 1.5));
        assert!(!spans(size(1900., 1260.), size(1440., 960.), 1.5));
        // Inside 4 px gaps and 2 px borders.
        assert!(!spans(size(5108., 2106.), display, 1.));
    }

    #[test]
    fn window_corners_are_read() {
        assert_eq!(inside_borders(24., [Some(2.), Some(0.)]), px(22.));
        assert_eq!(inside_borders(0., [Some(2.), None]), px(0.));
        let config = "window-rule {\n    geometry-corner-radius 12\n    clip-to-geometry true\n}\n\
                      window-rule {\n    match app-id=\"x\"\n    geometry-corner-radius 0\n}\n";
        assert_eq!(niri_radius(config), Some(12.));
        assert_eq!(niri_radius("layout {\n    gaps 4\n}\n"), None);
    }

    #[test]
    fn umbriel_settings_are_read() {
        let style = umbriel(
            "[appearance]\nborder_width = 2\n[appearance.blur]\nbrightness = 1.0\n\
             contrast = 1.0\nenabled = true\nnoise = 0.02\npasses = 3\nradius = 3\n\
             saturation = 1.25\n",
        )
        .unwrap();
        assert_eq!(style.passes, 3);
        assert_eq!(style.offset, 3.);
        assert_eq!(style.saturation, 1.25);
        assert_eq!(umbriel("[appearance.blur]\nenabled = false\n"), None);
        assert_eq!(umbriel("[appearance]\n"), Some(DEFAULT));
    }

    #[test]
    fn niri_reads_its_blur_block_not_window_rules() {
        let config = "window-rule {\n    blur true\n}\nblur {\n    passes 4\n    offset 2.5\n    \
                      noise 0.02 // grain\n    saturation 1.25\n}\nlayer-rule {\n    blur true\n}\n";
        let style = niri(config).unwrap();
        assert_eq!(style.passes, 4);
        assert_eq!(style.offset, 2.5);
        assert_eq!(style.saturation, 1.25);
        assert_eq!(niri("blur {\n    off\n}\n"), None);
        assert_eq!(niri("window-rule {\n    blur true\n}\n"), Some(DEFAULT));
    }
}
