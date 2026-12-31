//! The few things that need Windows itself.

use serde::Serialize;
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    core::{w, GUID, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CR_SUCCESS},
            FunctionDiscovery::PKEY_Device_FriendlyName,
        },
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
        Media::Audio::{eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE},
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, StructuredStorage::PropVariantToStringAlloc, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ},
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{CF_HDROP, CF_UNICODETEXT},
            Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ},
            Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE},
        },
        UI::{
            Shell::{FOLDERID_Music, SHGetKnownFolderPath, ShellExecuteW, DROPFILES, KF_FLAG_DEFAULT},
            WindowsAndMessaging::{AllowSetForegroundWindow, MessageBoxW, ASFW_ANY, IDYES, MB_ICONERROR, MB_ICONQUESTION, MB_YESNO, SW_SHOWNORMAL},
        },
    },
};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

#[derive(Serialize, Clone)]
pub struct Output {
    pub id: String,
    pub name: String,
}

/// Every sound output that is plugged in, named the way Windows names it.
pub fn outputs() -> Vec<Output> {
    let read = || -> windows::core::Result<Vec<Output>> {
        let mut found = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..devices.GetCount()? {
                let device = devices.Item(i)?;
                let id = device.GetId()?;
                let name = device.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName)).and_then(|v| PropVariantToStringAlloc(&v));
                if let Ok(name) = name {
                    found.push(Output { id: id.to_string().unwrap_or_default(), name: name.to_string().unwrap_or_default() });
                    CoTaskMemFree(Some(name.0 as _));
                }
                CoTaskMemFree(Some(id.0 as _));
            }
        }
        Ok(found)
    };
    let mut found = read().unwrap_or_default();
    found.sort_by_key(|o| o.name.to_lowercase());
    found
}

pub fn music_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Music)
}

/// Where Windows keeps such a folder for this person, even if it was moved.
pub fn known_folder(which: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(which, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as _));
        text.map(PathBuf::from)
    }
}

/// Opens a folder or a web page with whatever Windows uses for it.
pub fn open(target: impl AsRef<OsStr>) {
    let target = wide(target);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL) };
}

/// Opens the folder of a file, with the file selected.
pub fn show(file: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn();
}

/// Copies a file. Pasted into a file window it is its location, anywhere else the file itself.
pub fn copy_file(file: &Path) -> Result<(), String> {
    let text = wide(file);
    // The list of files ends with one more zero, and comes after a header that says where it starts.
    let header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let header = unsafe { std::slice::from_raw_parts(&header as *const DROPFILES as *const u8, size_of::<DROPFILES>()) };
    let letters: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
    let files = [header, &letters, &[0, 0]].concat();
    let copy = || unsafe {
        // Another program may be using the clipboard for a moment.
        let mut opened = OpenClipboard(None);
        for _ in 0..10 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            opened = OpenClipboard(None);
        }
        opened?;
        let put = |kind: u32, data: &[u8]| {
            let place = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
            let to = GlobalLock(place) as *mut u8;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            let _ = GlobalUnlock(place);
            SetClipboardData(kind, Some(HANDLE(place.0))).map(drop)
        };
        let done = EmptyClipboard().and_then(|_| put(CF_UNICODETEXT.0 as u32, &letters)).and_then(|_| put(CF_HDROP.0 as u32, &files));
        let _ = CloseClipboard();
        done
    };
    copy().map_err(|e: windows::core::Error| format!("The sound can't be copied: {}", e.message()))
}

/// Whether a Stream Deck is plugged in, also when its app isn't running.
pub fn stream_deck() -> bool {
    // Elgato makes other things too, so the models are listed.
    const MODELS: [&str; 16] = ["0060", "0063", "006C", "006D", "0080", "0084", "0086", "008F", "0090", "009A", "00A5", "00AA", "00B8", "00B9", "00BA", "00C6"];
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    unsafe {
        let mut long = 0;
        if CM_Get_Device_ID_List_SizeW(&mut long, w!("USB"), flags) != CR_SUCCESS {
            return false;
        }
        let mut list = vec![0u16; long as usize];
        if CM_Get_Device_ID_ListW(w!("USB"), &mut list, flags) != CR_SUCCESS {
            return false;
        }
        let list = String::from_utf16_lossy(&list).to_uppercase();
        list.split('\0').any(|d| d.split_once("VID_0FD9&PID_").is_some_and(|(_, model)| MODELS.iter().any(|m| model.starts_with(m))))
    }
}

/// Where a program is, by the name it has under Installed apps.
pub fn installed(name: &str) -> Option<PathBuf> {
    unsafe {
        let mut list = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"), None, KEY_READ, &mut list).ok().ok()?;
        let read = |entry: PCWSTR, value: PCWSTR| {
            let mut text = [0u16; 1024];
            let mut size = size_of_val(&text) as u32;
            let ok = RegGetValueW(list, entry, value, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)).is_ok();
            ok.then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
        };
        let mut found = None;
        for i in 0.. {
            let mut entry = [0u16; 256];
            let mut size = entry.len() as u32;
            if RegEnumKeyExW(list, i, Some(windows::core::PWSTR(entry.as_mut_ptr())), &mut size, None, None, None, None).is_err() {
                break;
            }
            let entry = PCWSTR(entry.as_ptr());
            if read(entry, w!("DisplayName")).as_deref() == Some(name) {
                found = read(entry, w!("InstallLocation")).filter(|p| !p.is_empty()).map(PathBuf::from);
                break;
            }
        }
        let _ = RegCloseKey(list);
        found
    }
}

/// A name that all Synesthesias of this person share. A build for trying things
/// out has names of its own, so it can run next to the installed one.
fn shared(what: &str) -> Vec<u16> {
    wide(format!("Local\\Synesthesia{} {what}", if cfg!(debug_assertions) { " dev" } else { "" }))
}

/// What says that a Synesthesia is running. Windows takes it back when the program ends.
static RUNS: AtomicIsize = AtomicIsize::new(0);

/// Lets another Synesthesia be the first one, while this one is about to end.
pub fn let_go() {
    let handle = RUNS.swap(0, Ordering::Relaxed);
    if handle != 0 {
        let _ = unsafe { CloseHandle(HANDLE(handle as _)) };
    }
}

/// True for the first Synesthesia, false if one is running already.
pub fn only_one() -> bool {
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, PCWSTR(shared("runs").as_ptr())) else { return true };
        let first = GetLastError() != ERROR_ALREADY_EXISTS;
        if first {
            RUNS.store(mutex.0 as isize, Ordering::Relaxed);
        } else {
            let _ = CloseHandle(mutex); // or it would seem to run even after the first one is gone
        }
        first
    }
}

/// Asks the Synesthesia that is already running to do something, see `on_ask`.
pub fn ask_first(what: &str) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(event) = CreateEventW(None, false, false, PCWSTR(shared(what).as_ptr())) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Calls `act` whenever another Synesthesia asks for this.
pub fn on_ask(what: &'static str, act: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let Ok(event) = CreateEventW(None, false, false, PCWSTR(shared(what).as_ptr())) else { return };
        while WaitForSingleObject(event, INFINITE).0 == 0 {
            act();
        }
    });
}

/// Asks a Synesthesia that is running to end, so that its file can be replaced.
pub fn end_first() -> bool {
    ask_first("quit");
    (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        only_one()
    })
}

pub fn complain(text: &str) {
    let text = wide(text);
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Synesthesia"), MB_ICONERROR) };
}

pub fn ask(text: &str) -> bool {
    let text = wide(text);
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Synesthesia"), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

/// Microsoft's WebView2 loader is a DLL that would have to lie next to the program.
/// It is packed inside instead, and the functions `wry` links to are answered here,
/// so Synesthesia stays one file.
mod loader {
    use super::*;
    use std::{ffi::c_void, fs, sync::OnceLock};
    use windows::{
        core::{HRESULT, PCSTR, PWSTR},
        Win32::{
            Foundation::{E_FAIL, FARPROC, HMODULE},
            System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        },
    };

    static DLL: &[u8] = include_bytes!("../assets/WebView2Loader.dll");

    fn find(name: PCSTR) -> FARPROC {
        static LOADED: OnceLock<Option<usize>> = OnceLock::new();
        let module = (*LOADED.get_or_init(|| {
            let file = crate::data_folder().join("WebView2Loader.dll");
            // Compared every time, so a changed file is never loaded.
            if fs::read(&file).ok().as_deref() != Some(DLL) {
                fs::write(&file, DLL).ok()?;
            }
            let file = wide(&file);
            unsafe { LoadLibraryW(PCWSTR(file.as_ptr())) }.ok().map(|m| m.0 as usize)
        }))?;
        unsafe { GetProcAddress(HMODULE(module as _), name) }
    }

    macro_rules! forward {
        ($($symbol:ident ( $($arg:ident : $kind:ty),* );)*) => { $(
            #[no_mangle]
            unsafe extern "system" fn $symbol($($arg: $kind),*) -> HRESULT {
                match find(PCSTR(concat!(stringify!($symbol), "\0").as_ptr())) {
                    Some(f) => {
                        let f: unsafe extern "system" fn($($kind),*) -> HRESULT = std::mem::transmute(f);
                        f($($arg),*)
                    }
                    None => E_FAIL,
                }
            }
        )* };
    }
    forward! {
        CreateCoreWebView2EnvironmentWithOptions(browser: PCWSTR, data: PCWSTR, options: *mut c_void, done: *mut c_void);
        GetAvailableCoreWebView2BrowserVersionString(browser: PCWSTR, version: *mut PWSTR);
        CompareBrowserVersions(a: PCWSTR, b: PCWSTR, result: *mut i32);
    }
}
