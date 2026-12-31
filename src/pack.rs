//! Sounds in one file: a backup of everything, or a pack for somebody else. Both are a normal zip.
//! The sounds are right in it under their own names, so any program can use them. What only
//! Synesthesia needs is in a folder beside them.
//!
//! A pack can come from anybody, so nothing in it decides where a file goes or what is opened.

use crate::library::{clean_name, Sound};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const LIST: &str = "synesthesia/list.json";
/// Raised when an older Synesthesia couldn't read it any more.
const VERSION: u32 = 1;
/// No sound of three hours is bigger than this, and no list of sounds comes near the other one.
const BIGGEST: u64 = 4_000_000_000;
const BIGGEST_LIST: u64 = 200_000_000;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Backup,
    Pack,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct About {
    pub kind: Kind,
    pub version: u32,
    pub name: String,
    /// Seconds since 1970.
    pub made: u64,
    #[serde(default)]
    pub settings: Value,
    #[serde(default)]
    pub sounds: Vec<Entry>,
}

/// A sound, and what its files are called in the zip.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub sound: Sound,
    pub file: Option<String>,
    pub original: Option<String>,
    pub picture: Option<String>,
}

/// A sound that goes into the zip, with those of its files that should come along.
pub struct Item {
    pub sound: Sound,
    pub file: Option<PathBuf>,
    pub original: Option<PathBuf>,
    pub picture: Option<PathBuf>,
}

impl About {
    pub fn new(kind: Kind, name: String, made: u64, settings: Value) -> Self {
        Self { kind, version: VERSION, name, made, settings, sounds: Vec::new() }
    }
}

/// Writes next to the old file first, so what is there is only replaced by a whole one.
pub fn write(to: &Path, about: About, items: Vec<Item>, tell: impl Fn(f64)) -> Result<(), String> {
    let mut partial = to.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let result = fill(&partial, about, items, tell).and_then(|_| fs::rename(&partial, to));
    result.map_err(|e| {
        let _ = fs::remove_file(&partial);
        format!("The file can't be saved: {e}")
    })
}

fn fill(to: &Path, mut about: About, items: Vec<Item>, tell: impl Fn(f64)) -> io::Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(to)?));
    let size = |f: &Option<PathBuf>| f.as_ref().and_then(|f| fs::metadata(f).ok()).map_or(0, |m| m.len());
    let all = items.iter().map(|i| size(&i.file) + size(&i.original) + size(&i.picture)).sum::<u64>().max(1);
    let (mut done, mut names) = (0, HashSet::new());
    let mut add = |zip: &mut ZipWriter<_>, name: String, from: &Path| -> io::Result<String> {
        let mut from = File::open(from)?;
        // Only these get smaller. Everything else is compressed already.
        let how = if name.ends_with(".wav") { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        zip.start_file(&name, SimpleFileOptions::default().compression_method(how).large_file(from.metadata()?.len() > 3_000_000_000))?;
        let mut piece = vec![0; 1 << 20];
        loop {
            let n = from.read(&mut piece)?;
            if n == 0 {
                return Ok(name);
            }
            zip.write_all(&piece[..n])?;
            done += n as u64;
            tell(done as f64 / all as f64);
        }
    };
    for (n, item) in items.into_iter().enumerate() {
        let kind = |f: &Path| f.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let file = match &item.file {
            Some(f) => {
                let (name, kind) = (clean_name(&item.sound.name), kind(f));
                let free = (1..).map(|n| if n == 1 { format!("{name}.{kind}") } else { format!("{name} ({n}).{kind}") }).find(|name| names.insert(name.to_lowercase()));
                Some(add(&mut zip, free.unwrap_or_default(), f)?)
            }
            None => None,
        };
        let mut beside = |f: &Option<PathBuf>| f.as_ref().map(|f| add(&mut zip, format!("synesthesia/{}.{}", n + 1, kind(f)), f)).transpose();
        let (original, picture) = (beside(&item.original)?, beside(&item.picture)?);
        about.sounds.push(Entry { sound: item.sound, file, original, picture });
    }
    zip.start_file(LIST, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))?;
    zip.write_all(&serde_json::to_vec(&about)?)?;
    zip.finish()?.into_inner()?.sync_all()
}

pub struct Pack {
    pub about: About,
    zip: ZipArchive<BufReader<File>>,
}

pub fn open(file: &Path) -> Result<Pack, String> {
    const OTHER: &str = "This zip isn't a pack or a backup from Synesthesia. If there are sounds in it, unpack it first and then import those.";
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    let zip = File::open(file).map_err(|e| format!("The file can't be opened: {e}"))?;
    let mut zip = ZipArchive::new(BufReader::new(zip)).map_err(|_| "This zip can't be read. It may not have been copied completely.")?;
    let mut text = String::new();
    zip.by_name(LIST).map_err(|_| OTHER)?.take(BIGGEST_LIST).read_to_string(&mut text).map_err(|_| OTHER)?;
    if serde_json::from_str::<Version>(&text).map_err(|_| OTHER)?.version > VERSION {
        return Err("This was made with a newer Synesthesia. Update yours first, and then open it again.".into());
    }
    Ok(Pack { about: serde_json::from_str(&text).map_err(|_| OTHER)?, zip })
}

impl Pack {
    /// Unpacks one file to a place that was chosen here.
    pub fn extract(&mut self, name: &str, to: &Path) -> Result<(), String> {
        let from = self.zip.by_name(name).map_err(|_| "A file is missing in it.")?;
        let copy = || {
            let mut from = from.take(BIGGEST + 1);
            let n = io::copy(&mut from, &mut File::create(to)?)?;
            if n > BIGGEST { Err(io::Error::other("it is too big")) } else { Ok(()) }
        };
        copy().map_err(|e| {
            let _ = fs::remove_file(to);
            format!("A sound can't be unpacked: {e}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sound(name: &str) -> Sound {
        serde_json::from_value(json!({ "id": "a1", "video": "", "name": name, "video_title": name, "author": "", "seconds": 2.0, "start": 0.0, "end": 2.0, "volume": 50, "press": 1, "peaks": [1], "file": "", "created": 5, "key": null })).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("synesthesia-pack-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn there_and_back() {
        let dir = folder("back");
        let (a, b, to) = (dir.join("a.wav"), dir.join("b.mp3"), dir.join("Ünser 🎉 pack.zip"));
        fs::write(&a, vec![7; 3_000_000]).unwrap();
        fs::write(&b, b"mp3").unwrap();
        fs::write(&to, b"what was here before").unwrap();
        let items = vec![
            Item { sound: sound("Air/horn 🎺"), file: Some(a.clone()), original: Some(b.clone()), picture: None },
            Item { sound: sound("air horn 🎺"), file: Some(a.clone()), original: None, picture: Some(b.clone()) },
            Item { sound: sound("..\\..\\evil"), file: None, original: Some(b.clone()), picture: None },
        ];
        let part = std::cell::Cell::new(0.0);
        write(&to, About::new(Kind::Pack, "Mine".into(), 9, Value::Null), items, |p| part.set(p)).unwrap();
        assert_eq!(part.get(), 1.0);
        assert!(fs::metadata(&to).unwrap().len() < 100_000, "a WAV gets smaller");
        let mut pack = open(&to).unwrap();
        assert_eq!((pack.about.kind, pack.about.name.as_str(), pack.about.made, pack.about.sounds.len()), (Kind::Pack, "Mine", 9, 3));
        let [x, y, z] = &pack.about.sounds.clone()[..] else { panic!() };
        assert_eq!((x.file.as_deref(), y.file.as_deref(), z.file.as_deref()), (Some("Air horn 🎺.wav"), Some("air horn 🎺 (2).wav"), None));
        assert_eq!((x.original.as_deref(), y.picture.as_deref(), x.sound.name.as_str()), (Some("synesthesia/1.mp3"), Some("synesthesia/2.mp3"), "Air/horn 🎺"));
        let out = dir.join("out");
        pack.extract(x.file.as_deref().unwrap(), &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), fs::read(&a).unwrap());
        assert!(pack.extract("../a.wav", &out).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "partial")).count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_is_no_pack() {
        let dir = folder("none");
        let file = dir.join("x.zip");
        let why = || open(&file).map(drop).unwrap_err();
        fs::write(&file, b"no zip at all").unwrap();
        assert!(why().contains("can't be read"));
        let make = |name: &str, text: &str| {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            zip.finish().unwrap();
        };
        make("song.mp3", "");
        assert!(why().contains("unpack it first"));
        make(LIST, "{}");
        assert!(why().contains("unpack it first"));
        make(LIST, r#"{ "version": 2, "kind": "something new" }"#);
        assert!(why().contains("newer"));
        // A file that can't be written leaves what was there, and nothing half done.
        let gone = Item { sound: sound("a"), file: Some(dir.join("gone.wav")), original: None, picture: None };
        fs::write(&file, b"old").unwrap();
        assert!(write(&file, About::new(Kind::Backup, String::new(), 0, Value::Null), vec![gone], |_| ()).is_err());
        assert_eq!((fs::read(&file).unwrap(), fs::read_dir(&dir).unwrap().count()), (b"old".to_vec(), 1));
        fs::remove_dir_all(&dir).unwrap();
    }
}
