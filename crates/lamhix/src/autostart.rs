#[cfg(target_os = "windows")]
pub use windows_impl::{AT_SIGN_IN, is_enabled, refresh, set_enabled, wait_for_desktop};

#[cfg(not(target_os = "windows"))]
pub use file_impl::{is_enabled, refresh, set_enabled};

#[cfg(not(target_os = "windows"))]
mod file_impl {
    use std::path::PathBuf;

    use anyhow::Context as _;

    fn entry_path() -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            dirs::home_dir().map(|h| h.join("Library/LaunchAgents/com.lamhix.launcher.plist"))
        } else {
            dirs::config_dir().map(|c| c.join("autostart/lamhix.desktop"))
        }
    }

    fn entry_contents(exe: &str) -> String {
        if cfg!(target_os = "macos") {
            let exe = exe
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.lamhix.launcher</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
        <string>--hidden</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
            )
        } else {
            format!(
                "[Desktop Entry]\nType=Application\nName=Lamhix\nExec=\"{exe}\" --hidden\nX-GNOME-Autostart-enabled=true\n"
            )
        }
    }

    pub fn is_enabled() -> bool {
        entry_path().is_some_and(|p| p.exists())
    }

    pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        let path = entry_path().context("no home folder")?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path).with_context(|| format!("removing {path:?}"))?;
            }
            log::info!("autostart off");
            return Ok(());
        }
        let exe = std::env::current_exe().context("finding the lamhix binary")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, entry_contents(&exe.to_string_lossy()))
            .with_context(|| format!("writing {path:?}"))?;
        log::info!("autostart on: {path:?}");
        Ok(())
    }

    pub fn refresh() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let (Some(path), Ok(exe)) = (entry_path(), std::env::current_exe()) else {
            return;
        };
        let Ok(entry) = std::fs::read_to_string(&path) else {
            return;
        };
        let ours = entry.contains(&format!("<string>{}</string>", exe.display()));
        if ours
            && !entry.contains("ProcessType")
            && let Err(err) = set_enabled(true)
        {
            log::warn!("autostart: {err:#}");
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn entry_names_the_binary_and_starts_hidden() {
            let text = super::entry_contents("/opt/lamhix/bin/lamhix");
            assert!(text.contains("/opt/lamhix/bin/lamhix"));
            assert!(text.contains("--hidden"));
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use anyhow::Context as _;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::{HSTRING, PCWSTR, w};

    use super::sign_in_task;

    pub const AT_SIGN_IN: &str = "--at-sign-in";

    const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const SWITCHED_KEY: PCWSTR =
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    const VALUE: PCWSTR = w!("Lamhix");
    const LONGEST_WAIT: Duration = Duration::from_secs(30);

    pub fn is_enabled() -> bool {
        command().is_some()
    }

    fn command() -> Option<String> {
        let mut text = vec![0u16; 1024];
        let mut bytes = (text.len() * 2) as u32;
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        read.ok().ok()?;
        text.truncate((bytes as usize / 2).saturating_sub(1));
        Some(String::from_utf16_lossy(&text))
    }

    fn is_switched_off_in_windows() -> bool {
        let mut state = [0u8; 64];
        let mut bytes = state.len() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                SWITCHED_KEY,
                VALUE,
                RRF_RT_REG_BINARY,
                Some(&mut kind),
                Some(state.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        read.is_ok() && state[0] % 2 == 1
    }

    pub fn wait_for_desktop() -> bool {
        if !is_enabled() || is_switched_off_in_windows() {
            return false;
        }
        let since = Instant::now();
        while unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_err()
            && since.elapsed() < LONGEST_WAIT
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    pub fn refresh() {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let ours = command().is_some_and(|command| command.contains(&*exe.to_string_lossy()));
        if ours {
            std::thread::spawn(move || start_early(&exe));
        }
    }

    fn start_early(exe: &Path) {
        if let Err(err) = sign_in_task::keep(exe) {
            log::warn!("autostart: Windows starts Lamhix after the other apps: {err}");
        }
    }

    pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        if !enabled {
            let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) };
            if result.is_err() && is_enabled() {
                anyhow::bail!("could not remove the Run entry: {result:?}");
            }
            sign_in_task::remove();
            log::info!("autostart off");
            return Ok(());
        }
        let exe = std::env::current_exe().context("finding lamhix.exe")?;
        let command = format!("\"{}\" --hidden", exe.display());
        let wide: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            )
        };
        result.ok().context("writing the Run entry")?;
        start_early(&exe);
        log::info!("autostart on: {}", HSTRING::from(command));
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod sign_in_task {
    use std::path::Path;

    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::TaskScheduler::{
        ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
        TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::{BSTR, Result};

    use super::AT_SIGN_IN;

    fn user() -> [String; 2] {
        ["USERDOMAIN", "USERNAME"].map(|name| std::env::var(name).unwrap_or_default())
    }

    fn name() -> BSTR {
        format!("Lamhix ({})", user()[1]).into()
    }

    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn definition(exe: &str, [domain, name]: [String; 2]) -> String {
        let user = escaped(&format!(r"{domain}\{name}"));
        let exe = escaped(exe);
        format!(
            r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Author>Lamhix</Author><Description>Starts Lamhix as soon as you sign in. Turn it off in Lamhix, in Settings, General.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--hidden {AT_SIGN_IN}</Arguments></Exec></Actions>
</Task>"#
        )
    }

    fn with_tasks<T>(work: impl FnOnce(&ITaskFolder) -> Result<T>) -> Result<T> {
        let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let done = (|| unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let none = VARIANT::default();
            service.Connect(&none, &none, &none, &none)?;
            work(&service.GetFolder(&BSTR::from("\\"))?)
        })();
        if started {
            unsafe { CoUninitialize() };
        }
        done
    }

    pub fn keep(exe: &Path) -> Result<()> {
        let exe = exe.to_string_lossy();
        with_tasks(|tasks| unsafe {
            let known = tasks.GetTask(&name()).and_then(|task| task.Xml());
            let starts_us = |xml: BSTR| {
                let xml = xml.to_string();
                xml.contains(&format!("<Command>{}</Command>", escaped(&exe)))
                    && xml.contains(AT_SIGN_IN)
            };
            if known.is_ok_and(starts_us) {
                return Ok(());
            }
            let none = VARIANT::default();
            tasks.RegisterTask(
                &name(),
                &definition(&exe, user()).into(),
                TASK_CREATE_OR_UPDATE.0,
                &none,
                &none,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &none,
            )?;
            log::info!("autostart: Lamhix starts as soon as you sign in");
            Ok(())
        })
    }

    pub fn remove() {
        with_tasks(|tasks| unsafe { tasks.DeleteTask(&name(), 0) }).ok();
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_task_starts_this_program_for_this_user() {
            let user = ["DESK".to_string(), "Sam & Lena".to_string()];
            let task = super::definition(r"C:\Apps & more\lamhix.exe", user);
            assert!(task.contains(r"<Command>C:\Apps &amp; more\lamhix.exe</Command>"));
            assert!(task.contains("<Arguments>--hidden --at-sign-in</Arguments>"));
            assert_eq!(
                task.matches(r"<UserId>DESK\Sam &amp; Lena</UserId>")
                    .count(),
                2
            );
        }
    }
}
