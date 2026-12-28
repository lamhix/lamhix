//! Colours: dark or light (or whichever the system uses), with one accent colour.
//!
//! Views read the current palette with [`get`] while they draw; [`apply`] picks it from the
//! settings and the system's appearance, at start, after settings change and when the
//! system switches between light and dark.

use std::sync::RwLock;

use gpui::{App, WindowAppearance};

/// Every colour the views use, as 0xRRGGBB or 0xRRGGBBAA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    /// Translucent so the blurred desktop shows through (acrylic on Windows 11).
    pub panel: u32,
    pub panel_solid: u32,
    pub border: u32,
    pub divider: u32,
    pub footer: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub selected: u32,
    pub selected_border: u32,
    pub hover: u32,
    pub selection: u32,
    pub tile: u32,
    pub keycap: u32,
    pub fast: u32,
    pub warn: u32,
    pub warn_soft: u32,
    pub warn_border: u32,
    /// Text that came in, and behind it.
    pub added: u32,
    pub added_soft: u32,
    /// Text that was taken out, and behind it.
    pub removed: u32,
    pub removed_soft: u32,
    /// Behind a dialog, over the rest of the window.
    pub scrim: u32,
    /// The three circles of the Lamhix mark, small to large.
    pub mark: [u32; 3],
}

/// An accent: its name in settings (`lamhix_core::preferences::ACCENTS`) and tones (base,
/// light for dark mode, deep for light mode).
pub struct Accent {
    pub id: &'static str,
    base: u32,
    light: u32,
    deep: u32,
}

pub const ACCENTS: &[Accent] = &[
    Accent {
        id: "olive",
        base: 0xaab783,
        light: 0xc3cd9e,
        deep: 0x5f6d2e,
    },
    Accent {
        id: "blue",
        base: 0x6f9fe0,
        light: 0xa9c6f0,
        deep: 0x2a5ea8,
    },
    Accent {
        id: "purple",
        base: 0xa48ae0,
        light: 0xc8b8f2,
        deep: 0x6342b0,
    },
    Accent {
        id: "rose",
        base: 0xe08aa2,
        light: 0xf2bccb,
        deep: 0xa83a5a,
    },
    Accent {
        id: "teal",
        base: 0x5fc0b0,
        light: 0x9edfd4,
        deep: 0x1d7a6c,
    },
    Accent {
        id: "amber",
        base: 0xe0b45f,
        light: 0xf2d49a,
        deep: 0x96650f,
    },
];

/// Greys: olive keeps the warm olive-tinted ones it was designed with, other accents get
/// neutral ones.
struct Neutrals {
    panel: u32,
    panel_solid: u32,
    text: u32,
    muted: u32,
    faint: u32,
    tile: u32,
}

const DARK_OLIVE: Neutrals = Neutrals {
    panel: 0x121410,
    panel_solid: 0x1a1d15,
    text: 0xeef0e4,
    muted: 0x8e937c,
    faint: 0x5f6352,
    tile: 0x23271b,
};
const DARK_GREY: Neutrals = Neutrals {
    panel: 0x131416,
    panel_solid: 0x1b1c1f,
    text: 0xececef,
    muted: 0x8f9199,
    faint: 0x5f6168,
    tile: 0x25262a,
};
const LIGHT_OLIVE: Neutrals = Neutrals {
    panel: 0xf6f7f0,
    panel_solid: 0xf1f2e9,
    text: 0x1c1e17,
    muted: 0x5c6150,
    faint: 0x8a8e7c,
    tile: 0xe4e6d9,
};
const LIGHT_GREY: Neutrals = Neutrals {
    panel: 0xf6f6f8,
    panel_solid: 0xf1f1f4,
    text: 0x1b1c1f,
    muted: 0x5d6068,
    faint: 0x8b8e96,
    tile: 0xe4e5e9,
};

/// `rgb` with an alpha byte.
const fn alpha(rgb: u32, a: u8) -> u32 {
    (rgb << 8) | a as u32
}

impl Palette {
    pub fn new(dark: bool, accent: &str) -> Self {
        let accent = ACCENTS
            .iter()
            .find(|a| a.id == accent)
            .unwrap_or(&ACCENTS[0]);
        let olive = accent.id == "olive";
        if dark {
            let n = if olive { DARK_OLIVE } else { DARK_GREY };
            Self {
                dark,
                panel: alpha(n.panel, 0xeb),
                panel_solid: n.panel_solid,
                border: 0xffffff17,
                divider: 0xffffff0d,
                footer: 0xffffff05,
                text: n.text,
                muted: n.muted,
                faint: n.faint,
                accent: accent.light,
                selected: alpha(accent.base, 0x1f),
                selected_border: alpha(accent.base, 0x2b),
                hover: 0xffffff08,
                selection: alpha(accent.base, 0x55),
                tile: n.tile,
                keycap: 0xffffff0d,
                fast: accent.base,
                warn: 0xe0a96a,
                warn_soft: 0xe0a96a1c,
                warn_border: 0xe0a96a33,
                added: 0x9ad29a,
                added_soft: 0x6fbf6f2e,
                removed: 0xec9a93,
                removed_soft: 0xe0665c2e,
                scrim: 0x00000055,
                mark: [accent.base, accent.light, 0xeef1de],
            }
        } else {
            let n = if olive { LIGHT_OLIVE } else { LIGHT_GREY };
            Self {
                dark,
                panel: alpha(n.panel, 0xeb),
                panel_solid: n.panel_solid,
                border: 0x0000001a,
                divider: 0x00000012,
                footer: 0x00000006,
                text: n.text,
                muted: n.muted,
                faint: n.faint,
                accent: accent.deep,
                selected: alpha(accent.base, 0x2e),
                selected_border: alpha(accent.base, 0x55),
                hover: 0x0000000a,
                selection: alpha(accent.base, 0x66),
                tile: n.tile,
                keycap: 0x0000000f,
                fast: accent.deep,
                warn: 0xa8621c,
                warn_soft: 0xe0a96a2e,
                warn_border: 0xc0803a55,
                added: 0x1f7a34,
                added_soft: 0x4fb0622e,
                removed: 0xb3322a,
                removed_soft: 0xe0665c2e,
                scrim: 0x00000033,
                mark: [accent.light, accent.base, accent.deep],
            }
        }
    }
}

static CURRENT: RwLock<Palette> = RwLock::new(Palette {
    dark: true,
    panel: 0x121410eb,
    panel_solid: 0x1a1d15,
    border: 0xffffff17,
    divider: 0xffffff0d,
    footer: 0xffffff05,
    text: 0xeef0e4,
    muted: 0x8e937c,
    faint: 0x5f6352,
    accent: 0xc3cd9e,
    selected: 0xaab7831f,
    selected_border: 0xaab7832b,
    hover: 0xffffff08,
    selection: 0xaab78355,
    tile: 0x23271b,
    keycap: 0xffffff0d,
    fast: 0xaab783,
    warn: 0xe0a96a,
    warn_soft: 0xe0a96a1c,
    warn_border: 0xe0a96a33,
    added: 0x9ad29a,
    added_soft: 0x6fbf6f2e,
    removed: 0xec9a93,
    removed_soft: 0xe0665c2e,
    scrim: 0x00000055,
    mark: [0xaab783, 0xc3cd9e, 0xeef1de],
});

/// The palette to draw with now.
pub fn get() -> Palette {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

/// Whether `mode` ("system", "dark", "light") means dark, given the system's appearance.
pub fn is_dark(mode: &str, system: WindowAppearance) -> bool {
    match mode {
        "dark" => true,
        "light" => false,
        _ => matches!(
            system,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

/// Pick the palette from the settings and the system's appearance; true if it changed
/// (the caller redraws).
pub fn apply(cx: &App) -> bool {
    let settings = crate::config::get(cx);
    let dark = is_dark(&settings.theme, cx.window_appearance());
    let palette = Palette::new(dark, &settings.accent);
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if *current == palette {
        return false;
    }
    *current = palette;
    log::info!(
        "theme: {}, {}",
        if dark { "dark" } else { "light" },
        settings.accent
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_original_olive() {
        assert_eq!(get(), Palette::new(true, "olive"));
        // Unknown accents fall back to olive.
        assert_eq!(Palette::new(false, "nope"), Palette::new(false, "olive"));
    }

    #[test]
    fn every_accent_in_settings_has_tones() {
        for (id, _) in lamhix_core::preferences::ACCENTS {
            assert!(ACCENTS.iter().any(|a| a.id == *id), "{id}");
        }
        assert_eq!(ACCENTS.len(), lamhix_core::preferences::ACCENTS.len());
    }

    #[test]
    fn modes() {
        assert!(is_dark("dark", WindowAppearance::Light));
        assert!(!is_dark("light", WindowAppearance::Dark));
        assert!(is_dark("system", WindowAppearance::Dark));
        assert!(!is_dark("system", WindowAppearance::Light));
        assert!(!is_dark("", WindowAppearance::Light));
    }

    #[test]
    fn light_text_is_dark() {
        for accent in ACCENTS {
            let light = Palette::new(false, accent.id);
            assert!(light.text < 0x404040 && !light.dark);
            assert!(Palette::new(true, accent.id).text > 0xc0c0c0);
        }
    }
}
