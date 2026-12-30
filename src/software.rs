//! Other programs: the software of devices, and virtual soundboards like Voicemod.
//!
//! Only Soundpad has a way for other programs to add a sound. With every other
//! soundboard the sound is handed over: its location is copied and the program opened,
//! so it only has to be pasted there. Their own files are left alone.

use crate::win;
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::channel,
    time::{Duration, Instant},
};
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Device,
    Soundboard,
    /// A soundboard that takes sounds from other programs.
    Direct,
}

/// What it is called in the Start menu, by which it is also found.
const KNOWN: [(&str, Kind); 13] = [
    ("GoXLR Utility", Kind::Device),
    ("GoXLR App", Kind::Device),
    ("Voicemod", Kind::Soundboard),
    ("Soundpad", Kind::Direct),
    ("Hindsight", Kind::Soundboard),
    ("Resanance", Kind::Soundboard),
    ("Soundux", Kind::Soundboard),
    ("EXP Soundboard", Kind::Soundboard),
    ("Wave Link", Kind::Device),
    ("iCUE", Kind::Device),
    ("Loupedeck", Kind::Device),
    ("Touch Portal", Kind::Device),
    ("Voicemeeter", Kind::Device),
];
/// The id of a program the person has chosen, instead of one from the list.
pub const OTHER: &str = "other";
const SOUNDPAD: &str = r"\\.\pipe\sp_remote_control";

#[derive(Serialize, Clone, Debug)]
pub struct Program {
    /// Its name in the list above, or `OTHER`.
    pub id: String,
    pub name: String,
    #[serde(skip)]
    file: PathBuf,
    #[serde(skip)]
    kind: Kind,
}

impl Program {
    pub fn chosen(file: &Path) -> Self {
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Self { id: OTHER.into(), name, file: file.to_owned(), kind: Kind::Soundboard }
    }
    pub fn is_soundboard(&self) -> bool {
        self.kind != Kind::Device
    }
    pub fn is_direct(&self) -> bool {
        self.kind == Kind::Direct
    }
    pub fn open(&self) -> Result<(), String> {
        if !self.file.exists() {
            return Err(format!("{} isn't there any more. Choose it again.", self.name));
        }
        win::open(&self.file);
        Ok(())
    }

    /// Adds a sound to it, or gets everything ready so that the person only has to paste it.
    pub fn give(&self, sound: &Path) -> Result<(), String> {
        if !self.is_direct() {
            self.open()?;
            return win::copy_file(sound);
        }
        if !Path::new(SOUNDPAD).exists() && !waits(SOUNDPAD) {
            self.open()?;
            let until = Instant::now() + Duration::from_secs(20);
            while !waits(SOUNDPAD) {
                if Instant::now() > until {
                    return Err(format!("{} doesn't answer. Try again when it is open.", self.name));
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        add_to_soundpad(SOUNDPAD, sound)
    }
}

/// Every known program that is on this PC, found by its place in the Start menu.
pub fn installed() -> Vec<Program> {
    let mut links = Vec::new();
    for folder in [&FOLDERID_Programs, &FOLDERID_CommonPrograms].into_iter().filter_map(win::known_folder) {
        collect(&folder, 3, &mut links);
    }
    KNOWN.iter().filter_map(|&(name, kind)| {
        let file = links.iter().find(|l| fits(&l.file_stem().unwrap_or_default().to_string_lossy(), name))?.clone();
        Some(Program { id: name.into(), name: name.into(), file, kind })
    }).collect()
}

fn collect(folder: &Path, depth: u8, links: &mut Vec<PathBuf>) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            // What is in Startup may open a program without its window.
            if depth > 0 && e.file_name() != "Startup" {
                collect(&path, depth - 1, links);
            }
        } else if path.extension().is_some_and(|x| ["lnk", "url", "appref-ms"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
            links.push(path);
        }
    }
}

/// "Voicemod" and "Voicemod V3", but not "Voicemod Help".
fn fits(link: &str, name: &str) -> bool {
    let (link, name) = (link.to_lowercase(), name.to_lowercase());
    link.strip_prefix(&name).is_some_and(|rest| rest.is_empty() || (rest.starts_with(' ') && rest.trim_start().trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit())))
}

/// Whether a program listens at this pipe. Looking at the list doesn't disturb it.
fn waits(pipe: &str) -> bool {
    let name = pipe.trim_start_matches(r"\\.\pipe\");
    fs::read_dir(r"\\.\pipe\").is_ok_and(|all| all.flatten().any(|p| p.file_name() == name))
}

/// Soundpad's remote control: one line of text there, one back. It answers R-200 when it worked.
/// See leppsoft.com/soundpad/rc
fn add_to_soundpad(pipe: &str, sound: &Path) -> Result<(), String> {
    let (tx, rx) = channel();
    let (pipe, line) = (pipe.to_owned(), format!("DoAddSound(\"{}\")", sound.display()));
    std::thread::spawn(move || {
        let ask = || -> std::io::Result<String> {
            let mut pipe = OpenOptions::new().read(true).write(true).open(pipe)?;
            pipe.write_all(line.as_bytes())?;
            let mut answer = [0; 4096];
            let long = pipe.read(&mut answer)?;
            Ok(String::from_utf8_lossy(&answer[..long]).trim_matches(['\0', ' ', '\r', '\n']).to_owned())
        };
        let _ = tx.send(ask());
    });
    match rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Ok(a)) if a.starts_with("R-200") => Ok(()),
        Ok(Ok(a)) => Err(format!("Soundpad didn't take the sound. The trial version doesn't allow this. It said: {a}")),
        Ok(Err(e)) => Err(format!("Soundpad can't be reached: {e}")),
        Err(_) => Err("Soundpad doesn't answer. Try again, or restart it.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::wide;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::CloseHandle,
            Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX},
            System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_MESSAGE},
        },
    };

    #[test]
    fn names_in_the_start_menu() {
        for good in ["Voicemod", "voicemod V3", "Voicemod 3.1"] {
            assert!(fits(good, "Voicemod"), "{good}");
        }
        for bad in ["Voicemod Help", "Uninstall Voicemod", "Voicemods", "Voice"] {
            assert!(!fits(bad, "Voicemod"), "{bad}");
        }
    }

    /// Plays Soundpad's part once: answers `answer`, and returns what it was asked.
    fn pretend(pipe: &str, answer: &'static str) -> std::thread::JoinHandle<String> {
        let name = wide(pipe);
        let server = unsafe { CreateNamedPipeW(PCWSTR(name.as_ptr()), PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE, 1, 4096, 4096, 0, None) };
        let server = server.0 as usize;
        std::thread::spawn(move || unsafe {
            let server = windows::Win32::Foundation::HANDLE(server as _);
            let _ = ConnectNamedPipe(server, None);
            let (mut asked, mut long) = ([0; 4096], 0);
            ReadFile(server, Some(&mut asked), Some(&mut long), None).unwrap();
            WriteFile(server, Some(answer.as_bytes()), None, None).unwrap();
            let _ = FlushFileBuffers(server);
            let _ = CloseHandle(server);
            String::from_utf8_lossy(&asked[..long as usize]).into_owned()
        })
    }

    #[test]
    fn soundpad_is_asked_the_right_way() {
        let pipe = format!(r"\\.\pipe\synesthesia-test-{}", std::process::id());
        assert!(!waits(&pipe));
        let server = pretend(&pipe, "R-200");
        assert!(waits(&pipe));
        assert_eq!(add_to_soundpad(&pipe, Path::new(r"C:\My sounds\a (2).wav")), Ok(()));
        assert_eq!(server.join().unwrap(), r#"DoAddSound("C:\My sounds\a (2).wav")"#);
        let server = pretend(&pipe, "R-403: Not in the trial version");
        assert!(add_to_soundpad(&pipe, Path::new("a.wav")).unwrap_err().contains("trial"));
        server.join().unwrap();
        assert!(add_to_soundpad(&pipe, Path::new("a.wav")).is_err(), "nobody is there");
    }

    /// Only looks: `cargo test -- --ignored --nocapture real_programs`
    #[test]
    #[ignore]
    fn real_programs() {
        for p in installed() {
            println!("found {} ({:?}) at {}", p.name, p.kind, p.file.display());
        }
        println!("found a Stream Deck: {}", win::stream_deck());
    }
}
