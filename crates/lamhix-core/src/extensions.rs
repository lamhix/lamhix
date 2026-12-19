//! Extensions: features you turn on in settings, so the launcher shows only what you use.
//! Their switches live in the `[extensions]` table of settings.toml.

use crate::items::{Action, Glyph, Item};

pub struct Extension {
    /// Key in `[extensions]`, e.g. `prayer = true`.
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub glyph: &'static str,
    /// What to type once it is on.
    pub try_it: &'static str,
    /// Words that show a "turn it on" row while it is off.
    pub hints: &'static [&'static str],
}

pub const PRAYER: &str = "prayer";

pub const ALL: &[Extension] = &[Extension {
    id: PRAYER,
    title: "Prayer Times",
    description: "Prayer times, the Qibla direction and the Hijri date, worked out on your \
                  computer.",
    glyph: "🕌",
    try_it: "prayer, مواعيد الصلاة, qibla, hijri",
    hints: &[
        "prayer",
        "prayers",
        "prayer times",
        "salah",
        "salat",
        "namaz",
        "adhan",
        "athan",
        "qibla",
        "hijri",
        "صلاه",
        "الصلاه",
        "مواعيد الصلاه",
        "اوقات الصلاه",
        "اذان",
        "قبله",
        "القبله",
        "هجري",
    ],
}];

pub fn get(id: &str) -> Option<&'static Extension> {
    ALL.iter().find(|e| e.id == id)
}

/// While an extension is off, its words show one row that opens settings to turn it on.
pub fn hint(query: &str, is_on: impl Fn(&str) -> bool) -> Option<Item> {
    let q = crate::layouts::normalize_arabic(&query.trim().to_lowercase());
    let ext = ALL
        .iter()
        .find(|e| !is_on(e.id) && e.hints.contains(&q.as_str()))?;
    Some(
        Item::new(
            format!("ext:{}", ext.id),
            format!("Turn on {}", ext.title),
            Action::Run(crate::commands::Command::OpenSettings(Some(ext.id))),
        )
        .subtitle(format!(
            "{} It's an extension; turn it on in settings.",
            ext.description
        ))
        .kind("Extension")
        .glyph(Glyph::Text(ext.glyph.into())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_only_while_off() {
        let row = hint("مواعيد الصلاة", |_| false).expect("a hint");
        assert_eq!(row.title, "Turn on Prayer Times");
        assert!(hint("prayer", |_| true).is_none());
        assert!(hint("pray", |_| false).is_none());
    }
}
