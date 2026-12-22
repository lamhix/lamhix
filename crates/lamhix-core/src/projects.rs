//! Folders recently opened in code editors: VS Code (and Cursor, VSCodium, Windsurf) and
//! Zed. The best few show with other results; `p ` searches projects only. Enter opens
//! the folder in the editor it was opened in.

use std::path::{Path, PathBuf};

use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

pub const PREFIX: &str = "p ";
const IN_RESULTS: usize = 3;
/// Projects rank a little below apps and commands that match as well.
const PENALTY: f32 = 15.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    VsCode,
    Cursor,
    VsCodium,
    Windsurf,
    Zed,
}

impl Editor {
    pub fn name(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Cursor => "Cursor",
            Self::VsCodium => "VSCodium",
            Self::Windsurf => "Windsurf",
            Self::Zed => "Zed",
        }
    }

    /// The editor whose app is called this.
    pub fn of_app(app: &str) -> Option<Self> {
        Some(match app {
            "Visual Studio Code" => Self::VsCode,
            "Cursor" => Self::Cursor,
            "VSCodium" => Self::VsCodium,
            "Windsurf" => Self::Windsurf,
            "Zed" => Self::Zed,
            _ => return None,
        })
    }

    /// The URL scheme each registers: `<scheme>://file/<path>` opens the folder.
    fn scheme(self) -> &'static str {
        match self {
            Self::VsCode => "vscode",
            Self::Cursor => "cursor",
            Self::VsCodium => "vscodium",
            Self::Windsurf => "windsurf",
            Self::Zed => "zed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The folder, with the platform's separators.
    pub path: String,
    pub editor: Editor,
}

impl Project {
    pub fn name(&self) -> &str {
        self.path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.path)
    }

    fn url(&self) -> String {
        let path = self.path.replace('\\', "/");
        let path = path.trim_start_matches('/');
        format!("{}://file/{}", self.editor.scheme(), encode_path(path))
    }
}

/// Percent-encode a path for a URL, keeping `/` and the drive's `:`.
fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Every editor's recent folders that still exist, most recent first within an editor.
/// The same folder in two editors shows once, for the first editor.
pub fn load_all() -> Vec<Project> {
    let mut all = Vec::new();
    if let Some(config) = dirs::config_dir() {
        for (editor, folder) in [
            (Editor::VsCode, "Code"),
            (Editor::Cursor, "Cursor"),
            (Editor::VsCodium, "VSCodium"),
            (Editor::Windsurf, "Windsurf"),
        ] {
            let db = config.join(folder).join("User/globalStorage/state.vscdb");
            if db.is_file() {
                all.extend(
                    read_db(&db, VSCODE_QUERY, vscode_paths)
                        .into_iter()
                        .map(|path| Project { path, editor }),
                );
            }
        }
    }
    for db in zed_dbs() {
        all.extend(
            read_db(&db, ZED_QUERY, zed_paths)
                .into_iter()
                .map(|path| Project {
                    path,
                    editor: Editor::Zed,
                }),
        );
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| Path::new(&p.path).is_dir() && seen.insert(p.path.to_lowercase()));
    all
}

const VSCODE_QUERY: &str =
    "SELECT value FROM ItemTable WHERE key = 'history.recentlyOpenedPathsList'";
const ZED_QUERY: &str = "SELECT paths FROM workspaces \
     WHERE paths IS NOT NULL AND paths != '' AND remote_connection_id IS NULL \
     ORDER BY timestamp DESC";

/// Zed keeps one database per release channel: `<data>/Zed/db/0-stable/db.sqlite`.
fn zed_dbs() -> Vec<PathBuf> {
    let Some(data) = dirs::data_local_dir() else {
        return Vec::new();
    };
    let base = if cfg!(target_os = "macos") {
        dirs::home_dir().map(|h| h.join("Library/Application Support/Zed"))
    } else if cfg!(target_os = "windows") {
        Some(data.join("Zed"))
    } else {
        Some(data.join("zed"))
    };
    let Some(Ok(entries)) = base.map(|b| std::fs::read_dir(b.join("db"))) else {
        return Vec::new();
    };
    let mut dbs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("db.sqlite"))
        .filter(|p| p.is_file())
        .collect();
    // 0-stable before 0-preview.
    dbs.sort_by_key(|p| !p.to_string_lossy().contains("stable"));
    dbs
}

/// Run `query` on a copy of `db` (the editor may hold it open) and turn each text value
/// into paths.
fn read_db(db: &Path, query: &str, paths: fn(&str) -> Vec<String>) -> Vec<String> {
    let result = (|| -> anyhow::Result<Vec<String>> {
        let dir = tempfile_dir()?;
        let copy = dir.join("lamhix-projects.sqlite");
        std::fs::copy(db, &copy)?;
        // A write-ahead log holds the newest changes until the editor checkpoints it.
        let wal = db.with_extension(format!(
            "{}-wal",
            db.extension().and_then(|e| e.to_str()).unwrap_or_default()
        ));
        let wal_copy = dir.join("lamhix-projects.sqlite-wal");
        let _ = std::fs::remove_file(&wal_copy);
        if wal.is_file() {
            std::fs::copy(&wal, &wal_copy)?;
        }
        let out = {
            let conn = rusqlite::Connection::open(&copy)?;
            let mut statement = conn.prepare(query)?;
            // VS Code stores the value as text or as a blob of UTF-8.
            let rows = statement.query_map([], |row| {
                Ok(match row.get_ref(0)? {
                    rusqlite::types::ValueRef::Text(t) | rusqlite::types::ValueRef::Blob(t) => {
                        String::from_utf8_lossy(t).into_owned()
                    }
                    _ => String::new(),
                })
            })?;
            rows.flatten().flat_map(|text| paths(&text)).collect()
        };
        let _ = std::fs::remove_file(&copy);
        let _ = std::fs::remove_file(&wal_copy);
        Ok(out)
    })();
    result.unwrap_or_else(|err| {
        log::warn!("recent projects in {}: {err:#}", db.display());
        Vec::new()
    })
}

fn tempfile_dir() -> anyhow::Result<PathBuf> {
    let dir = std::env::temp_dir().join("lamhix");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `{"entries":[{"folderUri":"file:///c%3A/src/app"},{"fileUri":…}]}` to folder paths.
fn vscode_paths(json: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    value["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["folderUri"].as_str())
        .filter_map(file_uri_to_path)
        .collect()
}

/// Zed stores a workspace's folders one per line.
fn zed_paths(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// `file:///c%3A/src/my%20app` to `c:\src\my app` (Windows) or `/src/my app`.
fn file_uri_to_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            decoded.push(byte);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    // "/c:/src" is a Windows drive path.
    let drive = path.as_bytes().get(2) == Some(&b':') && path.starts_with('/');
    Some(if drive {
        path[1..].replace('/', "\\")
    } else {
        path
    })
}

pub fn item(project: &Project) -> Item {
    let shown = match dirs::home_dir().map(|h| h.to_string_lossy().into_owned()) {
        Some(home) if project.path.starts_with(&home) => {
            format!("~{}", &project.path[home.len()..])
        }
        _ => project.path.clone(),
    };
    Item::new(
        format!("project:{}", project.path),
        project.name(),
        Action::Open(project.url()),
    )
    .subtitle(format!("{shown} · {}", project.editor.name()))
    .kind("Project")
    .glyph(Glyph::Text("{ }".into()))
    .highlighted()
}

fn scored(
    searcher: &mut Searcher,
    query: &str,
    projects: &[Project],
    frecency: &Frecency,
    now: u64,
) -> Vec<(usize, f32)> {
    if query.trim().is_empty() {
        // Most recent first, as the editors keep them.
        return (0..projects.len()).map(|i| (i, 0.)).collect();
    }
    let mut scored: Vec<(usize, f32)> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let id = format!("project:{}", p.path);
            searcher
                .score(query, [p.name()], &id, frecency, now)
                .map(|score| (i, score))
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored
}

/// Project rows for a query that starts with [`PREFIX`]; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    projects: &[Project],
    frecency: &Frecency,
    now: u64,
) -> Option<Vec<Item>> {
    let rest = query.trim_start().strip_prefix(PREFIX)?.trim();
    if projects.is_empty() {
        return Some(vec![
            Item::new(
                "project:none",
                "No recent projects found",
                Action::SetQuery(query.into()),
            )
            .subtitle("Folders opened in VS Code, Cursor, VSCodium, Windsurf or Zed show here")
            .kind("Project")
            .glyph(Glyph::Text("{ }".into())),
        ]);
    }
    Some(
        scored(searcher, rest, projects, frecency, now)
            .into_iter()
            .take(80)
            .map(|(i, _)| item(&projects[i]))
            .collect(),
    )
}

/// The few best projects for the normal results: names that start with what was typed.
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    projects: &[Project],
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    let query = query.trim();
    if query.chars().count() < 3 {
        return Vec::new();
    }
    let lower = query.to_lowercase();
    scored(searcher, query, projects, frecency, now)
        .into_iter()
        .filter(|(i, _)| projects[*i].name().to_lowercase().contains(&lower))
        .take(IN_RESULTS)
        .map(|(i, score)| (item(&projects[i]), score - PENALTY))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<Project> {
        vec![
            Project {
                path: "/src/lamhix".into(),
                editor: Editor::Zed,
            },
            Project {
                path: "/src/zed".into(),
                editor: Editor::VsCode,
            },
            Project {
                path: "C:\\work\\my app".into(),
                editor: Editor::VsCode,
            },
        ]
    }

    #[test]
    fn reads_vscode_history() {
        let json = r#"{"entries":[{"folderUri":"file:///c%3A/Users/me/my%20app"},{"fileUri":"file:///c%3A/x.txt"},{"folderUri":"file:///home/me/code"},{"folderUri":"vscode-remote://ssh/x"}]}"#;
        let expected = vec![
            "c:\\Users\\me\\my app".to_string(),
            "/home/me/code".to_string(),
        ];
        assert_eq!(vscode_paths(json), expected);
        assert_eq!(zed_paths("/a\n/b\n"), vec!["/a", "/b"]);
    }

    #[test]
    fn opens_in_the_editor_by_url() {
        let all = projects();
        assert_eq!(all[0].url(), "zed://file/src/lamhix");
        assert_eq!(all[2].url(), "vscode://file/C:/work/my%20app");
        assert_eq!(all[2].name(), "my app");
    }

    #[test]
    fn searches_by_folder_name() {
        let frecency = Frecency::default();
        let mut searcher = Searcher::default();
        let rows = search(&mut searcher, "p lam", &projects(), &frecency, 0).unwrap();
        assert_eq!(rows[0].title, "lamhix");
        assert!(rows[0].subtitle.as_deref().unwrap().ends_with("Zed"));
        // Browsing keeps the editors' order.
        let all = search(&mut searcher, "p ", &projects(), &frecency, 0).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(
            matching(&mut searcher, "lamh", &projects(), &frecency, 0).len(),
            1
        );
        assert!(matching(&mut searcher, "la", &projects(), &frecency, 0).is_empty());
    }

    #[test]
    fn reads_a_real_vscode_database() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("state.vscdb");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
             INSERT INTO ItemTable VALUES ('history.recentlyOpenedPathsList',
               '{\"entries\":[{\"folderUri\":\"file:///home/me/one\"}]}');",
        )
        .unwrap();
        drop(conn);
        assert_eq!(
            read_db(&db, VSCODE_QUERY, vscode_paths),
            vec!["/home/me/one"]
        );
    }
}
