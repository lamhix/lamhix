//! Windows shell integration: the `shell:AppsFolder` view (the same list the Start menu
//! shows, Store apps included) and icon extraction through `IShellItemImageFactory`.

use std::path::PathBuf;

use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
    IShellItemImageFactory, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem,
    SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::{GUID, HSTRING, Interface as _, PWSTR};

use crate::apps::{AppEntry, Launch, is_noise_shortcut};
use crate::icons::Icon;

/// Prefix that turns an AppsFolder parsing name into something `ShellExecute` can open.
const APPS_FOLDER: &str = r"shell:AppsFolder\";

/// Files the Start menu lists that are not programs.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    ".url", ".chm", ".txt", ".html", ".htm", ".pdf", ".rtf", ".md", ".ini", ".log",
];

/// The roots of the computer's own disks ("C:\\"): not network, USB stick or CD drives.
pub fn fixed_drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let drives = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(bit, _)| drives & (1 << bit) != 0)
        .map(|(_, letter)| format!("{letter}:\\"))
        .filter(|root| unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } == DRIVE_FIXED)
        .map(PathBuf::from)
        .collect()
}

/// Initializes COM for the current thread for as long as it lives.
struct ComGuard(bool);
impl ComGuard {
    fn new() -> Self {
        // S_FALSE (already initialized) still needs a matching CoUninitialize.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Every app in `shell:AppsFolder`. Empty if the shell can't be reached.
pub fn discover_apps() -> Vec<AppEntry> {
    let _com = ComGuard::new();
    match enumerate_apps_folder() {
        Ok(apps) => apps,
        Err(err) => {
            log::warn!("could not read shell:AppsFolder: {err}");
            Vec::new()
        }
    }
}

fn enumerate_apps_folder() -> windows::core::Result<Vec<AppEntry>> {
    let mut apps = Vec::new();
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut batch: [Option<IShellItem>; 64] = std::array::from_fn(|_| None);
            let mut fetched = 0u32;
            let hr = items.Next(&mut batch, Some(&mut fetched));
            for item in batch.iter().take(fetched as usize).flatten() {
                if let Some(app) = app_from_item(item) {
                    apps.push(app);
                }
            }
            if hr.is_err() || fetched == 0 {
                break;
            }
        }
    }
    Ok(apps)
}

fn app_from_item(item: &IShellItem) -> Option<AppEntry> {
    let name = display_name(item, SIGDN_NORMALDISPLAY)?;
    let parsing = display_name(item, SIGDN_PARENTRELATIVEPARSING)?;
    let lower = parsing.to_lowercase();
    if is_noise_shortcut(&name) || DOCUMENT_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return None;
    }
    let target = format!("{APPS_FOLDER}{parsing}");
    Some(AppEntry {
        id: target.clone(),
        name,
        launch: Launch::Open(PathBuf::from(target)),
        icon: None,
        // Store/packaged apps have an AUMID like `Publisher.App_hash!App`.
        packaged: parsing.contains('!'),
        program: program_of(item),
        window_class: None,
    })
}

/// The program a shortcut starts, from the target and arguments the shell keeps of it.
fn program_of(item: &IShellItem) -> Option<String> {
    // System.Link.TargetParsingPath and System.Link.Arguments.
    const TARGET: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
        pid: 2,
    };
    const ARGUMENTS: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x436f2667_14e2_4feb_b30a_146c53b5b674),
        pid: 100,
    };
    let item: IShellItem2 = item.cast().ok()?;
    let target = property(&item, &TARGET)?;
    let arguments = property(&item, &ARGUMENTS).unwrap_or_default();
    crate::workspaces::started_by(&target, &arguments)
}

fn property(item: &IShellItem2, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the text it gives is ours to free.
    unsafe {
        let raw = item.GetString(key).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        text
    }
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let raw: PWSTR = item.GetDisplayName(kind).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        text.filter(|t| !t.trim().is_empty())
    }
}

/// Icons for many apps, reusing one COM apartment. Same order as `apps`.
pub fn load_icons(apps: &[AppEntry], size: u32) -> Vec<Option<Icon>> {
    let _com = ComGuard::new();
    apps.iter()
        .map(|app| match &app.launch {
            Launch::Open(path) => shell_icon(&path.to_string_lossy(), size),
            Launch::Exec { .. } => None,
        })
        .collect()
}

fn shell_icon(parsing_name: &str, size: u32) -> Option<Icon> {
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(parsing_name), None).ok()?;
        let side = size as i32;
        let bitmap = factory
            .GetImage(
                SIZE { cx: side, cy: side },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let icon = bitmap_pixels(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        icon
    }
}

/// Copy a 32-bit HBITMAP out as top-down, premultiplied BGRA.
unsafe fn bitmap_pixels(bitmap: HBITMAP) -> Option<Icon> {
    unsafe {
        let mut info = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<BITMAP>() as i32,
            Some(&mut info as *mut _ as *mut _),
        );
        if got == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
            return None;
        }
        let (width, height) = (info.bmWidth as u32, info.bmHeight as u32);
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // negative: rows top to bottom
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if rows == 0 {
            return None;
        }
        // Some legacy icons come back with no alpha at all: treat them as opaque.
        if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|p| p[3] = 255);
        }
        Some(Icon::Bgra {
            width,
            height,
            pixels,
            premultiplied: true,
        })
    }
}
