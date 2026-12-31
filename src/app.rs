//! What happens when something is pressed in the window.

use crate::{
    audio::{self, Finish},
    browser,
    deck::{key_title, new_page, plan, usual_output, Deck, Page, Picture, Plan, Play, Put, Spot, Taken, NOT_RUNNING},
    encode::Format,
    goxlr::{self, Goxlr},
    library::{self, Config, Sound},
    pack::{self, About, Entry, Item, Kind, Pack},
    pads::{self, Hit, Pads, Trigger},
    picture,
    player::Player,
    setup,
    software::{self, Program},
    update::{self, Source, Update},
    win,
    youtube::{self, YouTube},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// Longer videos are opened for trimming instead of being put on a key whole.
const WHOLE: f64 = 600.0;
const LONGEST: f64 = 3.0 * 3600.0;
/// The files that can be imported.
const KINDS: [&str; 11] = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "mp4", "m4v", "m4b", "mov"];
/// The settings that a backup brings back, besides the hotkey. The others are about one PC.
const MOVABLE: [&str; 10] = ["background", "output", "volume", "press", "thumbnail", "normalize", "format", "sort", "check_updates", "easter_eggs"];
/// Of a video, or a file bigger than this, only the sound is kept.
const BIG: u64 = 100_000_000;
/// The device that is no device: Synesthesia plays these sounds itself.
const OWN: &str = "own";
/// Virtual soundboards are devices too. This comes before the id of the program.
const BOARD: &str = "app|";
/// What the YouTube hotkey is called among the shortcuts, where the others have the id of their sound.
const LINK: &str = "link";
/// The switch that makes Synesthesia do the same as that hotkey.
pub const LINK_SWITCH: &str = "--link";

pub struct App {
    emit: Box<dyn Fn(&str, Value) + Send + Sync>,
    settings: PathBuf,
    config: Mutex<Config>,
    sounds: Mutex<Vec<Sound>>,
    youtube: YouTube,
    deck: Deck,
    goxlr: Goxlr,
    player: Player,
    pads: OnceLock<Pads>,
    /// Downloads the person has stopped.
    stopped: Mutex<HashSet<String>>,
    /// It was started to fill in a link, which has to wait until the window is ready.
    link_first: AtomicBool,
    /// A newer Synesthesia that was found.
    update: Mutex<Option<Update>>,
    /// For the sound that is being edited, with its id: the detailed waveform, and how it sounds with effects.
    waveform: Mutex<(String, Vec<u8>)>,
    preview: Mutex<(String, Vec<u8>)>,
    /// Sounds that are only there while they are being edited, or until they are on a key.
    /// The first ones come with what their key was like before.
    fresh: Mutex<HashMap<String, Value>>,
    undo: Mutex<Option<Undo>>,
}

/// Where a sound goes: a device and maybe a key on it, or a shortcut.
#[derive(Deserialize)]
struct Goal {
    device: String,
    spot: Option<Spot>,
    /// The window has said that a sound will move to a new page to make room for the arrow.
    may_move: bool,
    trigger: Option<Trigger>,
}

#[derive(Deserialize)]
struct Add {
    /// Made up by the window, to tell downloads apart.
    job: String,
    link: String,
    /// Nothing means that it is only kept, so it can be edited before it goes on a key.
    goal: Option<Goal>,
}

/// How to undo the last change to a key, if that takes more than another change. With the id of the sound.
enum Undo {
    /// The key was made in the Stream Deck app, and was like this before the sound was saved.
    Saved(String, Value),
    /// The key was taken off. `fresh` means that its sound was only there while it was being edited.
    Taken { id: String, old: Taken, fresh: bool },
}

/// A file that was chosen, by its path, or dropped on the window, by the name it was taken in under.
#[derive(Deserialize)]
struct Import {
    path: Option<PathBuf>,
    upload: Option<String>,
    name: String,
    /// Nothing means that it only goes to the other sounds.
    goal: Option<Goal>,
}

#[derive(Deserialize)]
struct MakePack {
    to: PathBuf,
    name: String,
    ids: Vec<String>,
    /// Also the untouched originals, so the sounds can be trimmed again.
    originals: bool,
}

/// A backup or a pack, by its path, or as the name it was dropped under.
#[derive(Deserialize)]
struct OpenPack {
    path: Option<PathBuf>,
    upload: Option<String>,
    #[serde(default)]
    settings: bool,
}

impl OpenPack {
    fn file(&self) -> Result<PathBuf, String> {
        self.upload.as_deref().and_then(upload).or(self.path.clone()).ok_or("Choose a file first.".into())
    }
}

/// A sound the way it is heard, as if that was the original.
fn finished(s: &Sound) -> Sound {
    let mut s = s.clone();
    let f = Finish::default();
    (s.normalize, s.fry, s.nuke, s.low, s.pops, s.amount, s.fry_amount) = (f.normalize, f.fry, f.nuke, f.low, f.pops, f.amount, f.fry_amount);
    s.seconds = (s.end - s.start) / s.speed;
    (s.speed, s.pitch, s.fade_in, s.fade_out, s.boost) = (f.speed, f.pitch, f.fade_in, f.fade_out, f.boost);
    (s.start, s.end, s.gain, s.base, s.peaks) = (0.0, s.seconds, 1.0, None, Vec::new());
    s
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// A sound whose untouched original is in its place already.
struct New {
    id: String,
    video: String,
    original: String,
    name: String,
    title: String,
    author: String,
    start: f64,
    /// It is on a key like this, so it isn't shortened or changed.
    as_it_is: bool,
}

/// What came of putting a sound on a key.
struct Placed {
    sound: Sound,
    /// Another key went to the new page with it.
    moved: bool,
    warning: Option<String>,
}

#[derive(Deserialize)]
struct Edit {
    id: String,
    name: String,
    start: f64,
    end: f64,
    volume: u8,
    press: u8,
    thumbnail: bool,
    finish: Finish,
    format: Format,
    trigger: Option<Trigger>,
    /// The name without what was added to tell a copy apart.
    #[serde(default)]
    base: Option<String>,
}

impl Edit {
    /// Changes everything about a sound but its file, its key and its shortcut.
    fn apply(&self, s: &mut Sound) -> Result<(), String> {
        let name = self.name.trim();
        if !name.is_empty() {
            s.name = name.chars().take(60).collect();
        }
        s.start = self.start.clamp(0.0, s.seconds);
        s.end = self.end.clamp(0.0, s.seconds);
        if s.end - s.start < 0.05 {
            return Err("Choose a longer part.".into());
        }
        (s.volume, s.press, s.thumbnail) = (self.volume.min(100), self.press.min(3), self.thumbnail);
        let f = self.finish.sane();
        (s.normalize, s.fry, s.nuke, s.low, s.pops) = (f.normalize, f.fry, f.nuke, f.low, f.pops);
        (s.amount, s.fry_amount) = (f.amount, f.fry_amount);
        (s.speed, s.pitch, s.fade_in, s.fade_out, s.boost) = (f.speed, f.pitch, f.fade_in, f.fade_out, f.boost);
        s.base = self.base.clone().filter(|b| s.name.starts_with(b.as_str()));
        Ok(())
    }
}

/// The GitHub page of the developer, if this copy was built with one.
fn contact() -> Option<&'static str> {
    Some(env!("CARGO_PKG_HOMEPAGE")).filter(|page| page.starts_with("https://github.com/"))
}

/// Where dropped files wait until they are imported.
fn upload_folder() -> PathBuf {
    crate::data_folder().join("Import")
}

fn upload(id: &str) -> Option<PathBuf> {
    let fine = !id.is_empty() && id.len() < 80 && !id.starts_with('.') && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
    fine.then(|| upload_folder().join(id))
}

fn extension(name: &str) -> String {
    Path::new(name).extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

/// Every sound gets an id of its own from the time.
fn new_id() -> String {
    static LAST: Mutex<u128> = Mutex::new(0);
    let mut last = lock(&LAST);
    *last = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos().max(*last + 1);
    format!("{:x}", *last)
}

fn update_folder() -> PathBuf {
    crate::data_folder().join("Update")
}

fn args<T: for<'a> Deserialize<'a>>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("Something went wrong in Synesthesia: {e}"))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A plan for the window, or why there is none.
fn say(plan: Result<Plan, String>) -> Value {
    plan.map_or_else(|why| json!({ "kind": "full", "why": why }), |p| json!(p))
}

impl App {
    pub fn new(emit: Box<dyn Fn(&str, Value) + Send + Sync>) -> Arc<Self> {
        let settings = env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("Synesthesia");
        let _ = fs::create_dir_all(&settings);
        let mut config: Config = library::load(&settings.join("config.json"));
        if config.folder.as_os_str().is_empty() {
            config.folder = win::music_folder().unwrap_or_else(|| settings.clone()).join("Synesthesia");
        }
        let mut sounds: Vec<Sound> = library::load(&settings.join("library.json"));
        sounds.iter_mut().for_each(Sound::weigh); // older lists don't say it, and files can change
        let app = Arc::new(Self {
            emit,
            sounds: Mutex::new(sounds),
            youtube: YouTube::new(&settings.join("clients.json")),
            config: Mutex::new(config),
            settings,
            deck: Deck::default(),
            goxlr: Goxlr::new(),
            player: Player::default(),
            pads: OnceLock::new(),
            stopped: Mutex::default(),
            link_first: AtomicBool::new(false),
            update: Mutex::default(),
            waveform: Mutex::default(),
            preview: Mutex::default(),
            fresh: Mutex::default(),
            undo: Mutex::default(),
        });
        let theirs = Arc::downgrade(&app);
        let pads = Pads::new(move |hit| {
            let Some(app) = theirs.upgrade() else { return };
            match hit {
                Hit::Heard(trigger) => (app.emit)("heard", json!(trigger)),
                // Pads listen on this thread, and looking into a browser can take a moment.
                Hit::Sound(id) if id == LINK => drop(std::thread::spawn(move || app.show_link())),
                Hit::Sound(id) => {
                    if let Err(e) = app.press(&id) {
                        (app.emit)("problem", json!(e));
                    }
                }
            }
        });
        let _ = app.pads.set(pads);
        app.use_triggers(false);
        std::thread::spawn(|| {
            let _ = fs::remove_dir_all(update_folder()); // what the last update left behind
            let _ = fs::remove_dir_all(upload_folder());
        });
        app
    }

    // ---- updates ----

    /// The window opens, also when it comes back from next to the clock. Only then it looks for a newer version by itself.
    pub fn opened(self: &Arc<Self>) {
        if !lock(&self.config).check_updates || Source::new().is_none() {
            return;
        }
        let app = self.clone();
        std::thread::spawn(move || {
            // Nobody asked for this, so nobody has to know when it doesn't work.
            if app.look_for_update().is_ok() {
                (app.emit)("update", json!(*lock(&app.update)));
            }
        });
    }

    fn look_for_update(&self) -> Result<(), String> {
        let found = Source::new().ok_or("This copy of Synesthesia doesn't know yet where new versions are published.")?.check()?;
        *lock(&self.update) = found;
        Ok(())
    }

    /// Downloads the new program and starts it. It closes this one, takes its place and opens again.
    fn start_update(&self) -> Result<(), String> {
        let update = lock(&self.update).clone().ok_or("There is no newer version.")?;
        let program = update::download(&update, &update_folder(), |part| (self.emit)("updating", json!(part)))?;
        std::process::Command::new(program).arg("--update").spawn().map_err(|e| format!("The new version can't be started: {e}"))?;
        Ok(())
    }

    /// Whether to stay in the background when the window closes, so that shortcuts keep working.
    pub fn stays(&self) -> bool {
        let c = lock(&self.config);
        c.background && (c.link_key.is_some() || c.lite != Some(true) && lock(&self.sounds).iter().any(|s| s.trigger.is_some()))
    }

    // ---- Full or Lite ----

    fn lite(&self) -> bool {
        lock(&self.config).lite == Some(true)
    }

    /// Shortcuts and pads of sounds stop in Lite, and work again in Full.
    fn set_lite(&self, lite: Option<bool>) -> Result<Value, String> {
        let lite = lite.ok_or("Choose Full or Lite first.")?;
        let config = self.set_config(json!({ "lite": lite }))?;
        if lite {
            for s in lock(&self.sounds).iter() {
                self.player.stop(&s.id);
            }
        }
        self.use_triggers(false);
        Ok(config)
    }

    // ---- the video in the browser ----

    fn link(&self) -> Value {
        browser::youtube().map_or_else(|why| json!({ "problem": why }), |link| json!({ "link": link }))
    }

    /// Opens the window with the link of the video that is open in the browser.
    pub fn show_link(&self) {
        (self.emit)("link", self.link());
    }

    /// The same, for when the window is only just being made.
    pub fn link_first(&self) {
        self.link_first.store(true, Ordering::Relaxed);
    }

    fn set_link_key(&self, trigger: Option<Trigger>) -> Result<Value, String> {
        if let Some(t) = &trigger {
            self.usable(LINK, t)?;
        }
        let old = lock(&self.config).link_key.clone();
        let config = self.set_config(json!({ "link_key": trigger }))?;
        if self.use_triggers(false).iter().any(|taken| taken == LINK) {
            self.set_config(json!({ "link_key": old }))?;
            self.use_triggers(false);
            return Err("Another program already uses that shortcut. Choose another one.".into());
        }
        Ok(config)
    }

    /// The hotkey as a Stream Deck key. It starts Synesthesia, so it also works when that is closed.
    fn put_link_key(&self, goal: Goal) -> Result<Value, String> {
        let program = setup::to_start().ok_or("Synesthesia doesn't know where it is on this PC. Install it first.")?;
        let picture = self.settings.join("key.png");
        fs::write(&picture, include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))).map_err(|e| format!("The picture for the key can't be saved: {e}"))?;
        self.take_link_key_off()?; // there is never more than one
        let wish = goal.spot.or_else(|| lock(&self.config).page.clone());
        let put = self.deck.put_program(&goal.device, wish.as_ref(), goal.may_move, "Get link", &program, LINK_SWITCH, picture)?;
        self.follow(&put, None)?;
        let config = self.set_config(json!({ "link_deck": put.key }))?;
        Ok(json!({ "config": config, "moved": put.moved.is_some(), "warning": put.warning }))
    }

    fn take_link_key_off(&self) -> Result<Value, String> {
        let key = lock(&self.config).link_deck.clone();
        if let Some(key) = key {
            self.deck.remove(&key)?;
        }
        self.set_config(json!({ "link_deck": null }))
    }

    pub fn handle(&self, cmd: &str, a: Value) -> Result<Value, String> {
        let id = || a["id"].as_str().map(str::to_owned).ok_or("Something went wrong in Synesthesia: no id".to_owned());
        let done = |r: Result<(), String>| r.map(|_| Value::Null);
        let installed = |r: Result<(), String>| r.map(|_| json!(setup::status()));
        match cmd {
            "state" => Ok(self.state()),
            "look" => Ok(self.look()),
            "install" => installed(setup::install().and_then(|_| self.set_lite(a["lite"].as_bool()).map(drop))),
            "edition" => self.set_lite(a["lite"].as_bool()),
            "desktop" => installed(setup::set_desktop(a["on"] == true)),
            "autostart" => installed(setup::set_autostart(a["on"] == true)),
            "open_deck" => done(Deck::open()),
            "open_program" => done(self.program(&id()?, false).and_then(|p| p.open())),
            // Which program the button at the top opens, or which soundboard to use.
            "pick_program" => {
                let dialog = rfd::FileDialog::new().add_filter("Programs", &["exe", "lnk", "url", "bat", "cmd"]);
                Ok(match dialog.pick_file() {
                    Some(file) if a["soundboard"] == true => self.set_config(json!({ "soundboard_file": file, "device": format!("{BOARD}{}", software::OTHER) }))?,
                    Some(file) => self.set_config(json!({ "software_file": file, "software": software::OTHER }))?,
                    None => Value::Null,
                })
            }
            "new_page" => {
                let put = self.deck.new_page(&id()?, a["may_move"] == true)?;
                self.follow(&put, None)?;
                Ok(json!({ "page": put.page, "moved": put.moved.is_some(), "warning": put.warning }))
            }
            // While a shortcut is being chosen, pressing one mustn't play anything.
            "listen" => {
                self.use_triggers(a["on"] == true);
                Ok(Value::Null)
            }
            "link_key" => self.set_link_key(args(a["trigger"].clone())?),
            "link_on_deck" => self.put_link_key(args(a["goal"].clone())?),
            "link_off_deck" => self.take_link_key_off(),
            "link_first" => Ok(if self.link_first.swap(false, Ordering::Relaxed) { self.link() } else { Value::Null }),
            "usable" => done(self.usable(a["id"].as_str().unwrap_or_default(), &args(a["trigger"].clone())?)),
            "add" => self.add(args(a)?),
            "stop" => {
                lock(&self.stopped).insert(id()?);
                Ok(Value::Null)
            }
            "edit" => self.edit(args(a)?),
            "pick_sounds" => Ok(json!(rfd::FileDialog::new().add_filter("Sounds, videos and packs", &[&KINDS[..], &["zip"]].concat()).pick_files().unwrap_or_default())),
            "pick_backup" => Ok(json!(rfd::FileDialog::new().add_filter("Backup or pack", &["zip"]).pick_file())),
            "where_to" => Ok(self.where_to(a["name"].as_str().unwrap_or("Synesthesia"))),
            "back_up" => self.back_up(&args::<PathBuf>(a["to"].clone())?),
            "make_pack" => self.make_pack(args(a)?),
            "pack_size" => Ok(self.pack_size(&args::<Vec<String>>(a["ids"].clone())?)),
            "look_in" => self.look_in(&args(a)?),
            "unpack" => self.unpack(&args(a)?),
            "drop_upload" => {
                if let Some(file) = a["upload"].as_str().and_then(upload) {
                    let _ = fs::remove_file(file);
                }
                Ok(Value::Null)
            }
            "show_file" => {
                win::show(&args::<PathBuf>(a["path"].clone())?);
                Ok(Value::Null)
            }
            "copy_file" => done(win::copy_file(&args::<PathBuf>(a["path"].clone())?)),
            "import" => self.import(args(a)?),
            "copy" => {
                let stays = a["stays"] == true;
                self.copy(args(a)?, stays).map(|s| json!(s))
            }
            "adopt" => self.adopt(&id()?).map(|s| json!(s)),
            "discard" => done(self.discard(&id()?)),
            "undo" => done(self.undo(&id()?, args(a["goal"].clone())?)),
            "move" => done(self.move_key(&id()?, args(a["spot"].clone())?)),
            // For listening to a part before it is saved.
            "gain" => {
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                audio::even_out(&self.sound(&id()?)?.untouched(), from, to).map(|g| json!(g))
            }
            // These two are fetched with `media` once they are ready.
            "preview" => {
                let id = id()?;
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                let (data, pops) = audio::with_effects(&self.sound(&id)?.untouched(), from, to, args(a["finish"].clone())?)?;
                *lock(&self.preview) = (id, data);
                Ok(json!({ "pops": pops }))
            }
            "silence" => {
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                audio::without_silence(&self.sound(&id()?)?.untouched(), from, to).map(|part| json!(part))
            }
            "booms" => audio::booms(&self.sound(&id()?)?.untouched()).map(|times| json!(times)),
            "forget" => {
                for kept in [&self.preview, &self.waveform] {
                    *lock(kept) = Default::default();
                }
                Ok(Value::Null)
            }
            "waveform" => {
                let id = id()?;
                if lock(&self.waveform).0 != id {
                    let data = audio::waveform(&self.sound(&id)?.untouched())?;
                    *lock(&self.waveform) = (id, data);
                }
                Ok(Value::Null)
            }
            "check_update" => {
                self.look_for_update()?;
                Ok(json!(*lock(&self.update)))
            }
            "update" => done(self.start_update()),
            "report" => {
                win::open(update::report(env!("CARGO_PKG_REPOSITORY"), if self.lite() { "Lite" } else { "Full" }));
                Ok(Value::Null)
            }
            "contact" => {
                if let Some(page) = contact() {
                    win::open(page);
                }
                Ok(Value::Null)
            }
            "put" => {
                let p = self.put(&id()?, args(a["goal"].clone())?)?;
                Ok(json!({ "sound": p.sound, "moved": p.moved, "warning": p.warning }))
            }
            "take_off" => self.take_off(&id()?).map(|s| json!(s)),
            "delete" => self.delete(&id()?),
            "config" => self.set_config(a),
            "pick_folder" => Ok(match rfd::FileDialog::new().set_directory(&lock(&self.config).folder.clone()).pick_folder() {
                Some(folder) => self.set_config(json!({ "folder": folder }))?,
                None => Value::Null,
            }),
            "open_folder" => {
                let folder = lock(&self.config).folder.clone();
                fs::create_dir_all(&folder).map_err(|e| format!("The folder can't be opened: {e}"))?;
                win::open(folder);
                Ok(Value::Null)
            }
            "open_video" => {
                let s = self.sound(&id()?)?;
                if !s.video.is_empty() {
                    win::open(format!("https://www.youtube.com/watch?v={}", s.video));
                }
                Ok(Value::Null)
            }
            _ => Err(format!("Something went wrong in Synesthesia: unknown command {cmd}")),
        }
    }

    pub fn media(&self, id: &str, kind: &str) -> Option<Vec<u8>> {
        let ready = |m: &Mutex<(String, Vec<u8>)>| Some(lock(m)).filter(|m| m.0 == id).map(|m| m.1.clone());
        match kind {
            "waveform" => ready(&self.waveform),
            "preview" => ready(&self.preview),
            "made" => fs::read(self.sound(id).ok()?.file).ok(),
            "original" => fs::read(self.sound(id).ok()?.untouched()).ok(),
            _ => fs::read(self.sound(id).ok()?.extra(kind)).ok(),
        }
    }

    fn state(&self) -> Value {
        json!({
            "config": *lock(&self.config),
            "sounds": *lock(&self.sounds),
            "outputs": win::outputs(),
            "usual": usual_output(),
            "version": env!("CARGO_PKG_VERSION"),
            "not_running": NOT_RUNNING,
            "setup": setup::status(),
            "update": *lock(&self.update),
            "can_update": Source::new().is_some(),
            "can_contact": contact().is_some(),
        })
    }

    /// A program by its id. The one that was chosen by hand is another one for soundboards.
    fn program(&self, id: &str, soundboard: bool) -> Result<Program, String> {
        let chosen = || {
            let c = lock(&self.config);
            if soundboard { c.soundboard_file.clone() } else { c.software_file.clone() }
        };
        let found = if id == software::OTHER { chosen().map(|f| Program::chosen(&f)) } else { software::installed().into_iter().find(|p| p.id == id) };
        found.ok_or("That program isn't on this PC. Choose another one.".into())
    }

    /// Every device there is, its pages, and what adding a sound would do on each.
    fn look(&self) -> Value {
        if self.lite() {
            return json!({ "boards": [], "pages": [], "plans": [], "grows": [], "programs": [], "connected": false });
        }
        let mut boards: Vec<Value> = Vec::new();
        let mut pages: Vec<Page> = Vec::new();
        let mut problem = None;
        match self.deck.pages() {
            Ok(found) => pages = found,
            Err(e) if Deck::installed() => problem = Some(e),
            Err(_) => {}
        }
        // Real grids of keys come before the few macro keys of a keyboard.
        pages.sort_by_key(|p| !(p.cols > 1 && p.rows > 1));
        pages.extend(self.goxlr.pages());
        // The app also counts what isn't plugged in with a cable, like a phone. Keys of a keyboard are no Stream Deck.
        let plugged = win::stream_deck();
        let connected = Deck::installed() && (plugged || pages.iter().any(|p| !p.fixed && p.cols > 1 && p.rows > 1));
        let silent = problem.map(|e| json!({ "id": "streamdeck", "name": "Stream Deck", "kind": "streamdeck", "problem": e }));
        if plugged {
            boards.extend(silent.clone());
        }
        for p in &pages {
            if boards.iter().any(|b| b["id"] == p.device) {
                continue;
            }
            // Two of the same kind get a number.
            let twins = boards.iter().filter(|b| b["name"].as_str().is_some_and(|n| n == p.device_name || n.starts_with(&format!("{} (", p.device_name)))).count();
            let name = if twins > 0 { format!("{} ({})", p.device_name, twins + 1) } else { p.device_name.clone() };
            boards.push(json!({ "id": p.device, "name": name, "kind": if p.fixed { "goxlr" } else { "streamdeck" } }));
        }
        boards.push(json!({ "id": OWN, "name": "Keyboard or MIDI", "kind": OWN, "midi": pads::midi_devices() }));
        let mut programs = software::installed();
        for p in programs.iter().filter(|p| p.is_soundboard()) {
            boards.push(json!({ "id": format!("{BOARD}{}", p.id), "name": p.name, "kind": "app", "direct": p.is_direct() }));
        }
        let (software, soundboard) = {
            let c = lock(&self.config);
            (c.software_file.clone(), c.soundboard_file.clone())
        };
        let name = soundboard.as_ref().map(|f| Program::chosen(f).name);
        boards.push(json!({ "id": format!("{BOARD}{}", software::OTHER), "name": name.as_deref().unwrap_or("Another soundboard"), "kind": "app", "direct": false, "missing": name.is_none() }));
        programs.extend(software.map(|f| Program::chosen(&f)));
        if !plugged {
            boards.extend(silent); // for people without one, it isn't the first choice
        }

        for b in &mut boards {
            b["plan"] = say(plan(&pages, b["id"].as_str().unwrap_or_default(), None));
        }
        let plans: Vec<Value> = pages.iter().map(|p| say(plan(&pages, &p.device, Some(&Spot { page: p.id.clone(), key: None })))).collect();
        let grows: Vec<Value> = (0..pages.len()).map(|i| say(new_page(&pages, i))).collect();
        json!({ "boards": boards, "pages": pages, "plans": plans, "grows": grows, "programs": programs, "connected": connected })
    }

    fn set_config(&self, patch: Value) -> Result<Value, String> {
        let mut config = lock(&self.config);
        let mut merged = json!(*config);
        for (k, v) in patch.as_object().into_iter().flatten() {
            merged[k] = v.clone();
        }
        let next: Config = args(merged)?;
        library::save(&self.settings.join("config.json"), &next)?;
        *config = next;
        Ok(json!(*config))
    }

    fn sound(&self, id: &str) -> Result<Sound, String> {
        lock(&self.sounds).iter().find(|s| s.id == id).cloned().ok_or("That sound isn't in Synesthesia any more.".into())
    }

    /// Changes the list and saves it in one go.
    fn with_sounds<T>(&self, change: impl FnOnce(&mut Vec<Sound>) -> T) -> Result<T, String> {
        let mut sounds = lock(&self.sounds);
        let result = change(&mut sounds);
        library::save(&self.settings.join("library.json"), &*sounds)?;
        Ok(result)
    }

    fn replace(&self, sound: &Sound) -> Result<(), String> {
        self.with_sounds(|all| {
            if let Some(s) = all.iter_mut().find(|s| s.id == sound.id) {
                *s = sound.clone();
            }
        })
    }

    fn output(&self) -> String {
        match lock(&self.config).output.clone() {
            o if o == "same" => usual_output().unwrap_or_default(),
            o => o,
        }
    }

    fn play<'a>(&self, s: &'a Sound) -> Play<'a> {
        Play { file: &s.file, title: Some(key_title(&s.name, s.base.as_deref())), volume: s.volume.min(100), press: s.press.min(3), output: Some(self.output()), picture: Picture::Keep }
    }

    /// The thumbnail in the shape of a key.
    fn key_picture(&self, s: &Sound) -> Result<Picture, String> {
        if s.video.is_empty() {
            return Ok(Picture::Keep); // a file has none
        }
        let (thumbnail, key) = (s.extra("jpg"), s.extra("png"));
        if !thumbnail.is_file() {
            let data = self.youtube.picture(&s.video).ok_or("The thumbnail can't be downloaded.")?;
            fs::write(&thumbnail, data).map_err(|e| format!("The thumbnail can't be saved: {e}"))?;
        }
        picture::for_key(&thumbnail, &key)?;
        Ok(Picture::Set(key))
    }

    // ---- shortcuts and pads ----

    fn use_triggers(&self, listening: bool) -> Vec<String> {
        let mut all: Vec<_> = lock(&self.sounds).iter().filter_map(|s| Some((s.id.clone(), s.trigger.clone()?))).collect();
        if self.lite() {
            all.clear();
        }
        all.extend(lock(&self.config).link_key.clone().map(|t| (LINK.to_owned(), t)));
        self.pads.get().map(|p| p.set(all, listening)).unwrap_or_default()
    }

    fn press(&self, id: &str) -> Result<(), String> {
        let s = self.sound(id)?;
        self.player.press(id, &s.file, s.volume.min(100), s.press.min(3), &self.output())
    }

    fn usable(&self, id: &str, t: &Trigger) -> Result<(), String> {
        t.check()?;
        if id != LINK && lock(&self.config).link_key.as_ref().is_some_and(|x| x.same(t)) {
            return Err("That is your hotkey for YouTube links. Choose another one.".into());
        }
        match lock(&self.sounds).iter().find(|s| s.id != id && s.trigger.as_ref().is_some_and(|x| x.same(t))) {
            Some(other) => Err(format!("“{}” already uses that. Choose another one.", other.name)),
            None => Ok(()),
        }
    }

    /// Gives a sound a shortcut or pad, or takes it away.
    fn assign(&self, id: &str, trigger: Option<Trigger>) -> Result<(), String> {
        if let Some(t) = &trigger {
            self.usable(id, t)?;
        }
        let set = |t: Option<Trigger>| {
            self.with_sounds(|all| all.iter_mut().find(|s| s.id == id).map(|s| std::mem::replace(&mut s.trigger, t)))
        };
        let old = set(trigger)?.flatten();
        if self.use_triggers(false).iter().any(|taken| taken == id) {
            set(old)?;
            self.use_triggers(false);
            return Err("Another program already uses that shortcut. Choose another one.".into());
        }
        Ok(())
    }

    // ---- adding ----

    fn add(&self, a: Add) -> Result<Value, String> {
        let link = youtube::parse_link(&a.link).ok_or("That isn't a link to a YouTube video.")?;
        let result = self.download(&a, &link);
        lock(&self.stopped).remove(&a.job);
        let (sound, trim) = result?;
        Ok(self.add_to(sound, trim, a.goal))
    }

    /// Puts a new sound where it should go. `trim` means that a part has to be chosen first.
    fn add_to(&self, mut sound: Sound, trim: bool, goal: Option<Goal>) -> Value {
        // The sound is safe by now. If the device can't take it, it can be put on a key later.
        let (mut problem, mut moved, mut warning) = (None, false, None);
        if let Some(goal) = goal.filter(|_| !trim) {
            match self.put(&sound.id, goal) {
                Ok(p) => (sound, moved, warning) = (p.sound, p.moved, p.warning),
                Err(e) => problem = Some(e),
            }
        }
        json!({ "sound": sound, "trim": trim, "problem": problem, "moved": moved, "warning": warning })
    }

    fn download(&self, a: &Add, link: &youtube::Link) -> Result<(Sound, bool), String> {
        let tell = |step: &str, title: &str, part: f64| (self.emit)("progress", json!({ "job": a.job, "step": step, "title": title, "part": part }));
        let stopped = || lock(&self.stopped).contains(&a.job);
        tell("find", "", 0.0);
        let video = self.youtube.find(&link.id)?;
        if stopped() {
            return Err(youtube::CANCELLED.into());
        }
        if video.seconds > LONGEST {
            return Err("This video is longer than 3 hours. Choose a shorter one.".into());
        }
        let (folder, id) = (self.folder()?, new_id());
        let original = library::extras(&folder).join(format!("{id}.m4a"));
        let work = || {
            let mut last = Instant::now();
            self.youtube.download(&video, &original, |part| {
                if last.elapsed().as_millis() > 80 {
                    last = Instant::now();
                    tell("download", &video.title, part);
                }
                !stopped()
            })?;
            tell("save", &video.title, 1.0);
            if let Some(picture) = self.youtube.picture(&link.id) {
                let _ = fs::write(original.with_extension("jpg"), picture);
            }
            if stopped() {
                return Err(youtube::CANCELLED.into());
            }
            self.keep(&folder, New {
                id,
                video: link.id.clone(),
                original: "m4a".into(),
                name: library::short_name(&video.title),
                title: video.title.clone(),
                author: video.author.clone(),
                start: link.start,
                as_it_is: false,
            })
        };
        let result = work();
        if result.is_err() {
            let _ = fs::remove_file(&original);
            let _ = fs::remove_file(original.with_extension("jpg"));
        }
        result
    }

    /// The folder for new sounds, with the one for the originals in it.
    fn folder(&self) -> Result<PathBuf, String> {
        let folder = lock(&self.config).folder.clone();
        fs::create_dir_all(library::extras(&folder)).map_err(|e| format!("The sounds folder can't be used: {e}"))?;
        Ok(folder)
    }

    /// Makes a sound of an original that is in its place, and says whether a part of it has to be chosen.
    fn keep(&self, folder: &Path, new: New) -> Result<(Sound, bool), String> {
        let c = lock(&self.config).clone();
        let original = library::extras(folder).join(format!("{}.{}", new.id, new.original));
        let measured = audio::measure(&original)?;
        if measured.seconds > LONGEST {
            return Err("This is longer than 3 hours. Choose something shorter.".into());
        }
        let start = if new.start < measured.seconds - 0.1 { new.start } else { 0.0 };
        let trim = !new.as_it_is && measured.seconds - start > WHOLE;
        // A long one is only cut once the person has chosen a part.
        let end = if trim { (start + 30.0).min(measured.seconds) } else { measured.seconds };
        let normalize = c.normalize && !new.as_it_is;
        // Names are taken one at a time, or two sounds could get the same one.
        self.with_sounds(|all| {
            let make = |format| {
                let file = library::free_file(folder, &new.name, format);
                audio::make(&original, &file, start, end, Finish { normalize, ..Default::default() }).map(|gain| (file, gain))
            };
            // Not every kind of sound fits in every format, but a WAV takes them all.
            let (file, gain) = make(c.format).or_else(|e| if c.format == Format::Wav { Err(e) } else { make(Format::Wav) })?;
            let mut sound = Sound {
                thumbnail: c.thumbnail && !new.video.is_empty(),
                id: new.id,
                video: new.video,
                original: new.original,
                name: new.name,
                video_title: new.title,
                author: new.author,
                seconds: measured.seconds,
                start,
                end,
                volume: c.volume,
                press: c.press,
                peaks: measured.peaks,
                file,
                bytes: 0,
                created: now(),
                normalize,
                gain,
                fry: false,
                nuke: false,
                low: false,
                pops: false,
                amount: library::half(),
                fry_amount: library::half(),
                speed: 1.0,
                pitch: 0.0,
                fade_in: 0.0,
                fade_out: 0.0,
                boost: 0.0,
                base: None,
                key: None,
                given: None,
                trigger: None,
            };
            sound.weigh();
            all.insert(0, sound.clone());
            Ok((sound, trim))
        })?
    }

    // ---- backups and packs ----

    /// Asks where to save it. Windows asks before it replaces a file.
    fn where_to(&self, name: &str) -> Value {
        json!(rfd::FileDialog::new().add_filter("Zip file", &["zip"]).set_file_name(format!("{}.zip", library::clean_name(name))).save_file())
    }

    fn tell_part(&self, part: f64) {
        (self.emit)("packing", json!(part));
    }

    /// Everything in one file: the sounds, their originals and pictures, and the settings.
    fn back_up(&self, to: &Path) -> Result<Value, String> {
        let there = |f: PathBuf| Some(f).filter(|f| f.is_file());
        let fresh: Vec<String> = lock(&self.fresh).keys().cloned().collect(); // these aren't saved yet
        let items: Vec<Item> = lock(&self.sounds)
            .iter()
            .filter(|s| !fresh.contains(&s.id))
            .map(|s| Item { sound: s.clone(), file: there(s.file.clone()), original: there(s.untouched()), picture: there(s.extra("jpg")) })
            .collect();
        let mut settings = json!(*lock(&self.config));
        if let Some(all) = settings.as_object_mut() {
            all.retain(|k, _| MOVABLE.contains(&k.as_str()) || k == "link_key");
        }
        self.write_pack(to, About::new(Kind::Backup, "Backup".into(), now(), settings), items)
    }

    /// Some sounds for somebody else. Where they are on this PC and which keys they have stays here.
    fn make_pack(&self, p: MakePack) -> Result<Value, String> {
        let mut items = Vec::new();
        // In the order of the window.
        for s in lock(&self.sounds).iter().filter(|s| p.ids.contains(&s.id)) {
            let picture = Some(s.extra("jpg")).filter(|f| f.is_file());
            let original = Some(s.untouched()).filter(|f| p.originals && f.is_file());
            if !s.file.is_file() {
                return Err(format!("The file of “{}” is missing. Open it and save it again, or leave it out.", s.name));
            }
            let sound = if original.is_some() { s.clone() } else { finished(s) };
            let video_title = if s.video.is_empty() { s.name.clone() } else { s.video_title.clone() }; // it can be the name of a file
            items.push(Item { sound: Sound { id: String::new(), file: PathBuf::new(), key: None, given: None, trigger: None, created: 0, video_title, ..sound }, file: Some(s.file.clone()), original, picture });
        }
        if items.is_empty() {
            return Err("Choose at least one sound.".into());
        }
        let name = Some(p.name.trim()).filter(|n| !n.is_empty()).unwrap_or("Sound pack").chars().take(60).collect();
        self.write_pack(&p.to, About::new(Kind::Pack, name, now(), Value::Null), items)
    }

    fn write_pack(&self, to: &Path, about: About, items: Vec<Item>) -> Result<Value, String> {
        let count = items.len();
        pack::write(to, about, items, |part| self.tell_part(part))?;
        Ok(json!({ "to": to, "count": count, "bytes": fs::metadata(to).map_or(0, |m| m.len()) }))
    }

    /// How big a pack of these gets, without and with the originals.
    fn pack_size(&self, ids: &[String]) -> Value {
        let size = |f: PathBuf| fs::metadata(f).map_or(0, |m| m.len());
        let (files, originals) = lock(&self.sounds).iter().filter(|s| ids.contains(&s.id)).fold((0, 0), |a, s| (a.0 + s.bytes + size(s.extra("jpg")), a.1 + size(s.untouched())));
        json!({ "files": files, "originals": originals })
    }

    /// What is in a file, before anything is done with it.
    fn look_in(&self, p: &OpenPack) -> Result<Value, String> {
        let file = p.file()?;
        let about = pack::open(&file)?.about;
        let here = |id: &str| lock(&self.sounds).iter().any(|s| s.id == id);
        let backup = about.kind == Kind::Backup;
        Ok(json!({
            "kind": about.kind,
            "name": about.name.chars().take(60).collect::<String>(),
            "made": about.made,
            "bytes": fs::metadata(&file).map_or(0, |m| m.len()),
            "names": about.sounds.iter().map(|e| e.sound.name.chars().take(60).collect::<String>()).collect::<Vec<_>>(),
            "here": about.sounds.iter().filter(|e| backup && here(&e.sound.id)).count(),
            "settings": backup && about.settings.is_object(),
        }))
    }

    /// Adds the sounds of a pack, or those of a backup that aren't here any more. Nothing that is here changes.
    fn unpack(&self, p: &OpenPack) -> Result<Value, String> {
        let mut pack = pack::open(&p.file()?)?;
        let (folder, entries) = (self.folder()?, std::mem::take(&mut pack.about.sounds));
        let (mut new, mut kept, mut failed): (Vec<Sound>, _, _) = (Vec::new(), 0, 0);
        for (i, e) in entries.iter().enumerate() {
            self.tell_part(i as f64 / entries.len() as f64);
            let mine = self.sound(&e.sound.id).ok().filter(|_| pack.about.kind == Kind::Backup);
            if let Some(mine) = mine {
                // Only what is missing of it comes back.
                match self.repair(&mut pack, e, &mine) {
                    Ok(()) => kept += 1,
                    Err(_) => failed += 1,
                }
                continue;
            }
            match self.unpack_one(&mut pack, e, &folder, &new) {
                Ok(s) => new.push(s),
                Err(_) => failed += 1,
            }
        }
        let added: Vec<String> = new.iter().map(|s| s.id.clone()).collect();
        self.with_sounds(|all| {
            all.splice(0..0, new);
            if pack.about.kind == Kind::Backup {
                all.sort_by_key(|s| std::cmp::Reverse(s.created)); // back to where they were
            }
        })?;
        let mut problem = None;
        if p.settings && pack.about.kind == Kind::Backup {
            problem = self.bring_settings(&pack.about.settings).err();
        }
        self.use_triggers(false);
        if let Some(file) = p.upload.as_deref().and_then(upload) {
            let _ = fs::remove_file(file);
        }
        Ok(json!({ "added": added, "kept": kept, "failed": failed, "problem": problem }))
    }

    fn repair(&self, pack: &mut Pack, e: &Entry, mine: &Sound) -> Result<(), String> {
        if !mine.untouched().is_file() {
            let name = e.original.as_deref().filter(|n| extension(n) == mine.original).ok_or("Its original isn't in the backup.")?;
            fs::create_dir_all(mine.untouched().parent().unwrap_or(&self.settings)).map_err(|e| e.to_string())?;
            pack.extract(name, &mine.untouched())?;
        }
        if !mine.file.is_file() {
            audio::make(&mine.untouched(), &mine.file, mine.start, mine.end, mine.finish())?;
            let mut s = mine.clone();
            s.weigh();
            self.replace(&s)?;
        }
        Ok(())
    }

    fn unpack_one(&self, pack: &mut Pack, e: &Entry, folder: &Path, new: &[Sound]) -> Result<Sound, String> {
        let backup = pack.about.kind == Kind::Backup;
        let old = &e.sound;
        let known = backup && (8..40).contains(&old.id.len()) && old.id.chars().all(|c| c.is_ascii_hexdigit()) && !new.iter().any(|s| s.id == old.id);
        let id = if known { old.id.clone() } else { new_id() };
        let source = e.original.as_ref().or(e.file.as_ref()).ok_or("There is no sound in it.")?;
        let kind = extension(source);
        if !KINDS.contains(&kind.as_str()) {
            return Err("This kind of file isn't a sound.".into());
        }
        let format = e.file.as_ref().map_or_else(|| Format::of(&old.file), |f| Format::of(Path::new(f)));
        let extras = library::extras(folder);
        let (original, made, picture) = (extras.join(format!("{id}.{kind}")), extras.join(format!("{id}.new.{}", format.extension())), extras.join(format!("{id}.jpg")));
        let mut work = || {
            pack.extract(source, &original)?;
            let mut s = if e.original.is_some() { old.clone() } else { finished(old) };
            // This also finds out whether it is a sound at all.
            let measured = audio::measure(&original)?;
            if measured.seconds > LONGEST {
                return Err("This is longer than 3 hours.".into());
            }
            (s.seconds, s.peaks, s.id, s.original) = (measured.seconds, measured.peaks, id.clone(), kind.clone());
            if e.original.is_none() {
                s.end = s.seconds;
            }
            let short = |text: &str, most: usize| text.chars().filter(|c| !c.is_control()).take(most).collect::<String>();
            (s.name, s.video_title, s.author) = (short(&s.name, 60), short(&s.video_title, 200), short(&s.author, 200));
            if s.name.trim().is_empty() {
                s.name = "Sound".into();
            }
            if s.video.len() != 11 || !s.video.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
                s.video.clear();
            }
            Edit { id: String::new(), name: s.name.clone(), start: s.start, end: s.end, volume: s.volume, press: s.press, thumbnail: s.thumbnail && !s.video.is_empty(), finish: s.finish(), format, trigger: None, base: s.base.clone() }.apply(&mut s)?;
            s.gain = s.gain.clamp(0.0, 100.0);
            match &e.file {
                Some(file) if e.original.is_some() && extension(file) == format.extension() => pack.extract(file, &made)?,
                Some(file) if extension(file) == format.extension() => fs::copy(&original, &made).map(drop).map_err(|e| e.to_string())?,
                _ => s.gain = audio::make(&original, &made, s.start, s.end, s.finish())?,
            }
            if let Some(name) = &e.picture {
                let _ = pack.extract(name, &picture);
                if !fs::read(&picture).is_ok_and(|p| p.starts_with(&[0xff, 0xd8])) {
                    let _ = fs::remove_file(&picture);
                }
            }
            if !backup {
                s.created = now();
                if s.video.is_empty() {
                    s.author = format!("From “{}”", short(&pack.about.name, 60));
                }
            }
            let was = std::mem::take(&mut s.file);
            let name = was.file_stem().filter(|_| backup).map_or(s.name.clone(), |n| n.to_string_lossy().into_owned());
            let sounds = lock(&self.sounds); // nothing else picks a name meanwhile
            s.file = library::free_file(folder, &name, format);
            fs::rename(&made, &s.file).map_err(|e| format!("The sound can't be saved: {e}"))?;
            s.weigh();
            // A key plays a file, so it is only still the key of this sound if that is back where it was.
            let taken = |key: &String| sounds.iter().chain(new).any(|x| x.key.as_ref() == Some(key));
            if !backup || s.file != was {
                (s.key, s.given) = (None, None);
            }
            s.key = s.key.filter(|key| !taken(key));
            drop(sounds);
            let trigger = s.trigger.take().filter(|t| backup && self.usable(&s.id, t).is_ok() && !new.iter().any(|x| x.trigger.as_ref().is_some_and(|x| x.same(t))));
            s.trigger = trigger;
            Ok(s)
        };
        let result = work();
        let _ = fs::remove_file(&made);
        if result.is_err() {
            let _ = fs::remove_file(&original);
            let _ = fs::remove_file(&picture);
        }
        result
    }

    /// Only what also makes sense on another PC. Which programs are opened never comes from a file.
    fn bring_settings(&self, from: &Value) -> Result<(), String> {
        let mut new: serde_json::Map<String, Value> = from.as_object().into_iter().flatten().filter(|(k, _)| MOVABLE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !new.get("output").and_then(Value::as_str).is_some_and(|o| o.is_empty() || o == "same" || win::outputs().iter().any(|x| x.id == o)) {
            new.remove("output");
        }
        for (name, most) in [("volume", 100), ("press", 3)] {
            if new.get(name).and_then(Value::as_u64).is_none_or(|v| v > most) {
                new.remove(name);
            }
        }
        self.set_config(Value::Object(new)).map_err(|_| "The settings in the backup can't be read, so yours stay as they are.")?;
        let key: Option<Trigger> = serde_json::from_value(from["link_key"].clone()).unwrap_or_default();
        if key.is_some() {
            self.set_link_key(key).map_err(|e| format!("Your hotkey for YouTube links isn't back. {e}"))?;
        }
        Ok(())
    }

    // ---- files from this PC ----

    /// Takes in the next piece of a file that was dropped on the window.
    pub fn take_in(&self, id: &str, piece: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        let file = upload(id).ok_or(std::io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(upload_folder())?;
        fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(piece)
    }

    fn import(&self, i: Import) -> Result<Value, String> {
        let uploaded = i.upload.as_deref().and_then(upload);
        let from = uploaded.clone().or(i.path).ok_or("Choose a file first.")?;
        let result = self.bring_in(&from, &i.name, false);
        if let Some(file) = uploaded {
            let _ = fs::remove_file(file);
        }
        let (sound, trim) = result?;
        Ok(self.add_to(sound, trim, i.goal))
    }

    /// Makes a sound of any file. The file itself stays as it is.
    fn bring_in(&self, from: &Path, name: &str, as_it_is: bool) -> Result<(Sound, bool), String> {
        let kind = extension(name);
        if !KINDS.contains(&kind.as_str()) {
            return Err(format!("“{name}” can't be used. Synesthesia opens MP3, WAV, FLAC, M4A, AAC, OGG and MP4 files."));
        }
        let size = fs::metadata(from).map_err(|_| format!("“{name}” can't be opened."))?.len();
        let (folder, id) = (self.folder()?, new_id());
        let at = |kind: &str| library::extras(&folder).join(format!("{id}.{kind}"));
        let whole = |kind: &str| audio::make(from, &at(kind), 0.0, LONGEST + 1.0, Finish::default()).map(|_| kind.to_owned());
        let work = || {
            let original = if size > BIG || ["mp4", "m4v", "mov"].contains(&kind.as_str()) {
                whole("flac").or_else(|_| whole("wav"))?
            } else {
                fs::copy(from, at(&kind)).map_err(|e| format!("“{name}” can't be copied: {e}"))?;
                kind.clone()
            };
            let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy().trim().to_owned();
            self.keep(&folder, New {
                id: id.clone(),
                video: String::new(),
                original,
                name: if stem.is_empty() { "Sound".into() } else { stem.chars().take(60).collect() },
                title: name.to_owned(),
                author: "From your PC".into(),
                start: 0.0,
                as_it_is,
            })
        };
        let result = work();
        if result.is_err() {
            [kind.as_str(), "flac", "wav"].iter().for_each(|kind| drop(fs::remove_file(at(kind))));
        }
        result
    }

    /// Opens a key that was made somewhere else, so it can be edited like any other. The key
    /// and its file stay as they are until the sound is saved.
    fn adopt(&self, key: &str) -> Result<Sound, String> {
        if let Some(s) = lock(&self.sounds).iter().find(|s| s.key.as_deref() == Some(key)) {
            return Ok(s.clone());
        }
        let found = if goxlr::is_key(key) { self.goxlr.sound_on(key)? } else { self.deck.sound_on(key)? };
        if !found.file.is_file() {
            return Err(format!("The file that this key plays is gone: {}", found.file.display()));
        }
        let file = found.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (mut s, _) = self.bring_in(&found.file, &file, true)?;
        let title = found.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if !title.is_empty() {
            s.name = title.chars().take(60).collect();
        }
        (s.volume, s.press, s.key) = (found.volume, found.press, Some(key.to_owned()));
        lock(&self.fresh).insert(s.id.clone(), found.was);
        self.replace(&s)?;
        Ok(s)
    }

    /// Another sound from the same original, with its own edits. It can go on a key of its own.
    fn copy(&self, e: Edit, stays: bool) -> Result<Sound, String> {
        let old = self.sound(&e.id)?;
        let mut s = Sound { id: new_id(), key: None, given: None, trigger: None, created: now(), ..old.clone() };
        e.apply(&mut s)?;
        // The original never changes, so the same one can be used twice without taking up more room.
        let twice = |from: PathBuf, to: PathBuf| fs::hard_link(&from, &to).or_else(|_| fs::copy(&from, &to).map(drop));
        twice(old.untouched(), s.untouched()).map_err(|_| "The original sound is missing. Add it again.")?;
        let _ = twice(old.extra("jpg"), s.extra("jpg"));
        let made = self.with_sounds(|all| {
            s.file = library::free_file(old.file.parent().unwrap_or(&self.settings), &s.name, e.format);
            s.gain = audio::make(&s.untouched(), &s.file, s.start, s.end, s.finish())?;
            s.weigh();
            all.insert(0, s.clone());
            Ok::<_, String>(())
        });
        if let Err(e) = made.and_then(|made| made) {
            let _ = fs::remove_file(s.untouched());
            let _ = fs::remove_file(s.extra("jpg"));
            return Err(e);
        }
        if !stays {
            lock(&self.fresh).insert(s.id.clone(), Value::Null);
        }
        Ok(s)
    }

    /// Forgets a sound that was never saved or never got its key. Whatever a key plays now, it keeps playing.
    fn discard(&self, id: &str) -> Result<(), String> {
        if lock(&self.fresh).remove(id).is_none() {
            return Ok(());
        }
        self.drop_sound(id)
    }

    fn drop_sound(&self, id: &str) -> Result<(), String> {
        let s = self.sound(id)?;
        self.with_sounds(|all| all.retain(|x| x.id != id))?;
        for file in [s.file.clone(), s.untouched(), s.extra("jpg"), s.extra("png")] {
            let _ = fs::remove_file(file);
        }
        Ok(())
    }

    /// Moves a key, whoever made it.
    fn move_key(&self, key: &str, spot: Spot) -> Result<(), String> {
        let ours = lock(&self.sounds).iter().find(|s| s.key.as_deref() == Some(key)).cloned();
        if goxlr::is_key(key) {
            let s = ours.ok_or("Click this sound and save it once. Then you can move it.")?;
            let device = spot.page.rsplit_once('|').map(|(device, _)| device.to_owned()).unwrap_or_default();
            return self.put(&s.id, Goal { device, spot: Some(spot), may_move: false, trigger: None }).map(drop);
        }
        let picture = ours.filter(|s| s.thumbnail).map(|s| s.extra("png")).filter(|p| p.is_file());
        let moved = self.deck.relocate(key, &spot, picture)?;
        let now = |key: &mut Option<String>| {
            if let Some((_, new)) = moved.iter().find(|(old, _)| key.as_ref() == Some(old)) {
                *key = Some(new.clone());
            }
        };
        self.with_sounds(|all| all.iter_mut().for_each(|s| now(&mut s.key)))?;
        let mut link = lock(&self.config).link_deck.clone();
        now(&mut link);
        self.set_config(json!({ "link_deck": link })).map(drop)
    }
    // ---- changing ----

    fn edit(&self, e: Edit) -> Result<Value, String> {
        let old = self.sound(&e.id)?;
        let mut s = old.clone();
        e.apply(&mut s)?;
        let converted = e.format != Format::of(&old.file);
        if converted {
            self.player.stop(&s.id);
            let _names = lock(&self.sounds); // nothing else picks a name meanwhile
            let name = old.file.file_stem().unwrap_or_default().to_string_lossy();
            s.file = library::free_file(old.file.parent().unwrap_or(&self.settings), &name, e.format);
            s.gain = audio::make(&s.untouched(), &s.file, s.start, s.end, s.finish())?;
        } else if (s.start, s.end, s.finish()) != (old.start, old.end, old.finish()) || !s.file.is_file() {
            self.player.stop(&s.id);
            s.gain = audio::make(&s.untouched(), &s.file, s.start, s.end, s.finish())?;
        }
        let was = lock(&self.fresh).remove(&s.id).filter(Value::is_object);
        let lite = self.lite();
        // In Lite the files are what it is all about, so they get the new name too. A key would lose its file.
        if lite && s.name != old.name && s.key.is_none() {
            let _names = lock(&self.sounds); // nothing else picks a name meanwhile
            let file = library::free_file(s.file.parent().unwrap_or(&self.settings), &s.name, e.format);
            if fs::rename(&s.file, &file).is_ok() {
                s.file = file;
            }
        }
        s.weigh();
        self.replace(&s)?;
        let mut problem = None;
        if let Some(key) = s.key.clone().filter(|_| !lite) {
            match self.change_key(&key, &s, &old) {
                Ok(now) => s.key = now,
                // The box says what the key looks like, so it can be tried again.
                Err(e) => {
                    (problem, s.thumbnail) = (Some(e), old.thumbnail);
                    // The key still plays the old file, so the sound stays that file, with the changes in it.
                    if converted && audio::make(&s.untouched(), &old.file, s.start, s.end, s.finish()).is_ok() {
                        let _ = fs::remove_file(std::mem::replace(&mut s.file, old.file.clone()));
                    }
                }
            }
            s.weigh();
            self.replace(&s)?;
        }
        // A soundboard, or a key that Lite leaves alone, may still play the file in the old format.
        if converted && s.file != old.file && s.given.is_none() && !(lite && s.key.is_some()) {
            let _ = fs::remove_file(&old.file);
        }
        let differs = match (&old.trigger, &e.trigger) {
            (Some(a), Some(b)) => !a.same(b),
            (a, b) => a.is_some() || b.is_some(),
        };
        if differs {
            if let Err(e) = self.assign(&s.id, e.trigger) {
                problem = Some(e);
            }
        }
        // A key from the Stream Deck app can become what it was. Everything else is undone with another edit.
        let theirs = was.is_some() && problem.is_none();
        *lock(&self.undo) = was.filter(|_| theirs).map(|was| Undo::Saved(s.id.clone(), was));
        Ok(json!({ "sound": self.sound(&s.id)?, "problem": problem, "theirs": theirs }))
    }

    fn change_key(&self, key: &str, s: &Sound, old: &Sound) -> Result<Option<String>, String> {
        if goxlr::is_key(key) {
            return self.goxlr.change(key, &self.play(s));
        }
        let picture = match (old.thumbnail, s.thumbnail) {
            (false, true) => self.key_picture(s)?,
            (true, false) => Picture::Clear,
            _ => Picture::Keep,
        };
        // What wasn't changed here stays the way it is in Stream Deck, also for keys that were made there.
        let title = (s.name != old.name).then(|| key_title(&s.name, s.base.as_deref()));
        let output = Some(self.output()).filter(|_| lock(&self.config).output != "same");
        self.deck.change(key, &Play { picture, title, output, ..self.play(s) })
    }

    fn remove_key(&self, key: &str) -> Result<(), String> {
        if goxlr::is_key(key) {
            self.goxlr.remove(key)
        } else {
            self.deck.remove(key)
        }
    }

    /// Remembers which keys changed. Returns the key that the sound `id` had before.
    fn follow(&self, put: &Put, id: Option<&str>) -> Result<Option<String>, String> {
        self.with_sounds(|all| {
            // The key that made room for an arrow may well be one of ours.
            if let Some((from, to)) = &put.moved {
                all.iter_mut().filter(|x| x.key.as_ref() == Some(from)).for_each(|x| x.key = Some(to.clone()));
            }
            let s = all.iter_mut().find(|x| id == Some(x.id.as_str()))?;
            s.key.replace(put.key.clone())
        })
    }

    fn put(&self, id: &str, goal: Goal) -> Result<Placed, String> {
        let s = self.sound(id)?;
        if self.lite() {
            return Ok(Placed { sound: s, moved: false, warning: None });
        }
        if goal.device == OWN {
            if goal.trigger.is_some() {
                self.assign(id, goal.trigger)?;
            }
            return Ok(Placed { sound: self.sound(id)?, moved: false, warning: None });
        }
        if let Some(program) = goal.device.strip_prefix(BOARD) {
            // It can be there and on a key as well.
            let program = self.program(program, true)?;
            program.give(&s.file)?;
            self.with_sounds(|all| all.iter_mut().filter(|x| x.id == id).for_each(|x| x.given = Some(program.name.clone())))?;
            return Ok(Placed { sound: self.sound(id)?, moved: false, warning: None });
        }
        let wish = goal.spot.or_else(|| lock(&self.config).page.clone());
        let mut no_picture = None;
        let put = if goal.device.starts_with("goxlr|") {
            self.goxlr.put(&goal.device, wish.as_ref(), &self.play(&s))?
        } else {
            let picture = match s.thumbnail.then(|| self.key_picture(&s)) {
                Some(Ok(p)) => p,
                Some(Err(e)) => {
                    no_picture = Some(e);
                    Picture::Keep
                }
                None => Picture::Keep,
            };
            self.deck.put(&goal.device, wish.as_ref(), goal.may_move, &Play { picture, ..self.play(&s) })?
        };
        if let Some(key) = self.follow(&put, Some(id))? {
            self.remove_key(&key)?; // every key has a sound of its own
        }
        lock(&self.fresh).remove(id);
        Ok(Placed { sound: self.sound(id)?, moved: put.moved.is_some(), warning: put.warning.or(no_picture) })
    }

    fn take_off(&self, id: &str) -> Result<Sound, String> {
        let mut s = self.sound(id)?;
        let fresh = lock(&self.fresh).remove(id).is_some();
        if let Some(key) = s.key.take() {
            if goxlr::is_key(&key) {
                self.goxlr.remove(&key)?;
                *lock(&self.undo) = None;
            } else {
                let picture = Some(s.extra("png")).filter(|p| s.thumbnail && p.is_file());
                let old = self.deck.take(&key, picture, &crate::data_folder().join("Undo"))?;
                *lock(&self.undo) = old.map(|old| Undo::Taken { id: id.to_owned(), old, fresh });
            }
            self.replace(&s)?;
        }
        Ok(s)
    }

    /// Undoes the last time a key was taken off, or that a key from the Stream Deck app was changed.
    /// `goal` is where it was, for devices that only need the sound again.
    fn undo(&self, id: &str, goal: Option<Goal>) -> Result<(), String> {
        const GONE: &str = "This can't be undone any more.";
        let last = lock(&self.undo).take();
        match last {
            Some(Undo::Saved(of, was)) if of == id => {
                let key = self.sound(id)?.key.ok_or(GONE)?;
                self.deck.restore(&key, &was)?;
                self.player.stop(id);
                self.drop_sound(id)?;
                self.use_triggers(false);
                Ok(())
            }
            Some(Undo::Taken { id: of, old, fresh }) if of == id => {
                let mut s = self.sound(id)?;
                if s.key.is_some() {
                    return Err(GONE.into());
                }
                let key = self.deck.put_back(&old)?;
                if fresh {
                    return self.drop_sound(id);
                }
                s.key = Some(key);
                self.replace(&s)
            }
            _ => self.put(id, goal.ok_or(GONE)?).map(drop),
        }
    }

    /// The sound goes to the Recycle Bin and its key off the device.
    fn delete(&self, id: &str) -> Result<Value, String> {
        let s = self.take_off(id)?;
        *lock(&self.undo) = None;
        self.player.stop(id);
        if s.file.is_file() {
            trash::delete(&s.file).map_err(|_| "The sound is in use. Stop it and try again.")?;
        }
        for file in [s.untouched(), s.extra("jpg"), s.extra("png")] {
            let _ = fs::remove_file(file);
        }
        self.with_sounds(|all| all.retain(|x| x.id != id))?;
        self.use_triggers(false);
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_files() {
        assert_eq!((extension("My Sound.MP3").as_str(), extension("none").as_str()), ("mp3", ""));
        assert!(upload("0b1d-22.mp3").is_some_and(|p| p.parent() == Some(upload_folder().as_path())));
        for bad in ["", "..", "../a.mp3", "a/b.mp3", r"a\b.mp3", "C:a.mp3", ".hidden", "a..mp3"] {
            assert!(upload(bad).is_none(), "{bad}");
        }
        let ids: HashSet<_> = (0..1000).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 1000);
    }
}
