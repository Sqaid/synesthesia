//! Makes Synesthesia a program like any other: in the Start menu, on the desktop
//! and under Installed apps. It copies itself, so there is no separate installer.
//! Everything is for this person only and needs no administrator.

use crate::win::wide;
use serde::Serialize;
use std::{env, fs, os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows::{
    core::{w, Interface, PCWSTR},
    Win32::{
        System::{
            Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            Registry::{RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ},
        },
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, ShellLink},
    },
};

const NAME: &str = "Synesthesia";
const ENTRY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Synesthesia");
/// Windows starts what is listed here when the person signs in.
const AT_START: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize)]
pub struct Status {
    /// Running from where it was installed.
    here: bool,
    start_menu: bool,
    desktop: bool,
    autostart: bool,
}

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Programs").join(NAME))
}
fn program() -> Option<PathBuf> {
    Some(folder()?.join("Synesthesia.exe"))
}
/// The program to start from elsewhere: the installed one, or else this one.
pub fn to_start() -> Option<PathBuf> {
    program().filter(|p| p.is_file()).or_else(|| env::current_exe().ok())
}
fn start_menu() -> Option<PathBuf> {
    Some(crate::win::known_folder(&FOLDERID_Programs)?.join("Synesthesia.lnk"))
}
fn desktop() -> Option<PathBuf> {
    Some(crate::win::known_folder(&FOLDERID_Desktop)?.join("Synesthesia.lnk"))
}

pub fn status() -> Status {
    let there = |p: Option<PathBuf>| p.is_some_and(|p| p.is_file());
    Status { here: is_here(), start_menu: there(start_menu()), desktop: there(desktop()), autostart: unsafe { RegGetValueW(HKEY_CURRENT_USER, AT_START, w!("Synesthesia"), RRF_RT_REG_SZ, None, None, None).is_ok() } }
}

fn is_here() -> bool {
    let real = |p: PathBuf| p.canonicalize().ok();
    let me = env::current_exe().ok().and_then(real);
    me.is_some() && me == program().and_then(real)
}

/// Copies this program to its place and adds it to the Start menu and the desktop.
pub fn install() -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("Synesthesia can't be installed: {e}");
    let (folder, program) = folder().zip(program()).ok_or("Synesthesia can't be installed: there is no folder for programs.")?;
    let me = env::current_exe().map_err(|e| failed(&e))?;
    if !is_here() {
        fs::create_dir_all(&folder).map_err(|e| failed(&e))?;
        let fresh = program.with_extension("new");
        fs::copy(&me, &fresh).and_then(|_| fs::rename(&fresh, &program)).map_err(|e| {
            let _ = fs::remove_file(&fresh);
            failed(&e)
        })?;
    }
    // An update doesn't bring back a shortcut that was removed from the desktop.
    if !status().start_menu {
        shortcut(desktop())?;
    }
    shortcut(start_menu())?;
    register(&program, &folder).map_err(|e| failed(&e))
}

/// Puts this newer program in the place of the installed one, and opens that.
pub fn update() {
    if let Err(e) = install() {
        crate::win::complain(&e);
    }
    crate::win::let_go();
    if let Some(program) = program() {
        let _ = Command::new(program).spawn();
    }
}

pub fn set_desktop(on: bool) -> Result<(), String> {
    match (on, desktop()) {
        (true, path) => shortcut(path),
        (false, Some(path)) if path.is_file() => fs::remove_file(path).map_err(|e| format!("The shortcut can't be removed: {e}")),
        _ => Ok(()),
    }
}

/// Starts it in the background with Windows, so that shortcuts work right away.
pub fn set_autostart(on: bool) -> Result<(), String> {
    let result = unsafe {
        if on {
            let program = program().filter(|p| p.is_file()).ok_or("Install Synesthesia first.")?;
            let command = wide(format!("\"{}\" --background", program.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, AT_START, w!("Synesthesia"), REG_SZ.0, Some(command.as_ptr() as _), command.len() as u32 * 2)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, AT_START, w!("Synesthesia"))
        }
    };
    result.ok().map_err(|e| format!("Windows didn't save that: {}", e.message()))
}

fn shortcut(at: Option<PathBuf>) -> Result<(), String> {
    let make = || -> Option<windows::core::Result<()>> {
        let (at, program, folder) = (wide(at?), wide(program()?), wide(folder()?));
        Some(unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).and_then(|link: IShellLinkW| {
                link.SetPath(PCWSTR(program.as_ptr()))?;
                link.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
                link.SetDescription(w!("Turns YouTube links into sounds"))?;
                link.SetIconLocation(PCWSTR(program.as_ptr()), 0)?;
                link.cast::<IPersistFile>()?.Save(PCWSTR(at.as_ptr()), true)
            })
        })
    };
    match make() {
        Some(Ok(())) => Ok(()),
        Some(Err(e)) => Err(format!("The shortcut can't be made: {}", e.message())),
        None => Err("The shortcut can't be made: Windows didn't say where.".into()),
    }
}

/// The entry under Installed apps, from where it can be removed again.
fn register(program: &std::path::Path, folder: &std::path::Path) -> windows::core::Result<()> {
    let quoted = format!("\"{}\"", program.display());
    let texts = [
        (w!("DisplayName"), NAME.to_owned()),
        (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").to_owned()),
        (w!("DisplayIcon"), quoted.clone()),
        (w!("InstallLocation"), folder.display().to_string()),
        (w!("UninstallString"), format!("{quoted} --uninstall")),
    ];
    let size = fs::metadata(program).map_or(0, |m| m.len() / 1024) as u32;
    unsafe {
        for (name, value) in texts {
            let value = wide(value);
            RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_SZ.0, Some(value.as_ptr() as _), value.len() as u32 * 2).ok()?;
        }
        for (name, value) in [(w!("EstimatedSize"), size), (w!("NoModify"), 1), (w!("NoRepair"), 1)] {
            RegSetKeyValueW(HKEY_CURRENT_USER, ENTRY, name, REG_DWORD.0, Some(&value as *const u32 as _), 4).ok()?;
        }
    }
    Ok(())
}

/// Takes the program away again. Sounds, keys and settings stay.
pub fn uninstall() {
    if !crate::win::ask("Remove Synesthesia from this PC?\n\nYour sounds stay, and so do any keys on a Stream Deck or GoXLR. Keyboard shortcuts and MIDI pads stop working.") {
        return;
    }
    for link in [start_menu(), desktop()].into_iter().flatten() {
        let _ = fs::remove_file(link);
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, ENTRY);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, AT_START, w!("Synesthesia"));
    }
    let _ = fs::remove_dir_all(crate::data_folder()); // the browser part's cache
    if let (true, Some(program), Some(folder)) = (is_here(), program(), folder()) {
        // A running program can't delete itself, so this waits until it has ended.
        let command = format!("/d /c ping -n 3 127.0.0.1 >nul & del \"{}\" & rmdir \"{}\"", program.display(), folder.display());
        let _ = Command::new("cmd.exe").raw_arg(command).current_dir(env::temp_dir()).creation_flags(NO_WINDOW).spawn();
    }
}
