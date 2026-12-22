//! This computer's key and the devices it is paired with, kept in one file.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

pub type Key = [u8; 32];

/// A paired device. Its id is its public key, in hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// "windows", "macos" or "linux".
    pub os: String,
    /// Where it was last, to try first: "192.168.1.20:25816".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct File {
    /// Private; never leaves this computer.
    key: String,
    devices: Vec<Device>,
}

pub(crate) struct Store {
    path: PathBuf,
    pub private: Key,
    pub public: Key,
    pub devices: Vec<Device>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

pub(crate) fn key_of(id: &str) -> Option<Key> {
    unhex(id)?.try_into().ok()
}

/// The public half of a private key.
fn public_of(private: &Key) -> Key {
    use snow::resolvers::{CryptoResolver as _, DefaultResolver};
    let mut dh = DefaultResolver
        .resolve_dh(&snow::params::DHChoice::Curve25519)
        .expect("built in");
    dh.set(private);
    dh.pubkey().try_into().expect("32 bytes")
}

impl Store {
    /// Load `path`. A new key is made when there is none; it is only written once a device
    /// is paired.
    pub fn load(path: PathBuf) -> Result<Self> {
        let (private, devices) = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let file: File = serde_json::from_str(&text)
                    .with_context(|| format!("{} is damaged", path.display()))?;
                let key = key_of(&file.key)
                    .with_context(|| format!("{} has no usable key", path.display()))?;
                (key, file.devices)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let mut key = Key::default();
                getrandom::fill(&mut key).map_err(|err| anyhow::anyhow!("no random key: {err}"))?;
                (key, Vec::new())
            }
            Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
        };
        Ok(Self {
            public: public_of(&private),
            path,
            private,
            devices: devices
                .into_iter()
                .filter(|device| key_of(&device.id).is_some())
                .collect(),
        })
    }

    pub fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File {
            key: hex(&self.private),
            devices: self.devices.clone(),
        };
        let tmp = self.path.with_extension("json.tmp");
        write_private(&tmp, &serde_json::to_vec_pretty(&file)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn device(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|device| device.id == id)
    }
}

/// Write a file only this user can read (on Windows, the folder sees to that).
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
        // One left from before keeps its permissions otherwise.
        let _ = std::fs::remove_file(path);
    }
    options.open(path)?.write_all(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_and_devices_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let mut store = Store::load(path.clone()).unwrap();
        assert!(!path.exists());
        store.devices.push(Device {
            id: hex(&[7; 32]),
            name: "Mac".into(),
            os: "macos".into(),
            address: None,
        });
        store.save().unwrap();
        let again = Store::load(path.clone()).unwrap();
        assert_eq!(again.private, store.private);
        assert_eq!(again.public, store.public);
        assert_eq!(again.devices, store.devices);

        // A damaged file is an error, not a new key in its place.
        std::fs::write(&path, "{").unwrap();
        assert!(Store::load(path).is_err());
    }

    #[test]
    fn hex_reads_only_hex() {
        assert_eq!(unhex(&hex(&[0, 15, 255])), Some(vec![0, 15, 255]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("éa"), None);
        assert_eq!(key_of("00ff"), None);
    }
}
