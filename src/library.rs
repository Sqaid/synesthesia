//! Settings and the list of sounds, kept as two small files in %APPDATA%\Synesthesia.
//! The sounds themselves are in the person's Music folder.

use crate::{audio::Finish, deck::Spot, encode::Format, pads::Trigger};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// The version chosen when installing. Lite only downloads and edits, and leaves every
    /// device and soundboard alone. Nothing means it wasn't chosen yet, which works like Full.
    pub lite: Option<bool>,
    /// The device that was chosen. Empty means the first one that is found.
    pub device: String,
    /// Keep shortcuts and pads working when the window is closed.
    pub background: bool,
    /// "same" as the other sound keys, "" for the Windows default, or a device id.
    pub output: String,
    pub volume: u8,
    /// Stream Deck's `actionType`: 0 overlap, 1 start and stop, 2 restart, 3 loop.
    pub press: u8,
    /// The page new sounds go to. Nothing means: where the other sounds are.
    pub page: Option<Spot>,
    /// Put the video's thumbnail on the key of a new sound.
    pub thumbnail: bool,
    /// Make a new sound as loud as the others.
    pub normalize: bool,
    /// What a new sound is saved as.
    pub format: Format,
    /// The order of the sounds in the window, as one of its `ORDERS`.
    pub sort: String,
    /// Look for a newer Synesthesia once a day.
    pub check_updates: bool,
    /// What the button at the top opens: "streamdeck", a program from `software.rs`, or
    /// `software_file`. Empty means the Stream Deck app if there is one, or else what fits best.
    pub software: String,
    pub software_file: Option<PathBuf>,
    /// A soundboard that isn't in the list of known ones.
    pub soundboard_file: Option<PathBuf>,
    /// Whether the hidden jokes in the window may show up.
    pub easter_eggs: bool,
    /// Fills in the link of the YouTube video that is open in the browser.
    pub link_key: Option<Trigger>,
    /// The Stream Deck key that does the same.
    pub link_deck: Option<String>,
    pub folder: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self { lite: None, device: String::new(), background: true, output: "same".into(), volume: 50, press: 1, page: None, thumbnail: false, normalize: false, format: Format::Wav, sort: "new".into(), check_updates: true, software: String::new(), software_file: None, soundboard_file: None, easter_eggs: true, link_key: None, link_deck: None, folder: PathBuf::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Sound {
    pub id: String,
    /// Empty if it came from a file and not from YouTube.
    pub video: String,
    /// What kind of file the untouched original is.
    #[serde(default = "m4a")]
    pub original: String,
    pub name: String,
    pub video_title: String,
    pub author: String,
    /// Length of the whole video.
    pub seconds: f64,
    pub start: f64,
    pub end: f64,
    pub volume: u8,
    pub press: u8,
    pub peaks: Vec<u8>,
    pub file: PathBuf,
    /// How big that file is.
    #[serde(default)]
    pub bytes: u64,
    /// Seconds since 1970.
    pub created: u64,
    /// Its key shows the thumbnail of the video.
    #[serde(default)]
    pub thumbnail: bool,
    /// Its loudness is evened out, by making it `gain` times as loud as the original.
    #[serde(default)]
    pub normalize: bool,
    #[serde(default = "one")]
    pub gain: f64,
    /// Deep fried, nuked, in low quality, and without pops.
    #[serde(default)]
    pub fry: bool,
    #[serde(default)]
    pub nuke: bool,
    #[serde(default)]
    pub low: bool,
    #[serde(default)]
    pub pops: bool,
    /// How low the quality is if it is `low`, from 0 to 100. It was always this half before.
    #[serde(default = "half")]
    pub amount: u8,
    /// The same for how deep fried it is.
    #[serde(default = "half")]
    pub fry_amount: u8,
    /// How many times as fast, how many semitones higher, two fades in seconds, and how many dB louder.
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default)]
    pub boost: f64,
    /// The name without what Synesthesia added to tell a copy apart. Nothing if the person chose the name.
    #[serde(default)]
    pub base: Option<String>,
    /// The key that plays it: Stream Deck's id for it, or one from `goxlr.rs`.
    pub key: Option<String>,
    /// The virtual soundboard it was added to.
    #[serde(default)]
    pub given: Option<String>,
    /// A shortcut or MIDI pad that plays it.
    #[serde(default)]
    pub trigger: Option<Trigger>,
}

fn m4a() -> String {
    "m4a".into()
}

pub fn half() -> u8 {
    50
}

fn one() -> f64 {
    1.0
}

impl Sound {
    pub fn finish(&self) -> Finish {
        Finish { normalize: self.normalize, fry: self.fry, nuke: self.nuke, low: self.low, pops: self.pops, amount: self.amount, fry_amount: self.fry_amount, speed: self.speed, pitch: self.pitch, fade_in: self.fade_in, fade_out: self.fade_out, boost: self.boost }
    }

    pub fn weigh(&mut self) {
        self.bytes = fs::metadata(&self.file).map_or(0, |m| m.len());
    }

    /// The untouched original, kept so the sound can be trimmed again.
    pub fn untouched(&self) -> PathBuf {
        self.extra(&self.original)
    }

    /// What is kept beside a sound: the original and the pictures.
    pub fn extra(&self, extension: &str) -> PathBuf {
        extras(self.file.parent().unwrap_or(Path::new(""))).join(format!("{}.{extension}", self.id))
    }
}

pub fn extras(folder: &Path) -> PathBuf {
    folder.join(".synesthesia")
}

pub fn load<T: DeserializeOwned + Default>(file: &Path) -> T {
    let Ok(text) = fs::read_to_string(file) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        // Never throw away a file that can't be read; the next save would replace it.
        let _ = fs::rename(file, file.with_extension("broken.json"));
        T::default()
    })
}

/// Writes next to the old file first, so a crash can't leave half of one.
pub fn save<T: Serialize>(file: &Path, value: &T) -> Result<(), String> {
    let partial = file.with_extension("tmp");
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(&partial, text).and_then(|_| fs::rename(&partial, file)).map_err(|e| format!("Your settings can't be saved: {e}"))
}

/// A short name from a video title: no "(Official Video)", no "[HD]".
pub fn short_name(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' | '【' | '（' => depth += 1,
            ')' | ']' | '】' | '）' => depth = (depth - 1).max(0),
            c if depth == 0 => out.push(if c.is_control() { ' ' } else { c }),
            _ => {}
        }
    }
    let tidy = |s: &str| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        s.trim_matches([' ', '-', '|', '–', '—', ':', ',', '.']).to_owned()
    };
    // "Title | #hashtag | Channel": the first part is the name.
    if let Some((first, _)) = out.split_once(" | ").filter(|(first, _)| tidy(first).chars().count() > 2) {
        out = first.to_owned();
    }
    let name = match tidy(&out) {
        n if n.is_empty() => tidy(title),
        n => n,
    };
    let name: String = name.chars().take(60).collect();
    if name.trim().is_empty() { "Sound".into() } else { name.trim_end().to_owned() }
}

/// A name that Windows accepts for a file, without what comes after the dot.
pub fn clean_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let mut clean = clean.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(['.', ' ']).to_owned();
    let device = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str())
        || (device.len() == 4 && (device.starts_with("COM") || device.starts_with("LPT")) && device.ends_with(|c: char| c.is_ascii_digit()));
    if clean.is_empty() || reserved {
        clean = format!("Sound {clean}").trim_end().to_owned();
    }
    clean
}

/// A free file name in `folder` that Windows accepts.
pub fn free_file(folder: &Path, name: &str, format: Format) -> PathBuf {
    let clean = clean_name(name);
    (1..)
        .map(|n| folder.join(if n == 1 { format!("{clean}.{}", format.extension()) } else { format!("{clean} ({n}).{}", format.extension()) }))
        .find(|p| !p.exists())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(short_name("Metal Pipe Falling (Sound Effect) [HD]"), "Metal Pipe Falling");
        assert_eq!(short_name("Artist - Song (Official Video)"), "Artist - Song");
        assert_eq!(short_name("Baby Shark Dance | #babyshark Most Viewed Video | Animal Songs"), "Baby Shark Dance");
        assert_eq!(short_name("| | odd"), "odd");
        assert_eq!(short_name("【公式】テスト"), "テスト");
        assert_eq!(short_name("(only brackets)"), "(only brackets)");
        assert_eq!(short_name("lost) bracket"), "lost bracket");
        assert_eq!(short_name("  "), "Sound");
        assert_eq!(short_name(&"x".repeat(200)).len(), 60);
    }

    #[test]
    fn files() {
        let at = |n: &str| free_file(Path::new("Z:\\none"), n, Format::Wav).file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(at("AC/DC: what?"), "AC DC what.wav");
        assert_eq!(at("con"), "Sound con.wav");
        assert_eq!(at("COM1.x"), "Sound COM1.x.wav");
        assert_eq!(at("..\\..\\evil"), "evil.wav");
        assert_eq!(at("???"), "Sound.wav");
    }

    #[test]
    fn a_name_in_use_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("synesthesia-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.wav"), "").unwrap();
        assert_eq!(free_file(&dir, "a", Format::Mp3), dir.join("a.mp3"));
        let next = free_file(&dir, "a", Format::Wav);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(next, dir.join("a (2).wav"));
    }

    #[test]
    fn old_settings_files_still_load() {
        let c: Config = serde_json::from_str(r#"{"volume": 80, "from_the_future": 1}"#).unwrap();
        assert_eq!((c.volume, c.press, c.output.as_str()), (80, 1, "same"));
        assert!(c.easter_eggs, "they stay on for people who had them");
    }
}
