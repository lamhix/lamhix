//! Apps on Linux that came as an archive, unpacked into `/opt` as their makers say: nothing
//! adds a menu entry for those. What JetBrains makes describes itself in a file; of the
//! others, a folder is an app when its program has the same name (`/opt/Postman/Postman`).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::apps::{AppEntry, Launch};

/// The part of JetBrains' `product-info.json` that is of use here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    name: String,
    svg_icon_path: Option<String>,
    launch: Vec<Start>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    os: String,
    launcher_path: String,
    startup_wm_class: Option<String>,
}

/// Where archives are unpacked to.
pub fn folders(home: Option<&Path>) -> Vec<PathBuf> {
    let own = home.map(|home| [home.join(".local/opt"), home.join("opt")]);
    own.into_iter().flatten().chain(["/opt".into()]).collect()
}

/// The apps in these folders that none of `known`, those with a menu entry, starts.
pub fn find(folders: &[PathBuf], known: &[AppEntry]) -> Vec<AppEntry> {
    let commands: Vec<PathBuf> = known.iter().filter_map(program).collect();
    let mut found: Vec<AppEntry> = Vec::new();
    for folder in folders {
        let Ok(inside) = std::fs::read_dir(folder) else {
            continue;
        };
        for app in inside.flatten() {
            let folder = app.path();
            let Some(app) = jetbrains(&folder).or_else(|| of_its_name(&folder)) else {
                continue;
            };
            let real = folder.canonicalize().unwrap_or(folder);
            let has_entry = commands.iter().any(|command| command.starts_with(&real))
                || known.iter().any(|known| {
                    app.window_class.is_some() && known.window_class == app.window_class
                });
            if !has_entry {
                found.push(app);
            }
        }
    }
    // Two versions beside each other have the same name: the later one stays.
    found.sort_by(|a, b| b.id.cmp(&a.id));
    found
}

/// The file that an entry starts, wherever links lead.
fn program(app: &AppEntry) -> Option<PathBuf> {
    let Launch::Exec { command, .. } = &app.launch else {
        return None;
    };
    let program = match command.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => command.split_whitespace().next()?,
    };
    if program.contains('/') {
        return Path::new(program).canonicalize().ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|folder| folder.join(program).canonicalize().ok())
}

fn jetbrains(folder: &Path) -> Option<AppEntry> {
    let text = std::fs::read(folder.join("product-info.json")).ok()?;
    let product: Product = serde_json::from_slice(&text).ok()?;
    let start = product.launch.into_iter().find(|it| it.os == "Linux")?;
    let icon = product.svg_icon_path.map(|icon| folder.join(icon));
    let name = product.name.trim_start_matches("JetBrains ").to_string();
    entry(
        name,
        &folder.join(start.launcher_path),
        icon,
        start.startup_wm_class,
    )
}

fn of_its_name(folder: &Path) -> Option<AppEntry> {
    let name = folder.file_name()?.to_str()?;
    let inside = || std::fs::read_dir(folder).into_iter().flatten().flatten();
    let named = |file: &Path, name: &str| {
        let file = file.file_name().and_then(|file| file.to_str());
        file.is_some_and(|file| file.eq_ignore_ascii_case(name))
    };
    let program = inside().map(|it| it.path()).find(|it| named(it, name))?;
    if !can_run(&program) {
        return None;
    }
    let icon = inside().map(|it| it.path()).find(|it| {
        let kinds = ["svg", "png"];
        kinds
            .iter()
            .any(|kind| named(it, &format!("{name}.{kind}")) || named(it, &format!("icon.{kind}")))
    });
    // Where Electron apps have it.
    let icon = icon.or_else(|| {
        let usual = [
            "app/icons/icon_128x128.png",
            "app/resources/app/assets/icon.png",
            "resources/icon.png",
        ];
        let mut usual = usual.iter().map(|icon| folder.join(icon));
        usual.find(|icon| icon.exists())
    });
    entry(name.to_string(), &program, icon, None)
}

fn entry(
    name: String,
    program: &Path,
    icon: Option<PathBuf>,
    window_class: Option<String>,
) -> Option<AppEntry> {
    let path = program.to_str().filter(|path| can_be_quoted(path))?;
    program.is_file().then(|| AppEntry {
        id: path.into(),
        name,
        launch: Launch::Exec {
            command: format!("\"{path}\""),
            terminal: false,
        },
        icon: icon.and_then(|icon| Some(icon.to_str()?.to_string())),
        packaged: false,
        program: None,
        window_class,
    })
}

/// A shell runs the command.
fn can_be_quoted(path: &str) -> bool {
    !path.contains(['"', '$', '`', '\\', '\n'])
}

#[cfg(unix)]
fn can_run(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let about = std::fs::metadata(file);
    about.is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_run(file: &Path) -> bool {
    file.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn finds_what_has_no_menu_entry() {
        let dir = tempfile::tempdir().unwrap();
        let opt = dir.path().canonicalize().unwrap();
        // As Windows writes it, no path can be quoted for a shell.
        if cfg!(windows) {
            return;
        }
        write(
            &opt.join("Rider/product-info.json"),
            r#"{"name": "JetBrains Rider", "version": "2025.1", "svgIconPath": "bin/rider.svg",
                "launch": [{"os": "Linux", "arch": "amd64", "launcherPath": "bin/rider",
                            "startupWmClass": "jetbrains-rider"}]}"#,
        );
        write(&opt.join("Rider/bin/rider"), "");
        write(&opt.join("Postman/Postman"), "");
        write(&opt.join("Postman/app/icons/icon_128x128.png"), "");
        write(&opt.join("azure-cli/bin/az"), "");
        write(&opt.join("editor/editor"), "");
        std::fs::create_dir_all(opt.join("containerd")).unwrap();

        let path = |path: &str| opt.join(path).to_str().unwrap().to_string();
        let editor = entry("My Editor".into(), &opt.join("editor/editor"), None, None);
        let known = [editor.unwrap()];
        let folders = [opt.clone(), opt.join("none")];
        let mut found = find(&folders, &known);
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<&str> = found.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Postman", "Rider"]);
        assert_eq!(
            found[0].icon,
            Some(path("Postman/app/icons/icon_128x128.png"))
        );
        assert_eq!(found[1].icon, Some(path("Rider/bin/rider.svg")));
        assert_eq!(found[1].window_class.as_deref(), Some("jetbrains-rider"));
        assert_eq!(
            found[1].launch,
            Launch::Exec {
                command: format!("\"{}\"", path("Rider/bin/rider")),
                terminal: false
            }
        );
        // Those that have an entry of their own aren't there twice.
        assert_eq!(find(&folders, &found).len(), 1);
    }
}
