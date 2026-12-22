//! Uninstalling an app: which of Windows' installed programs an app belongs to, and how
//! its uninstaller is started. Reading the list from the registry is up to the app.

/// How an app is taken off the computer.
#[derive(Debug, Clone, PartialEq)]
pub enum Uninstall {
    /// The uninstaller it came with, or Windows' own for `.msi` packages.
    Program {
        /// The name it is installed under, which may be another than the app's.
        name: String,
        file: String,
        arguments: String,
    },
    /// A Store app: Windows removes its package.
    Package { full_name: String },
    /// macOS: the `.app` goes to the Trash.
    Trash { path: String },
}

/// One of the installed programs Windows lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Installed {
    pub name: String,
    /// The folder it was installed to; often missing.
    pub location: String,
    /// The file its icon comes from, often the program itself.
    pub icon: String,
    /// The command line that uninstalls it.
    pub command: String,
}

/// The installed program that the app `name`, which starts `program`, is part of, and how to uninstall it. `None` when
/// that isn't certain: offering to uninstall something else would be worse than nothing.
///
/// `shared` are folders many programs live in ("C:\Program Files"), which say nothing.
pub fn find(
    name: &str,
    program: &str,
    installed: &[Installed],
    shared: &[String],
) -> Option<Uninstall> {
    let clean = |path: &str| {
        let path = path.trim().trim_matches('"').replace('/', "\\");
        path.trim_end_matches('\\').to_lowercase()
    };
    let program = clean(program);
    let shared: Vec<String> = shared.iter().map(|folder| clean(folder)).collect();
    // How deep the folder is that both are in; the deepest is the closest.
    let holds = |folder: &str| {
        let inside = !folder.is_empty()
            && program
                .strip_prefix(folder)
                .is_some_and(|rest| rest.starts_with('\\'));
        let too_wide = folder.ends_with(':')
            || shared
                .iter()
                .any(|s| s == folder || s.starts_with(&format!("{folder}\\")));
        (inside && !too_wide).then_some(folder.len())
    };
    let mut best: Option<((u8, usize), &Installed)> = None;
    let mut tie = false;
    for entry in installed {
        let Some((file, _)) = split_command(&entry.command) else {
            continue;
        };
        let icon = clean(entry.icon.rsplit_once(',').map_or(&*entry.icon, |(f, _)| f));
        let file = clean(&file);
        let score = if file == program && entry.name.trim().eq_ignore_ascii_case(name) {
            // A launcher that starts and uninstalls several.
            Some((4, 0))
        } else if icon == program {
            Some((3, 0))
        } else if let Some(depth) = holds(&clean(&entry.location)) {
            Some((2, depth))
        } else {
            // An uninstaller beside the program. Not any file there: Steam's games are
            // uninstalled by steam.exe.
            file.rsplit_once('\\')
                .filter(|(_, name)| name.contains("unins") || *name == "update.exe")
                .and_then(|(folder, _)| holds(folder))
                .map(|depth| (1, depth))
        };
        let Some(score) = score else { continue };
        match best {
            Some((other, _)) if other > score => {}
            Some((other, _)) if other == score => tie = true,
            _ => {
                best = Some((score, entry));
                tie = false;
            }
        }
    }
    let (_, entry) = best.filter(|_| !tie)?;
    let (file, arguments) = split_command(&entry.command)?;
    Some(Uninstall::Program {
        name: entry.name.trim().to_string(),
        file,
        arguments,
    })
}

/// A command line as the file and its arguments. Paths with spaces come without quotes too.
fn split_command(command: &str) -> Option<(String, String)> {
    let command = command.trim();
    let (file, arguments) = if let Some(rest) = command.strip_prefix('"') {
        rest.split_once('"')?
    } else {
        // ASCII only, so the positions stay the same.
        let lower = command.to_ascii_lowercase();
        let end = lower
            .match_indices(".exe")
            .map(|(at, _)| at + 4)
            .find(|&end| lower[end..].is_empty() || lower[end..].starts_with([' ', '"']))?;
        command.split_at(end)
    };
    let mut arguments = arguments.trim().to_string();
    // "/I" would offer to repair or change it; "/X" uninstalls.
    if file.to_ascii_lowercase().ends_with("msiexec.exe")
        && let Some(code) = arguments
            .strip_prefix("/I")
            .or_else(|| arguments.strip_prefix("/i"))
    {
        arguments = format!("/X{code}");
    }
    (!file.is_empty()).then(|| (file.to_string(), arguments))
}

/// Whether a Store app is a plain program inside, from its package's manifest. Only those
/// can run as administrator.
pub fn is_full_trust(manifest: &str, app: &str) -> bool {
    manifest
        .split("<Application ")
        .skip(1)
        .filter_map(|rest| rest.split_once('>'))
        .map(|(attributes, _)| attributes.replace('\'', "\""))
        .filter(|attributes| {
            attributes
                .split_whitespace()
                .any(|part| part == format!("Id=\"{app}\""))
        })
        .any(|attributes| {
            [
                "\"Windows.FullTrustApplication\"",
                "RuntimeBehavior=\"packagedClassicApp\"",
                "RuntimeBehavior=\"win32App\"",
                "TrustLevel=\"mediumIL\"",
            ]
            .iter()
            .any(|mark| attributes.contains(mark))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(name: &str, location: &str, icon: &str, command: &str) -> Installed {
        Installed {
            name: name.into(),
            location: location.into(),
            icon: icon.into(),
            command: command.into(),
        }
    }

    fn name_for(program: &str, list: &[Installed]) -> Option<String> {
        let shared = [
            r"C:\Program Files".to_string(),
            r"C:\Program Files (x86)".into(),
            r"C:\Users\me\AppData\Local\Programs".into(),
        ];
        match find("App", program, list, &shared)? {
            Uninstall::Program { name, .. } => Some(name),
            _ => None,
        }
    }

    #[test]
    fn found_by_icon_folder_or_uninstaller() {
        let list = [
            installed(
                "Obsidian",
                "",
                r"C:\Program Files\Obsidian\Obsidian.exe,0",
                r#""C:\Program Files\Obsidian\Uninstall Obsidian.exe" /allusers"#,
            ),
            installed(
                "CMake",
                r"C:\Program Files\CMake\",
                "",
                "MsiExec.exe /X{E34C}",
            ),
            installed(
                "Center 1.0",
                "",
                "",
                r"C:\Program Files\Maker\Center\uninst.exe",
            ),
            installed(
                "Center Lights",
                "",
                "",
                r"C:\Program Files\Maker\Center\Lib\Lights\uninst.exe",
            ),
            installed(
                "Riot",
                "C:/Riot Games/VALORANT/live",
                "",
                r#""C:\Riot Games\Client.exe" --uninstall"#,
            ),
        ];
        let name = |program| name_for(program, &list);
        assert_eq!(
            name(r"C:\Program Files\obsidian\Obsidian.exe").as_deref(),
            Some("Obsidian")
        );
        assert_eq!(
            name(r"C:\Program Files\CMake\bin\cmake-gui.exe").as_deref(),
            Some("CMake")
        );
        assert_eq!(
            name(r"C:\Program Files\Maker\Center\Launch.exe").as_deref(),
            Some("Center 1.0")
        );
        assert_eq!(
            name(r"C:\Riot Games\VALORANT\live\VALORANT.exe").as_deref(),
            Some("Riot")
        );
        assert_eq!(name(r"C:\Program Files\CMakeOther\x.exe"), None);
        assert_eq!(name(r"C:\Tools\x.exe"), None);
    }

    #[test]
    fn games_are_not_taken_for_steam() {
        let game = installed(
            "Some Game",
            "",
            r"C:\Program Files (x86)\Steam\steam\games\1.ico",
            r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/70"#,
        );
        let steam = r"C:\Program Files (x86)\Steam\steam.exe";
        assert_eq!(name_for(steam, std::slice::from_ref(&game)), None);
        let own = installed(
            "Steam",
            "",
            r"C:\Program Files (x86)\Steam\uninstall.exe",
            r"C:\Program Files (x86)\Steam\uninstall.exe",
        );
        assert_eq!(name_for(steam, &[game, own]).as_deref(), Some("Steam"));
    }

    #[test]
    fn folders_everything_is_in_say_nothing() {
        let wide = |location: &str| installed("Wide", location, "", r"C:\x\setup.exe /u");
        let program = r"C:\Program Files\App\app.exe";
        assert_eq!(name_for(program, &[wide(r"C:\Program Files")]), None);
        assert_eq!(name_for(program, &[wide(r"C:\")]), None);
        assert_eq!(
            name_for(program, &[wide(r"C:\Program Files\App")]).as_deref(),
            Some("Wide")
        );
        // Two that fit as well as each other: neither.
        let two = [
            wide(r"C:\Program Files\App"),
            installed("Other", r"C:\Program Files\App", "", r"C:\y.exe"),
        ];
        assert_eq!(name_for(program, &two), None);
    }

    #[test]
    fn one_launcher_for_several_games() {
        let run = |name: &str, product: &str| {
            installed(
                name,
                "",
                "",
                &format!(r#""C:\Maker\Client\Client.exe" --uninstall={product}"#),
            )
        };
        let client = installed(
            "Client",
            "C:/Maker/Client",
            "",
            r#""C:\Maker\Client\Client.exe" --uninstall=client"#,
        );
        let list = [run("Some Game", "game"), client, run("Another", "another")];
        let program = r"C:\Maker\Client\Client.exe";
        let find = |app: &str| match find(app, program, &list, &[]) {
            Some(Uninstall::Program { name, .. }) => name,
            _ => String::new(),
        };
        assert_eq!(find("Some Game"), "Some Game");
        assert_eq!(find("Client"), "Client");
        assert_eq!(find("Client Settings"), "Client");
    }

    #[test]
    fn store_apps_that_are_plain_programs() {
        let manifest = r#"<Package><Applications>
          <Application Id="App" Executable="a.exe" EntryPoint="Some.App"><X/></Application>
          <Application Executable="b.exe"
             uap10:RuntimeBehavior="packagedClassicApp" Id="Tool">
          <Application Id="Old" EntryPoint='Windows.FullTrustApplication'>
        </Applications></Package>"#;
        assert!(!is_full_trust(manifest, "App"));
        assert!(is_full_trust(manifest, "Tool"));
        assert!(is_full_trust(manifest, "Old"));
        assert!(!is_full_trust(manifest, "Missing"));
    }

    #[test]
    fn command_lines_split() {
        let split = |command: &str| split_command(command).unwrap();
        assert_eq!(
            split(r"C:\Program Files\App 7.1\Uninstall App 7.1.exe"),
            (
                r"C:\Program Files\App 7.1\Uninstall App 7.1.exe".into(),
                String::new()
            )
        );
        assert_eq!(
            split(r#""C:\a b\u.exe"  /S /x="1 2""#),
            (r"C:\a b\u.exe".into(), r#"/S /x="1 2""#.into())
        );
        assert_eq!(
            split("MsiExec.exe /I{0463}"),
            ("MsiExec.exe".into(), "/X{0463}".into())
        );
        assert_eq!(split_command("winget uninstall x"), None);
        assert_eq!(split_command(""), None);
    }
}
