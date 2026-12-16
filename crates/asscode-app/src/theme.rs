use anyhow::Result;
use gtk::gdk;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub struct Material {
    /// Mineral Glass optical model. The saved picker order predates this renderer.
    pub model: u32,
    pub name: &'static str,
    pub tint: &'static str,
    accent: &'static str,
    highlight: &'static str,
    light: bool,
}

pub const MATERIALS: &[Material] = &[
    Material { model: 3, name: "Black OpalGL", tint: "#202340", accent: "#87b6f8", highlight: "#ad87ec", light: false },
    Material {
        model: 0,
        name: "Classic Glass",
        tint: "#283748",
        accent: "#9abbec",
        highlight: "#c7ddf0",
        light: false,
    },
    Material { model: 1, name: "LiquidGL", tint: "#203b50", accent: "#83d0ed", highlight: "#9fe4dd", light: false },
    Material { model: 2, name: "Milky OpalGL", tint: "#e3e4ee", accent: "#375481", highlight: "#b992d4", light: true },
    Material { model: 4, name: "JadeGL", tint: "#b9d7cb", accent: "#245943", highlight: "#6cb99b", light: true },
    Material { model: 5, name: "PatinaGL", tint: "#264038", accent: "#84d4bc", highlight: "#cd8d63", light: false },
    Material { model: 6, name: "SapphireGL", tint: "#18294c", accent: "#97b5ff", highlight: "#8376e1", light: false },
    Material { model: 12, name: "RubyGL", tint: "#452232", accent: "#ffc2d4", highlight: "#e16c9a", light: false },
    Material { model: 7, name: "AmberGL", tint: "#503723", accent: "#ffcf8d", highlight: "#d88f42", light: false },
    Material {
        model: 8,
        name: "LabradoriteGL",
        tint: "#273a46",
        accent: "#90d5ea",
        highlight: "#89a4ed",
        light: false,
    },
    Material { model: 9, name: "ObsidianGL", tint: "#201e2a", accent: "#bcb0df", highlight: "#7f71a3", light: false },
    Material { model: 10, name: "FluoriteGL", tint: "#d2cfeb", accent: "#52397c", highlight: "#aa92d0", light: true },
    Material { model: 11, name: "AgateGL", tint: "#e0cdb3", accent: "#6c4420", highlight: "#ca9b62", light: true },
    Material { model: 13, name: "SlimeGL", tint: "#203b28", accent: "#b9ec8c", highlight: "#58bf75", light: false },
    Material { model: 14, name: "RiptideGL", tint: "#17394a", accent: "#85dfdb", highlight: "#52aacf", light: false },
    Material { model: 15, name: "RetroGL", tint: "#252d30", accent: "#acf0a0", highlight: "#6bbc7b", light: false },
];

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Appearance {
    pub material: usize,
    pub opacity: f64,
    /// Stored values stay compatible with the original manual options: 1 light, 2 dark.
    pub contrast: u32,
    pub motion: bool,
    /// The side panel is folded away (logo button in the title bar, or F9).
    pub side_panel_hidden: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self { material: 0, opacity: 72.0, contrast: 1, motion: true, side_panel_hidden: false }
    }
}

impl Appearance {
    pub fn load(root: &Path) -> Result<Self> {
        match fs::read(root.join("desktop-appearance.json")) {
            Ok(bytes) => {
                let mut value: Self = serde_json::from_slice(&bytes)?;
                value.material = value.material.min(MATERIALS.len() - 1);
                value.opacity = value.opacity.clamp(35.0, 100.0);
                // Retire Automatic (0) to fixed light text. Serde ignores the old glass flag.
                value.contrast = value.contrast.clamp(1, 2);
                Ok(value)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let path = root.join("desktop-appearance.json");
        let temp = root.join(format!(".desktop-appearance-{}.json", std::process::id()));
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?;
        let result = (|| -> Result<()> {
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            fs::rename(&temp, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

/// Icons AssCode needs even when the desktop's icon theme lacks them (some themes have no `pan-down-symbolic`,
/// which leaves every dropdown without its arrow, and do not fall back to hicolor for the app's own icon). GTK uses
/// these only when the theme has no icon of that name.
const FALLBACK_ICONS: [(&str, &str); 2] = [
    (
        "pan-down-symbolic.svg",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M3.5 6h9L8 11z"/></svg>"##,
    ),
    ("org.asscode.Desktop.svg", include_str!("../assets/asscode.svg")),
];

fn install_fallback_icons(display: &gdk::Display) {
    let dir = gtk::glib::user_cache_dir().join("asscode/icons");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, svg) in FALLBACK_ICONS {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(svg) {
            let _ = std::fs::write(&path, svg);
        }
    }
    gtk::IconTheme::for_display(display).add_search_path(&dir);
}

pub fn install(display: &gdk::Display) -> gtk::CssProvider {
    install_fallback_icons(display);
    // GTK 4.24 can request compositor blur from a theme or the user's gtk.css
    // even when our own stylesheet doesn't. Opt out only for AssCode widgets.
    if gtk::check_version(4, 24, 0).is_none() {
        let opaque = gtk::CssProvider::new();
        opaque.load_from_data("window.asscode, window.asscode * { backdrop-filter: none; }");
        gtk::style_context_add_provider_for_display(display, &opaque, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
    }
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    provider
}

pub fn apply(provider: &gtk::CssProvider, appearance: &Appearance) {
    provider.load_from_data(&stylesheet(appearance));
}

/// AssCode's stylesheet for an appearance.
pub fn stylesheet(appearance: &Appearance) -> String {
    let material = &MATERIALS[appearance.material];
    let light_surface = appearance.contrast == 2;
    let (ink, secondary, neutral, surface, edge) = if light_surface {
        ("#152338", "#36475e", "#edf1f8", "#f4f6fc", "#334967")
    } else {
        ("#f3f7ff", "#c1cde1", "#141a27", "#1b263b", "#99aacc")
    };
    let tint = if light_surface == material.light { material.tint } else { neutral };
    let accent = if light_surface == material.light {
        material.accent
    } else if light_surface {
        "#365787"
    } else {
        "#a2c7ff"
    };
    // Only the panels above the shader are translucent. Keep the chosen ink
    // readable on an opposing material without switching its colour.
    let strength = appearance.opacity / 100.;
    let base = if light_surface != material.light {
        0.54
    } else if light_surface {
        0.34
    } else {
        0.20
    };
    let card = base + 0.28 * strength;
    let controls = 0.72 + 0.20 * strength;
    let sheen = format!(
        "linear-gradient(140deg, alpha({}, 0.20), alpha({}, 0.06) 52%, transparent 76%)",
        material.highlight, accent
    );
    format!(
        r#"
window.asscode {{
    color: {ink};
    background-image: {sheen};
    background-color: {tint};
    border-radius: 15px;
}}
.asscode headerbar {{ background: alpha({surface}, 0.74); border-bottom: 1px solid alpha({edge}, 0.26); color: {ink}; }}
.asscode .mineral-workspace {{
    background: linear-gradient(to bottom, alpha({neutral}, 0.86), alpha({neutral}, 0.68) 76px,
        transparent 125px, transparent 82%, alpha({neutral}, 0.82) 95%);
}}
.asscode .sidebar {{ background: alpha({surface}, 0.62); border-right: 1px solid alpha({edge}, 0.24); }}
.asscode .material-card {{ background: alpha({surface}, {card:.2}); border: 1px solid alpha({edge}, 0.29); border-radius: 12px; }}
.asscode .material-card .material-card {{ background: alpha({surface}, 0.14); }}
.asscode .mineral-controls {{ background: alpha({surface}, {controls:.2}); padding: 20px; }}
.asscode list, .asscode scrolledwindow, .asscode textview, .asscode textview text {{ background-color: transparent; color: {ink}; }}
.asscode list row {{ border-radius: 8px; padding: 6px 9px; margin: 2px 3px; color: {ink}; }}
.asscode list row:hover {{ background: alpha({accent}, 0.12); }}
.asscode list row:selected {{ background: alpha({accent}, 0.24); color: {ink}; }}
.asscode entry, .asscode spinbutton, .asscode dropdown button, .asscode button {{
    color: {ink}; background-color: alpha({neutral}, 0.52);
    border: 1px solid alpha({edge}, 0.30); border-radius: 8px;
}}
/* A desktop theme's white button gradient otherwise covers the material
   and makes light ink invisible. Scope this below the native title bar. */
.asscode .mineral-workspace button, .asscode .mineral-workspace entry {{
    background-image: none; text-shadow: none; box-shadow: none;
}}
.asscode .sidebar button {{ min-height: 23px; padding: 3px 8px; }}
.asscode .mineral-workspace scale value {{ color: {ink}; }}
.asscode button:checked, .asscode button.suggested-action {{
    background-color: alpha({accent}, 0.22); border-color: alpha({accent}, 0.60); color: {ink};
}}
.asscode button:hover {{ border-color: alpha({accent}, 0.74); }}
.asscode entry:focus-visible, .asscode button:focus-visible {{ outline: 2px solid {accent}; outline-offset: -2px; }}
.asscode button:disabled {{ opacity: 0.45; }}
/* Minimize, maximize and close belong to the desktop theme (some draw them as background images and hide the
   icon): no AssCode colour, border or shadow on them, and never the `background` shorthand above, which would wipe
   the theme's images and leave blank boxes. */
.asscode windowcontrols button, .asscode windowcontrols button:hover, .asscode windowcontrols button:checked {{
    background-color: transparent; border-color: transparent; box-shadow: none; outline: none;
}}
/* The title bar's "work in progress" bar. */
.asscode progressbar#working trough {{ min-height: 6px; background-color: alpha({edge}, 0.22); border-radius: 3px; }}
.asscode progressbar#working progress {{ min-height: 6px; background-color: {accent}; border-radius: 3px; }}
.asscode button.logo-button {{ padding: 3px 7px; min-height: 0; border: 1px solid alpha({edge}, 0.55); }}
.asscode popover > contents {{ color: {ink}; background: {surface}; border: 1px solid alpha({edge}, 0.50); }}
.asscode textview text selection, .asscode entry selection {{ background: alpha({accent}, 0.35); color: {ink}; }}
.asscode dropdown arrow {{ -gtk-icon-source: -gtk-icontheme("pan-down-symbolic"); min-width: 16px; min-height: 16px; color: {ink}; opacity: 0.85; }}
.asscode progressbar trough {{ background: alpha({neutral}, 0.60); border-radius: 5px; }}
.asscode progressbar progress, .asscode scale highlight {{ background: {accent}; border-radius: 5px; }}
.asscode .muted {{ color: {secondary}; }}
.asscode .heading {{ font-size: 23px; font-weight: 750; }}
.asscode .eyebrow {{ font-size: 11px; font-weight: 700; letter-spacing: 0.10em; color: {secondary}; }}
.asscode .detail-title {{ font-size: 16px; font-weight: 700; }}
.asscode .error-notice {{ color: {}; font-weight: 700; }}
"#,
        if light_surface { "#912e32" } else { "#ffb5bc" }
    )
}

#[cfg(test)]
mod stylesheet_tests {
    use super::*;

    /// Desktop themes may draw minimize, maximize and close as background images (MacTahoe does, hiding their icons):
    /// AssCode never sets the `background` shorthand on buttons (it would wipe those images and leave blank boxes) and
    /// keeps its colours off the window controls. Checked for every material and both manual text choices.
    #[test]
    fn window_controls_keep_the_desktop_themes_look() {
        for material in 0..MATERIALS.len() {
            for contrast in 1..=2 {
                let appearance = Appearance { material, contrast, ..Appearance::default() };
                let css = stylesheet(&appearance);
                assert!(!css.contains("backdrop-filter"), "the desktop must not supply the material");
                for rule in css.split('}') {
                    let Some((selector, body)) = rule.split_once('{') else { continue };
                    if selector.contains("button") {
                        assert!(!body.contains("background:"), "`background` shorthand on buttons: {selector}");
                    }
                }
                assert!(css.contains(".asscode windowcontrols button"), "window controls are left to the theme");
            }
        }
    }

    #[test]
    fn older_profiles_keep_their_manual_text_choice_and_drop_desktop_glass() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("desktop-appearance.json");
        for (old, expected) in [(0, 1), (1, 1), (2, 2)] {
            fs::write(&path, format!(r#"{{"material":4,"glass":true,"contrast":{old},"motion":false}}"#)).unwrap();
            let prefs = Appearance::load(root.path()).unwrap();
            assert_eq!(prefs.contrast, expected);
            assert!(!prefs.motion);
            assert_eq!(MATERIALS[prefs.material].name, "JadeGL");
            prefs.save(root.path()).unwrap();
            let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert!(saved.get("glass").is_none());
            assert_eq!(saved["contrast"], expected);
        }
    }
}
