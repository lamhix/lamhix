//! An app's processes and windows on Windows, what the Start menu can do with it, and the
//! programs Windows has installed.

use std::path::{Path, PathBuf};

use lamhix_core::uninstall::{self, Installed, Uninstall};
use lamhix_core::{AppEntry, workspaces};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::ProcessStatus::K32EnumProcesses;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    REG_SAM_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu, IShellItem, SEE_MASK_NOASYNC,
    SHCreateItemFromParsingName, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_SHOWNORMAL,
    WM_CLOSE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, s, w};

use crate::win_workspace::{process_app_id, window_app_id};

/// COM on a thread of our own, for as long as this lives.
struct Com;

impl Com {
    fn new() -> Self {
        // SAFETY: undone on drop, on the same thread as it is kept on the stack.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: set up in `new`.
        unsafe { CoUninitialize() };
    }
}

/// A folder with everything Windows itself needs, where quitting "all of a program" could
/// end the desktop or another app's console.
fn is_system(program: &str) -> bool {
    std::env::var("windir").is_ok_and(|windows| {
        let folder = format!("{}\\", windows.trim_end_matches('\\')).to_lowercase();
        program.to_lowercase().starts_with(&folder)
    })
}

/// The processes of an app; none for Lamhix and for what belongs to Windows.
pub fn processes(app: &AppEntry) -> Vec<u32> {
    if app.program.as_deref().is_some_and(is_system) {
        return Vec::new();
    }
    let mut pids = vec![0u32; 4096];
    let mut bytes = 0u32;
    // SAFETY: the buffer is as long as said.
    let ok = unsafe {
        K32EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * size_of::<u32>()) as u32,
            &mut bytes,
        )
    };
    if !ok.as_bool() {
        return Vec::new();
    }
    pids.truncate(bytes as usize / size_of::<u32>());
    let own = crate::native::program_of(std::process::id()).map(|own| own.to_lowercase());
    pids.retain(|&pid| {
        let Some(program) = crate::native::program_of(pid) else {
            return false;
        };
        if own.as_ref() == Some(&program.to_lowercase()) {
            return false;
        }
        let app_id = app.packaged.then(|| process_app_id(pid)).flatten();
        workspaces::runs(app, app_id.as_deref(), Some(&program))
    });
    pids
}

/// The windows of an app you could close, on other virtual desktops too.
fn windows_of(app: &AppEntry, pids: &[u32]) -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, into: LPARAM) -> BOOL {
        // SAFETY: the list below, which outlives the call.
        unsafe { &mut *(into.0 as *mut Vec<HWND>) }.push(window);
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: plain questions about windows; one that is gone answers nothing.
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut windows as isize));
        windows.retain(|&window| {
            if !IsWindowVisible(window).as_bool()
                || GetWindow(window, GW_OWNER).is_ok()
                || GetWindowTextLengthW(window) <= 0
                || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
            {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, Some(&mut pid));
            // A Store app's frame is another process's window, which says whose it is.
            pids.contains(&pid)
                || app.packaged
                    && window_app_id(window)
                        .is_some_and(|id| workspaces::runs(app, Some(&id), None))
        });
    }
    windows
}

pub fn has_windows(app: &AppEntry, pids: &[u32]) -> bool {
    !windows_of(app, pids).is_empty()
}

/// Close its windows, as their close buttons would.
pub fn ask_to_close(app: &AppEntry, pids: &[u32]) {
    for window in windows_of(app, pids) {
        // SAFETY: a message without anything to keep alive.
        if let Err(err) = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
            log::warn!("could not ask {} to close: {err}", app.name);
        }
    }
}

/// A Store app's package: its full name, the app's id in it, and its folder.
fn package(app: &AppEntry) -> Option<(String, String, PathBuf)> {
    let (family, id) = app.id.rsplit('\\').next()?.split_once('!')?;
    let wide = HSTRING::from(family);
    // SAFETY: the buffers are as long as said, and the names point into the second.
    unsafe {
        let (mut count, mut length) = (0u32, 0u32);
        let _ = GetPackagesByPackageFamily(&wide, &mut count, None, &mut length, None);
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buffer = vec![0u16; length as usize];
        let (into, text) = (names.as_mut_ptr(), PWSTR(buffer.as_mut_ptr()));
        GetPackagesByPackageFamily(&wide, &mut count, Some(into), &mut length, Some(text))
            .ok()
            .ok()?;
        let full_name = names.first()?.to_string().ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let into = Some(PWSTR(path.as_mut_ptr()));
        GetPackagePathByFullName(PCWSTR(names.first()?.0), &mut length, into)
            .ok()
            .ok()?;
        let folder = String::from_utf16_lossy(&path[..(length as usize).saturating_sub(1)]);
        Some((full_name, id.to_string(), folder.into()))
    }
}

pub fn can_run_as_admin(app: &AppEntry) -> bool {
    if !app.packaged {
        return app.program.is_some();
    }
    package(app).is_some_and(|(_, id, folder)| {
        !is_system(&folder.to_string_lossy())
            && std::fs::read_to_string(folder.join("AppxManifest.xml"))
                .is_ok_and(|manifest| uninstall::is_full_trust(&manifest, &id))
    })
}

/// Start it as administrator; Windows asks you first. Waits for the answer, so not on the
/// UI thread.
pub fn run_as_admin(app: &AppEntry) -> anyhow::Result<()> {
    let _com = Com::new();
    // Through the menu the Start menu has for it: with what its shortcut says, and Store
    // apps too.
    // SAFETY: the menu is destroyed after its last use; a verb by name, and nothing else.
    let result = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(app.id.as_str()), None)?;
        let commands: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
        let menu = CreatePopupMenu()?;
        let result = commands
            .QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL)
            .ok()
            .and_then(|()| {
                commands.InvokeCommand(&CMINVOKECOMMANDINFO {
                    cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                    fMask: SEE_MASK_NOASYNC,
                    lpVerb: s!("runas"),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                })
            });
        let _ = DestroyMenu(menu);
        result
    };
    unless_cancelled(result)
}

/// Saying no to Windows' question is not a failure.
fn unless_cancelled(result: windows::core::Result<()>) -> anyhow::Result<()> {
    use windows::Win32::Foundation::ERROR_CANCELLED;
    match result {
        Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(()),
        result => Ok(result?),
    }
}

/// Start an uninstaller, which asks for administrator rights where it needs them. Waits for
/// the answer, so not on the UI thread.
pub fn start_uninstaller(file: &str, arguments: &str) -> anyhow::Result<()> {
    let _com = Com::new();
    let (file, arguments) = (HSTRING::from(file), HSTRING::from(arguments));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call.
    unless_cancelled(unsafe { ShellExecuteExW(&mut info) })
}

/// Remove a Store app's package for this user. Waits until it is gone, so not on the UI
/// thread.
pub fn remove_package(full_name: &str) -> anyhow::Result<()> {
    use windows::Management::Deployment::PackageManager;
    // No `Com` here: Windows still works on this in threads of its own when the answer is
    // there, and closing COM then takes the code away from under them. The library opens it
    // by itself, for as long as Lamhix runs.
    let result = PackageManager::new()?
        .RemovePackageAsync(&HSTRING::from(full_name))?
        .join()?;
    let error = result.ExtendedErrorCode()?;
    anyhow::ensure!(error.is_ok(), "{}", result.ErrorText()?);
    Ok(())
}

/// How to uninstall an app; `None` for a part of Windows and where it isn't certain.
pub fn uninstaller(app: &AppEntry) -> Option<Uninstall> {
    if app.packaged {
        // Some come with Windows and stay.
        let (full_name, _, folder) = package(app)?;
        return (!is_system(&folder.to_string_lossy())).then_some(Uninstall::Package { full_name });
    }
    let program = app.program.as_deref().filter(|p| !is_system(p))?;
    let shared: Vec<String> = [
        ("ProgramFiles", ""),
        ("ProgramFiles(x86)", ""),
        ("ProgramData", ""),
        ("LOCALAPPDATA", r"\Programs"),
        ("APPDATA", ""),
        ("USERPROFILE", ""),
        ("windir", r"\System32"),
    ]
    .iter()
    .filter_map(|(name, rest)| Some(std::env::var(name).ok()? + rest))
    .collect();
    let found = uninstall::find(&app.name, program, &installed(), &shared)?;
    // One that is gone would only fail.
    let there = match &found {
        Uninstall::Program { file, .. } => {
            file.to_lowercase().ends_with("msiexec.exe") || Path::new(file).is_file()
        }
        _ => true,
    };
    there.then_some(found)
}

/// What Settings lists under installed apps, without the Store's.
fn installed() -> Vec<Installed> {
    let mut found = Vec::new();
    for (root, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, REG_SAM_FLAGS(0)),
    ] {
        // SAFETY: the key is closed after its last use, the buffer as long as said.
        unsafe {
            let mut key = HKEY::default();
            let path = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
            if RegOpenKeyExW(root, path, None, KEY_READ | view, &mut key).is_err() {
                continue;
            }
            for ix in 0.. {
                let mut name = [0u16; 256];
                let mut length = name.len() as u32;
                let into = Some(PWSTR(name.as_mut_ptr()));
                if RegEnumKeyExW(key, ix, into, &mut length, None, None, None, None).is_err() {
                    break;
                }
                // Opened once, as asking for each value by its path takes far longer.
                let mut program = HKEY::default();
                let name = PCWSTR(name.as_ptr());
                if RegOpenKeyExW(key, name, None, KEY_READ | view, &mut program).is_ok() {
                    found.extend(entry(program));
                    let _ = RegCloseKey(program);
                }
            }
            let _ = RegCloseKey(key);
        }
    }
    found
}

fn entry(key: HKEY) -> Option<Installed> {
    let text = |value: PCWSTR| {
        let mut buffer = [0u16; 2048];
        let mut bytes = size_of_val(&buffer) as u32;
        // SAFETY: the buffer is as long as said; what comes back ends with a zero.
        let error = unsafe {
            let into = Some(buffer.as_mut_ptr().cast());
            RegGetValueW(
                key,
                None,
                value,
                RRF_RT_REG_SZ,
                None,
                into,
                Some(&mut bytes),
            )
        };
        let length = (bytes as usize / 2).saturating_sub(1).min(buffer.len());
        if error.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buffer[..length])
    };
    let set = |value: PCWSTR| {
        let (mut number, mut bytes) = (0u32, size_of::<u32>() as u32);
        // SAFETY: room for the one number.
        let error = unsafe {
            let into = Some((&raw mut number).cast());
            RegGetValueW(
                key,
                None,
                value,
                RRF_RT_REG_DWORD,
                None,
                into,
                Some(&mut bytes),
            )
        };
        error.is_ok() && number != 0
    };
    let (name, command) = (text(w!("DisplayName")), text(w!("UninstallString")));
    if name.is_empty() || command.is_empty() || set(w!("SystemComponent")) || set(w!("NoRemove")) {
        return None;
    }
    Some(Installed {
        name,
        location: text(w!("InstallLocation")),
        icon: text(w!("DisplayIcon")),
        command,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn removing_a_package_that_is_not_there_says_so() {
        let error = super::remove_package("Lamhix.NotThere_1.0.0.0_x64__0123456789abc");
        assert!(error.is_err());
    }
}
