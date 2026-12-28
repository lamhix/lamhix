//! Conversations as they are kept on the disk, the latest first.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Turn;
use super::commands::AiCommand;

/// Older ones are let go.
pub const MOST: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub instructions: String,
    pub turns: Vec<Turn>,
    /// The command it began with, and the text that was selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<(AiCommand, String)>,
    /// The id of the provider that was asked last.
    #[serde(default)]
    pub provider: Option<String>,
    /// The model that answered last, and how hard it thought, as shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

pub fn load(path: &Path) -> Vec<Saved> {
    let Ok(json) = std::fs::read(path) else {
        return Vec::new();
    };
    let read: Result<Vec<Saved>, _> = serde_json::from_slice(&json);
    read.map(|mut chats| {
        chats.retain(|chat| !chat.turns.is_empty());
        chats.truncate(MOST);
        chats
    })
    .unwrap_or_else(|err| {
        log::warn!("{} is damaged: {err}", path.display());
        let _ = std::fs::rename(path, path.with_extension("damaged.json"));
        Vec::new()
    })
}

/// Without any, the file goes.
pub fn save(path: &Path, chats: &[Saved]) -> anyhow::Result<()> {
    if chats.is_empty() {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        crate::make_private(folder)?;
    }
    let chats = &chats[..chats.len().min(MOST)];
    Ok(crate::replace_file(path, &serde_json::to_vec(chats)?)?)
}

/// What a conversation is called: the first line that was said.
pub fn title<'a>(command: Option<&'a (AiCommand, String)>, turns: &'a [Turn]) -> &'a str {
    if let Some((command, _)) = command {
        return &command.title;
    }
    let said = turns.first().map_or("", |turn| turn.text.trim());
    match said.lines().next() {
        Some(line) if !line.is_empty() => line,
        _ => "New chat",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn come_back_as_they_were() {
        let folder = std::env::temp_dir().join(format!("lamhix-chats-{}", std::process::id()));
        let path = folder.join("chats.json");
        let chat = |said: &str| Saved {
            instructions: "Be brief.".into(),
            turns: vec![Turn::mine(said), Turn::theirs("Because.")],
            command: None,
            provider: Some("ollama".into()),
            model: None,
        };
        let many: Vec<Saved> = (0..MOST + 5).map(|n| chat(&format!("why {n}"))).collect();
        save(&path, &many).unwrap();
        assert_eq!(load(&path), many[..MOST]);
        save(&path, &[]).unwrap();
        assert!(!path.exists() && load(&path).is_empty());
        std::fs::write(&path, "{").unwrap();
        assert!(load(&path).is_empty() && !path.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn are_called_by_their_first_line() {
        assert_eq!(
            title(None, &[Turn::mine("\n why is it blue\nand so")]),
            "why is it blue"
        );
        assert_eq!(title(None, &[]), "New chat");
    }
}
