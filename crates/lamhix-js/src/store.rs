//! What an extension remembers between uses: `lamhix.storage`, one JSON file in its folder.

use std::path::PathBuf;

/// The file, in the extension's folder.
pub const FILE: &str = "storage.json";

/// Notes and settings, not a database.
const MOST: usize = 1024 * 1024;

pub struct Store(PathBuf);

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// The JSON object kept, or an empty one. A file that is damaged is set aside, so
    /// saving doesn't write over what may still be read by hand.
    pub fn load(&self) -> String {
        let Ok(text) = std::fs::read_to_string(&self.0) else {
            return "{}".into();
        };
        if serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text).is_ok() {
            return text;
        }
        std::fs::rename(&self.0, self.0.with_extension("damaged.json")).ok();
        "{}".into()
    }

    pub fn save(&self, json: &str) -> Result<(), String> {
        if json.len() > MOST {
            return Err("an extension can keep up to 1 MB".into());
        }
        lamhix_core::replace_file(&self.0, json.as_bytes())
            .map_err(|err| format!("could not save: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_it_is_given_up_to_a_limit() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join(FILE));
        assert_eq!(store.load(), "{}");
        store.save(r#"{"a":1}"#).unwrap();
        assert_eq!(store.load(), r#"{"a":1}"#);
        assert!(store.save(&"x".repeat(MOST + 1)).is_err());
        assert_eq!(store.load(), r#"{"a":1}"#);
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{\"a\":").unwrap();
        assert_eq!(Store::new(dir.path().join(FILE)).load(), "{}");
        assert!(dir.path().join("storage.damaged.json").is_file());
    }
}
