//! Talks to the running Stream Deck app through the control interface Elgato
//! ships with it (`streamdeck-mcp.exe`, JSON-RPC over standard input and output).
//! Keys change live, and Synesthesia never writes to Stream Deck's own files.
//! It works with everything that app knows: every Stream Deck, and also the
//! macro keys of some keyboards and mice.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        mpsc::{channel, Receiver},
        Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

const SOUND: &str = "com.elgato.streamdeck.soundboard.playaudio";
/// Starts a program.
const OPEN: &str = "com.elgato.streamdeck.system.open";
const NEXT: &str = "com.elgato.streamdeck.page.next";
const PREVIOUS: &str = "com.elgato.streamdeck.page.previous";
const INDICATOR: &str = "com.elgato.streamdeck.page.indicator";
/// Stream Deck allows no more in one profile.
const MOST_PAGES: usize = 10;
const NO_WINDOW: u32 = 0x0800_0000;
const PATIENCE: Duration = Duration::from_secs(15);

type Place = (u32, u32); // column, row

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Key {
    pub id: String,
    pub col: u32,
    pub row: u32,
    /// What it says, or else what it does.
    pub label: String,
    pub sound: bool,
    #[serde(skip)]
    pub action: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Page {
    pub id: String,
    pub device: String,
    pub device_name: String,
    pub profile: String,
    pub profile_name: String,
    pub name: String,
    pub index: u32,
    pub visible: bool,
    pub folder: bool,
    pub cols: u32,
    pub rows: u32,
    pub keys: Vec<Key>,
    /// The device comes with these pages, and no more can be made.
    pub fixed: bool,
    /// The ones among `keys` that show on every page of the profile.
    #[serde(skip)]
    pub pinned: Vec<Key>,
}

/// Where to put a sound. Without a key, the first free one is used.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Spot {
    pub page: String,
    #[serde(default)]
    pub key: Option<Place>,
}

/// What adding a sound will do. Pages are given by their number in the list.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Plan {
    Here { page: usize, key: Place },
    /// A new page behind `after`. `arrow` is the key there that will lead to it,
    /// if it has none yet. If that key is taken, its sound `moves` to the new page.
    NewPage { after: usize, arrow: Option<Place>, moves: Option<String> },
}

/// How a key plays its sound, in Stream Deck's own terms.
pub struct Play<'a> {
    pub file: &'a Path,
    /// Nothing leaves the title of a key as it is.
    pub title: Option<String>,
    pub volume: u8,
    pub press: u8,
    /// Empty means the default output of Windows. Nothing leaves it as it is.
    pub output: Option<String>,
    pub picture: Picture,
}

/// What to do with the picture of a key.
pub enum Picture {
    /// Leave it. The person may have chosen one in Stream Deck.
    Keep,
    Set(PathBuf),
    /// Back to the one every sound key has.
    Clear,
}

impl Play<'_> {
    fn settings(&self) -> Value {
        let mut all = json!({ "path": self.file, "volume": self.volume, "actionType": self.press });
        if let Some(output) = &self.output {
            all["outputType"] = json!(output);
        }
        all
    }
    fn key(&self) -> NewKey {
        let picture = if let Picture::Set(file) = &self.picture { Some(file.clone()) } else { None };
        NewKey { action: SOUND, title: self.title.clone().unwrap_or_default(), settings: self.settings(), picture }
    }
}

/// A key that isn't there yet.
struct NewKey {
    action: &'static str,
    title: String,
    settings: Value,
    picture: Option<PathBuf>,
}

/// What a key plays that Synesthesia didn't make.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub file: PathBuf,
    /// What the key says. Can be empty.
    pub title: String,
    pub volume: u8,
    pub press: u8,
    /// Everything about the key, to bring it back. Nothing if that can't be done.
    pub was: Value,
}

/// A key that was taken off, with all that is needed to put it back.
pub struct Taken {
    spot: Spot,
    action: String,
    copy: Value,
    picture: Option<PathBuf>,
}

/// What has happened after a sound was put on a key.
#[derive(Debug, Default)]
pub struct Put {
    /// Empty if there was only a page to make.
    pub key: String,
    /// The page that was made for it.
    pub page: Option<String>,
    /// The old and new id of a key that had to move.
    pub moved: Option<(String, String)>,
    pub warning: Option<String>,
}

impl Page {
    fn free(&self, (col, row): Place) -> bool {
        col < self.cols && row < self.rows && !self.keys.iter().any(|k| (k.col, k.row) == (col, row))
    }
    /// Every free key, reading from the top left.
    fn free_keys(&self) -> impl Iterator<Item = Place> + '_ {
        (0..self.rows).flat_map(|r| (0..self.cols).map(move |c| (c, r))).filter(|k| self.free(*k))
    }
    fn sounds(&self) -> usize {
        self.keys.iter().filter(|k| k.sound).count()
    }
    fn has(&self, action: &str) -> bool {
        self.keys.iter().any(|k| k.action == action)
    }
    fn corner(&self) -> Place {
        (self.cols - 1, self.rows - 1)
    }
}

/// The page that comes after this one in the same profile.
fn following(pages: &[Page], at: usize) -> Option<usize> {
    let p = &pages[at];
    (0..pages.len()).filter(|&i| !p.folder && !pages[i].folder && pages[i].profile == p.profile && pages[i].index > p.index).min_by_key(|&i| pages[i].index)
}

/// Decides where a new sound goes. Without a wish, that is the page of `device` that
/// already has the most sounds. When a page runs out, the sounds go on to the next page
/// with sounds, or to a new one. The last free key is kept for the arrow to it.
pub fn plan(pages: &[Page], device: &str, wish: Option<&Spot>) -> Result<Plan, String> {
    let here = |p: &Page| device.is_empty() || p.device == device;
    let home = || {
        (0..pages.len()).filter(|&i| here(&pages[i])).max_by_key(|&i| {
            let p = &pages[i];
            // More than one row tells a Stream Deck from the macro keys on a keyboard.
            (p.sounds(), p.cols > 1 && p.rows > 1, p.visible, !p.folder, usize::MAX - i)
        })
    };
    let wished = wish.and_then(|w| pages.iter().position(|p| p.id == w.page && here(p)));
    let mut at = wished.or_else(home).ok_or("This device has no pages yet.")?;
    if let (Some(_), Some(key)) = (wished, wish.and_then(|w| w.key)) {
        if pages[at].free(key) {
            return Ok(Plan::Here { page: at, key });
        }
    }
    loop {
        let p = &pages[at];
        let free: Vec<Place> = p.free_keys().collect();
        let on = following(pages, at).filter(|&i| pages[i].sounds() > 0 || p.fixed);
        let keep_last = free.len() == 1 && !p.has(NEXT) && on.is_none() && new_page(pages, at).is_ok();
        if !free.is_empty() && !keep_last {
            return Ok(Plan::Here { page: at, key: free[0] });
        }
        if let Some(i) = on {
            at = i;
            continue;
        }
        return new_page(pages, at).map_err(|e| format!("This page is full. {e}"));
    }
}

/// How to make a page behind the one at `at`, or why that isn't possible.
pub fn new_page(pages: &[Page], at: usize) -> Result<Plan, String> {
    let p = &pages[at];
    if p.fixed {
        return Err("This device can't have more pages. Take a sound off first.".into());
    }
    if p.folder || p.cols < 3 || p.rows < 2 {
        return Err("There is no room here for arrows to another page. Choose another page, or remove a key in Stream Deck first.".into());
    }
    if pages.iter().filter(|x| x.profile == p.profile && !x.folder).count() >= MOST_PAGES {
        return Err("Stream Deck allows no more than 10 pages in a profile. Choose a page in another profile.".into());
    }
    if p.has(NEXT) {
        return Ok(Plan::NewPage { after: at, arrow: None, moves: None });
    }
    // Arrows are usually in the corner.
    if let Some(key) = Some(p.corner()).filter(|k| p.free(*k)).or_else(|| p.free_keys().last()) {
        return Ok(Plan::NewPage { after: at, arrow: Some(key), moves: None });
    }
    // Full. A sound makes room for the arrow: the one in the corner, or else the last one.
    let own = |k: &&Key| k.sound && !p.pinned.contains(k);
    let corner = p.keys.iter().filter(own).find(|k| (k.col, k.row) == p.corner());
    let key = corner.or_else(|| p.keys.iter().filter(own).max_by_key(|k| (k.row, k.col)));
    let key = key.ok_or("No sound here could make room for an arrow to a new page. Choose another page.")?;
    Ok(Plan::NewPage { after: at, arrow: Some((key.col, key.row)), moves: Some(key.id.clone()) })
}

// ---- the connection ----

#[derive(Debug)]
enum Fault {
    /// The connection is gone. A new one may work.
    Lost,
    /// Stream Deck answered that it can't or won't.
    Refused(String),
}

impl From<Fault> for String {
    fn from(f: Fault) -> String {
        match f {
            Fault::Lost => "Stream Deck stopped answering. Try again, or restart the Stream Deck app.".into(),
            Fault::Refused(why) => format!("Stream Deck refused: {why}"),
        }
    }
}

/// Something that understands Stream Deck's commands: the real app, or a pretend one in the tests.
trait Tools {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, Fault>;
}

struct Link {
    child: Child,
    input: ChildStdin,
    output: Receiver<Value>,
    last: u64,
    generation: String,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Link {
    fn open(helper: &Path) -> Result<Self, Fault> {
        let mut child = Command::new(helper)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(|_| Fault::Lost)?;
        let input = child.stdin.take().ok_or(Fault::Lost)?;
        let lines = BufReader::new(child.stdout.take().ok_or(Fault::Lost)?).lines();
        let (tx, output) = channel();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                let Ok(v) = serde_json::from_str(&line) else { continue };
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut link = Self { child, input, output, last: 0, generation: String::new() };
        link.request(
            "initialize",
            json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "synesthesia", "version": env!("CARGO_PKG_VERSION") } }),
        )?;
        link.write(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        // Stream Deck keeps this sentence for its own statistics, so it says nothing personal.
        let g = link.call("generation_start", json!({ "task_description": "Place and update Play Audio keys for a soundboard app, adding a page when one is full." }))?;
        link.generation = g["generation_id"].as_str().ok_or(Fault::Lost)?.to_owned();
        Ok(link)
    }

    fn write(&mut self, v: Value) -> Result<(), Fault> {
        writeln!(self.input, "{v}").and_then(|_| self.input.flush()).map_err(|_| Fault::Lost)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.last += 1;
        let id = self.last;
        self.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let until = Instant::now() + PATIENCE;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let mut v = self.output.recv_timeout(left).map_err(|_| Fault::Lost)?;
            if v["id"] != id {
                continue; // a notification, or an answer that came too late
            }
            if let Some(e) = v["error"]["message"].as_str() {
                return Err(Fault::Refused(e.to_owned()));
            }
            return Ok(v["result"].take());
        }
    }
}

impl Tools for Link {
    fn call(&mut self, tool: &str, mut args: Value) -> Result<Value, Fault> {
        if !self.generation.is_empty() {
            args["generation_id"] = json!(self.generation);
        }
        let mut r = self.request("tools/call", json!({ "name": tool, "arguments": args }))?;
        let text = text(&r["content"][0]["text"]);
        if r["isError"] == true {
            return Err(Fault::Refused(text));
        }
        match r["structuredContent"].take() {
            Value::Null => Ok(serde_json::from_str(&text).unwrap_or(Value::Null)),
            v => Ok(v),
        }
    }
}

// ---- reading ----

fn read_pages(t: &mut impl Tools) -> Result<Vec<Page>, Fault> {
    let mut pages = Vec::new();
    let devices = t.call("device_list", json!({}))?;
    for d in list(&devices["devices"]) {
        let device = text(&d["id"]);
        let (cols, rows) = (number(&d["button_layout"]["columns"]), number(&d["button_layout"]["rows"]));
        let profiles = t.call("profile_list", json!({ "device_id": device }))?;
        for p in list(&profiles["profiles"]) {
            let layers = t.call("layer_list", json!({ "profile_id": p["id"] }))?;
            let mut pinned = Vec::new();
            let from = pages.len();
            for l in list(&layers["layers"]) {
                let keys = match number(&l["action_count"]) {
                    0 => Vec::new(),
                    _ => read_keys(&t.call("layer_list_actions", json!({ "layer_id": l["id"] }))?),
                };
                if l["is_pinned"] == true {
                    pinned = keys;
                    continue;
                }
                let folder = l["is_folder"] == true;
                let index = number(&l["page_index"]);
                let name = match text(&l["name"]) {
                    n if !n.trim().is_empty() => n,
                    _ if folder => "Folder".into(),
                    _ => format!("Page {}", index + 1),
                };
                pages.push(Page {
                    id: text(&l["id"]),
                    device: device.clone(),
                    device_name: text(&d["name"]),
                    fixed: false,
                    profile: text(&p["id"]),
                    profile_name: text(&p["name"]),
                    name,
                    index,
                    visible: l["is_visible"] == true,
                    folder,
                    cols,
                    rows,
                    keys,
                    pinned: vec![],
                });
            }
            // Pinned keys show on every page of a profile, so they take their place on all of them.
            for page in &mut pages[from..] {
                for k in &pinned {
                    if page.free((k.col, k.row)) {
                        page.keys.push(k.clone());
                        page.pinned.push(k.clone());
                    }
                }
            }
        }
    }
    Ok(pages)
}

fn read_keys(v: &Value) -> Vec<Key> {
    list(&v["actions"])
        .iter()
        .filter(|a| a["controller"] == "Keypad")
        .map(|a| {
            let title = text(&a["title"]);
            Key {
                id: text(&a["id"]),
                col: number(&a["col"]),
                row: number(&a["row"]),
                label: if title.trim().is_empty() { text(&a["type_name"]) } else { title },
                sound: a["uuid"] == SOUND,
                action: text(&a["uuid"]),
            }
        })
        .collect()
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
fn number(v: &Value) -> u32 {
    v.as_u64().unwrap_or(0) as u32
}

// ---- changing ----

fn show(t: &mut impl Tools, profile: &str, page: &str) -> Result<(), Fault> {
    t.call("profile_switch", json!({ "profile_id": profile, "layer_id": page })).map(drop)
}

/// Stream Deck only changes keys on the page that is showing. So the work switches
/// pages as it needs to, and this goes back to where the person was afterwards.
fn and_back<T, R>(t: &mut T, pages: &[Page], page: &Page, work: impl FnOnce(&mut T, bool) -> Result<R, Fault>) -> Result<R, Fault>
where
    T: Tools,
{
    let showing = text(&t.call("layer_get_visible", json!({ "device_id": page.device }))?["id"]);
    let result = work(t, showing == page.id);
    if let Some(back) = pages.iter().find(|p| p.id == showing) {
        let now = t.call("layer_get_visible", json!({ "device_id": page.device })).map(|v| text(&v["id"]));
        if now.is_ok_and(|now| now != showing) {
            let _ = show(t, &back.profile, &back.id);
        }
    }
    result
}

fn on_page<T: Tools, R>(t: &mut T, pages: &[Page], page: &Page, work: impl FnOnce(&mut T) -> Result<R, Fault>) -> Result<R, Fault> {
    and_back(t, pages, page, |t, there| {
        if !there {
            show(t, &page.profile, &page.id)?;
        }
        work(t)
    })
}

/// Puts an action on a free key of the page that is showing, and returns its id.
/// `more` can hold a title, a style and settings.
fn place(t: &mut impl Tools, page: &str, (col, row): Place, action: &str, mut more: Value) -> Result<String, Fault> {
    more["layer_id"] = json!(page);
    more["col"] = json!(col);
    more["row"] = json!(row);
    more["action_type"] = json!(action);
    let made = t.call("action_place", more)?;
    let id = [&made["id"], &made["action"]["id"]].into_iter().find_map(Value::as_str);
    id.map(str::to_owned).ok_or(Fault::Refused("it didn't say which key it used".into()))
}

/// Puts a new key on a free place of the page that is showing. Its picture is only looks,
/// so without it there is a warning and not an error.
fn place_key(t: &mut impl Tools, page: &str, at: Place, new: &NewKey) -> Result<Put, Fault> {
    let key = place(t, page, at, new.action, json!({ "title": new.title, "settings": new.settings }))?;
    let mut put = Put { key, ..Default::default() };
    if let Some(file) = &new.picture {
        if let Err(e) = t.call("action_set_icon", json!({ "action_id": put.key, "icon": file })) {
            put.warning = Some(format!("The key has no picture. {}", String::from(e)));
        }
    }
    Ok(put)
}

fn change(t: &mut impl Tools, pages: &[Page], key: &str, play: &Play) -> Result<Option<String>, Fault> {
    let Some(page) = holding(pages, key) else { return Ok(None) };
    on_page(t, pages, page, |t| {
        if let Picture::Clear = play.picture {
            // Stream Deck has no command for this, so the key is made anew in the same place.
            let at = page.keys.iter().find(|k| k.id == key).map(|k| (k.col, k.row)).ok_or(Fault::Lost)?;
            let mut copy = read_key(t, key)?;
            if let Some(title) = &play.title {
                copy["title"] = json!(title);
            }
            copy["settings"].as_object_mut().into_iter().for_each(|s| s.extend(play.settings().as_object().cloned().unwrap_or_default()));
            t.call("action_delete", json!({ "action_id": key }))?;
            return place(t, &page.id, at, SOUND, copy).map(Some);
        }
        if let Some(title) = &play.title {
            t.call("action_set_title", json!({ "action_id": key, "title": title }))?;
        }
        t.call("action_set_settings", json!({ "id": key, "settings": play.settings() }))?;
        if let Picture::Set(file) = &play.picture {
            t.call("action_set_icon", json!({ "action_id": key, "icon": file }))?;
        }
        Ok(Some(key.to_owned()))
    })
}

/// What a key plays now.
fn sound_on(t: &mut impl Tools, pages: &[Page], key: &str) -> Result<Found, Fault> {
    let page = holding(pages, key).ok_or(Fault::Refused("that key is gone".into()))?;
    let copy = on_page(t, pages, page, |t| read_key(t, key))?;
    let settings = &copy["settings"];
    Ok(Found {
        file: PathBuf::from(text(&settings["path"])),
        title: text(&copy["title"]),
        volume: settings["volume"].as_f64().unwrap_or(100.0).clamp(0.0, 100.0) as u8,
        press: number(&settings["actionType"]).min(3) as u8,
        was: copy.clone(),
    })
}

/// Makes a key play and say what it did when `was` was read.
fn restore(t: &mut impl Tools, pages: &[Page], key: &str, was: &Value) -> Result<(), Fault> {
    let page = holding(pages, key).ok_or(Fault::Refused("that key is gone".into()))?;
    on_page(t, pages, page, |t| {
        t.call("action_set_title", json!({ "action_id": key, "title": was["title"] }))?;
        t.call("action_set_settings", json!({ "id": key, "settings": was["settings"] })).map(drop)
    })
}

/// Takes a key off, and returns what is needed to put it back.
fn take(t: &mut impl Tools, pages: &[Page], key: &str, picture: impl Fn(&str) -> Option<PathBuf>) -> Result<Option<Taken>, Fault> {
    let Some(page) = with_key(pages, key, movable) else { return Ok(None) };
    let old = page.keys.iter().find(|k| k.id == key).ok_or(Fault::Lost)?;
    let picture = picture(&page.profile);
    on_page(t, pages, page, |t| {
        let copy = read_key(t, key).ok(); // it goes in any case
        t.call("action_delete", json!({ "action_id": key }))?;
        Ok(copy.map(|copy| Taken { spot: Spot { page: page.id.clone(), key: Some((old.col, old.row)) }, action: old.action.clone(), copy, picture }))
    })
}

/// Puts a key back that was taken off, and returns its new id.
fn put_back(t: &mut impl Tools, pages: &[Page], old: &Taken) -> Result<String, Fault> {
    let no = |why: &str| Fault::Refused(why.into());
    let page = pages.iter().find(|p| p.id == old.spot.page).ok_or_else(|| no("that page is gone"))?;
    let at = old.spot.key.filter(|at| page.free(*at)).ok_or_else(|| no("that key is taken"))?;
    on_page(t, pages, page, |t| {
        let id = place(t, &page.id, at, &old.action, old.copy.clone())?;
        if let Some(file) = &old.picture {
            let _ = t.call("action_set_icon", json!({ "action_id": id, "icon": file })); // only looks
        }
        Ok(id)
    })
}

/// Moves a key to another place. On the same page it can swap with another sound.
/// Returns the old and new ids of the keys that got a new one.
fn relocate(t: &mut impl Tools, pages: &[Page], key: &str, to: &Spot, picture: impl Fn(&str) -> Option<PathBuf>) -> Result<Vec<(String, String)>, Fault> {
    let no = |why: &str| Fault::Refused(why.into());
    let from = with_key(pages, key, movable).ok_or_else(|| no("that key is gone"))?;
    let old = from.keys.iter().find(|k| k.id == key).ok_or(Fault::Lost)?;
    let page = pages.iter().find(|p| p.id == to.page).ok_or_else(|| no("that page is gone"))?;
    let at = to.key.ok_or_else(|| no("there is no key to move it to"))?;
    if at == (old.col, old.row) && page.id == from.id {
        return Ok(vec![]);
    }
    if from.pinned.contains(old) {
        return Err(no("this key shows on every page, so it can only be moved in the Stream Deck app"));
    }
    if page.id == from.id {
        let other = page.keys.iter().find(|k| (k.col, k.row) == at);
        if !page.free(at) && !other.is_some_and(|k| k.sound && !page.pinned.contains(k)) {
            return Err(no("that key is taken"));
        }
        let done = on_page(t, pages, page, |t| {
            t.call("action_move", json!({ "layer_id": page.id, "col": old.col, "row": old.row, "dest_col": at.0, "dest_row": at.1 }))
        })?;
        let new = |v: &Value, old: &str| v["id"].as_str().filter(|id| *id != old).map(|id| (old.to_owned(), id.to_owned()));
        return Ok([new(&done["action"], key), other.and_then(|k| new(&done["swapped_with"], &k.id))].into_iter().flatten().collect());
    }
    if !page.free(at) {
        return Err(no("that key is taken"));
    }
    // To another page it is made anew. The old one only goes once the new one is there.
    let picture = picture(&from.profile);
    let copy = on_page(t, pages, from, |t| read_key(t, key))?;
    let new = on_page(t, pages, page, |t| {
        let id = place(t, &page.id, at, &old.action, copy)?;
        if let Some(file) = picture {
            let _ = t.call("action_set_icon", json!({ "action_id": id, "icon": file })); // only looks
        }
        Ok(id)
    })?;
    if let Err(e) = on_page(t, pages, from, |t| t.call("action_delete", json!({ "action_id": key }))) {
        let _ = on_page(t, pages, page, |t| t.call("action_delete", json!({ "action_id": new })));
        return Err(e);
    }
    Ok(vec![(key.to_owned(), new)])
}

/// Carries out a plan. Without a key, it only makes the page.
fn put(t: &mut impl Tools, pages: &[Page], plan: &Plan, key: Option<&NewKey>, pictures: impl Fn(&str) -> Pictures) -> Result<Put, Fault> {
    match plan {
        Plan::Here { page, key: at } => {
            let page = &pages[*page];
            let key = key.ok_or(Fault::Refused("there is no key to place".into()))?;
            on_page(t, pages, page, |t| place_key(t, &page.id, *at, key))
        }
        Plan::NewPage { after, arrow, moves } => {
            let old = &pages[*after];
            let pictures = pictures(&old.profile);
            and_back(t, pages, old, |t, _| {
                let made = t.call("layer_create", json!({ "profile_id": old.profile, "index": old.index + 1 }))?;
                let new = [&made["id"], &made["layer"]["id"]].into_iter().find_map(Value::as_str).ok_or(Fault::Refused("it didn't say which page it made".into()))?.to_owned();

                // First everything on the new page, then the old one. Until the last step nothing is lost if one fails.
                let filled = fill(t, old, &new, following(pages, *after).is_some(), moves.as_deref(), key, &pictures).and_then(|put| {
                    show(t, &old.profile, &old.id)?;
                    if let Some(moved) = moves {
                        t.call("action_delete", json!({ "action_id": moved }))?;
                    }
                    Ok(put)
                });
                let mut put = match filled {
                    Ok(put) => put,
                    Err(e) => {
                        // Only ever the page made a moment ago.
                        let _ = show(t, &old.profile, &new).and_then(|_| t.call("layer_delete", json!({ "layer_id": new })));
                        return Err(e);
                    }
                };
                if let Some(at) = arrow {
                    if let Err(e) = arrow_key(t, &old.id, *at, NEXT, &pictures) {
                        put.warning = Some(format!("The arrow to the new page is missing. {}", String::from(e)));
                    }
                }
                Ok(put)
            })
        }
    }
}

/// Lays out a new page: an arrow back, the page indicator, an arrow onwards if
/// there is a page to go to, the sound that had to move, and the new key if there is one.
fn fill(t: &mut impl Tools, old: &Page, new: &str, more_pages: bool, moves: Option<&str>, key: Option<&NewKey>, pictures: &Pictures) -> Result<Put, Fault> {
    let moving = match moves {
        Some(key) => {
            show(t, &old.profile, &old.id)?;
            Some((key, read_key(t, key)?))
        }
        None => None,
    };
    show(t, &old.profile, new)?;
    // Stream Deck puts an arrow of its own on a page it makes.
    let given = keys_on(t, new)?;
    let mut page = Page { id: new.to_owned(), keys: [old.pinned.clone(), given.clone()].concat(), ..old.clone() };
    let mut take = |action: &str, wish: Option<Place>| {
        let at = wish.filter(|k| page.free(*k)).or_else(|| page.free_keys().next()).ok_or(Fault::Refused("the new page has no room".into()))?;
        page.keys.push(Key { id: String::new(), col: at.0, row: at.1, label: String::new(), sound: false, action: action.to_owned() });
        Ok::<Place, Fault>(at)
    };
    let (right, bottom) = old.corner();
    let pinned = |action: &str| old.pinned.iter().any(|k| k.action == action);
    // The usual places: back at the bottom left, onwards at the bottom right, the number at the top right.
    for (action, at, wanted) in [(PREVIOUS, (0, bottom), true), (INDICATOR, (right, 0), true), (NEXT, (right, bottom), more_pages)] {
        if let Some(key) = given.iter().find(|k| k.action == action) {
            dress(t, &key.id, action, pictures);
        } else if wanted && !pinned(action) {
            let at = take(action, Some(at))?;
            arrow_key(t, new, at, action, pictures)?;
        }
    }
    let mut moved = None;
    if let Some((old_id, copy)) = moving {
        let at = take(SOUND, None)?;
        let id = place(t, new, at, SOUND, copy)?;
        if let Some(picture) = pictures.keys.get(old_id) {
            t.call("action_set_icon", json!({ "action_id": id, "icon": picture }))?;
        }
        moved = Some((old_id.to_owned(), id));
    }
    let put = match key {
        Some(key) => place_key(t, new, take(key.action, None)?, key)?,
        None => Put::default(),
    };
    Ok(Put { moved, page: Some(new.to_owned()), ..put })
}

/// Everything needed to make the same key somewhere else.
fn read_key(t: &mut impl Tools, key: &str) -> Result<Value, Fault> {
    let settings = t.call("action_get_settings", json!({ "id": key }))?;
    let title = t.call("action_get_title", json!({ "action_id": key }))?;
    if !settings["settings"].is_object() {
        return Err(Fault::Refused("a key that has to move can't be read".into()));
    }
    let state = &title["states"][0];
    let mut copy = json!({ "settings": settings["settings"], "title": text(&state["title"]) });
    if state["custom_style"] == true {
        copy["style"] = state["style"].clone();
    }
    Ok(copy)
}

/// Places an arrow or page indicator that looks like the ones the person already has.
fn arrow_key(t: &mut impl Tools, page: &str, at: Place, action: &str, pictures: &Pictures) -> Result<(), Fault> {
    let id = match keys_on(t, page)?.into_iter().find(|k| k.action == action) {
        Some(key) => key.id, // Stream Deck was quicker
        None => place(t, page, at, action, json!({}))?,
    };
    dress(t, &id, action, pictures);
    Ok(())
}

fn dress(t: &mut impl Tools, key: &str, action: &str, pictures: &Pictures) {
    if let Some(picture) = pictures.actions.get(action) {
        // Only looks: with Stream Deck's own picture it works just as well.
        let _ = t.call("action_set_icon", json!({ "action_id": key, "icon": picture }));
    }
}

fn keys_on(t: &mut impl Tools, page: &str) -> Result<Vec<Key>, Fault> {
    Ok(read_keys(&t.call("layer_list_actions", json!({ "layer_id": page }))?))
}

// ---- what the rest of Synesthesia uses ----

#[derive(Default)]
pub struct Deck {
    link: Mutex<Option<Link>>,
}

/// Where the Stream Deck app is. It can be installed anywhere, and Windows knows where.
fn install() -> Option<PathBuf> {
    static FOUND: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let there = |dir: &PathBuf| dir.join("StreamDeck.exe").is_file();
    if !found.as_ref().is_some_and(there) {
        let usual = env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Elgato").join("StreamDeck"));
        *found = usual.filter(there).or_else(|| crate::win::installed("Elgato Stream Deck").filter(there));
    }
    found.clone()
}

fn running() -> bool {
    fs::read_dir(r"\\.\pipe\").is_ok_and(|pipes| pipes.flatten().any(|p| p.file_name().to_string_lossy().starts_with("elgato-mcp-streamdeck")))
}

pub const NOT_RUNNING: &str = "Stream Deck isn't running.";

impl Deck {
    pub fn installed() -> bool {
        install().is_some()
    }

    /// Opens the window of the Stream Deck app, and the app itself if it isn't running.
    pub fn open() -> Result<(), String> {
        let dir = install().ok_or("The Stream Deck app isn't installed.")?;
        Command::new(dir.join("StreamDeck.exe")).spawn().map_err(|e| format!("Stream Deck can't be opened: {e}"))?;
        Ok(())
    }

    fn connect(&self) -> Result<MutexGuard<'_, Option<Link>>, String> {
        let mut link = self.link.lock().unwrap_or_else(|e| e.into_inner());
        let dir = install().ok_or("The Stream Deck app isn't installed.")?;
        let helper = dir.join("streamdeck-mcp.exe");
        if !helper.is_file() {
            return Err("Your Stream Deck app is too old for this. Update it first.".into());
        }
        if !running() {
            *link = None;
            return Err(NOT_RUNNING.into());
        }
        let alive = link.as_mut().is_some_and(|l| matches!(l.child.try_wait(), Ok(None)));
        if !alive {
            *link = None;
            *link = Some(Link::open(&helper)?);
        }
        Ok(link)
    }

    fn run<T>(&self, work: impl FnOnce(&mut Link, &[Page]) -> Result<T, Fault>) -> Result<T, String> {
        let mut guard = self.connect()?;
        // Reading is safe to repeat, so a connection that went stale is replaced here.
        let pages = match read_pages(guard.as_mut().unwrap()) {
            Ok(p) => p,
            Err(_) => {
                *guard = None;
                drop(guard);
                guard = self.connect()?;
                read_pages(guard.as_mut().unwrap())?
            }
        };
        let result = work(guard.as_mut().unwrap(), &pages);
        if matches!(result, Err(Fault::Lost)) {
            *guard = None;
        }
        result.map_err(Into::into)
    }

    pub fn pages(&self) -> Result<Vec<Page>, String> {
        self.run(|_, pages| Ok(pages.to_vec()))
    }

    /// Puts a sound on a free key, on a new page if need be. Another sound is only
    /// moved out of the way if the person has agreed to that.
    pub fn put(&self, device: &str, wish: Option<&Spot>, may_move: bool, play: &Play) -> Result<Put, String> {
        self.carry_out(|pages| plan(pages, device, wish), may_move, Some(&play.key()))
    }

    /// Puts a key on it that starts a program. `command` is what the program has to do.
    pub fn put_program(&self, device: &str, wish: Option<&Spot>, may_move: bool, title: &str, program: &Path, command: &str, picture: PathBuf) -> Result<Put, String> {
        let settings = json!({ "path": format!("\"{}\" {command}", program.display()) });
        let key = NewKey { action: OPEN, title: title.into(), settings, picture: Some(picture) };
        self.carry_out(|pages| plan(pages, device, wish), may_move, Some(&key))
    }

    /// Makes an empty page behind another one, with arrows between them.
    pub fn new_page(&self, after: &str, may_move: bool) -> Result<Put, String> {
        let find = |pages: &[Page]| pages.iter().position(|p| p.id == after).ok_or("That page isn't on your Stream Deck any more.".to_owned());
        self.carry_out(|pages| new_page(pages, find(pages)?), may_move, None)
    }

    fn carry_out(&self, plan: impl FnOnce(&[Page]) -> Result<Plan, String>, may_move: bool, key: Option<&NewKey>) -> Result<Put, String> {
        self.run(|link, pages| {
            let plan = match plan(pages) {
                Ok(Plan::NewPage { moves: Some(_), .. }) if !may_move => return Ok(Err("That page is full now. Try again to make a new one.".into())),
                Ok(p) => p,
                Err(e) => return Ok(Err(e)),
            };
            put(link, pages, &plan, key, pictures).map(Ok)
        })?
    }

    /// Changes a key made earlier and returns its id, which may be a new one.
    /// Nothing if it isn't on the Stream Deck any more.
    pub fn change(&self, key: &str, play: &Play) -> Result<Option<String>, String> {
        self.run(|link, pages| change(link, pages, key, play))
    }

    pub fn sound_on(&self, key: &str) -> Result<Found, String> {
        self.run(|link, pages| sound_on(link, pages, key))
    }

    /// `picture` is what the key shows, if Synesthesia knows it. Otherwise it is looked up.
    pub fn relocate(&self, key: &str, to: &Spot, picture: Option<PathBuf>) -> Result<Vec<(String, String)>, String> {
        self.run(|link, pages| relocate(link, pages, key, to, |profile| picture.clone().or_else(|| pictures(profile).keys.remove(key))))
    }

    pub fn restore(&self, key: &str, was: &Value) -> Result<(), String> {
        self.run(|link, pages| restore(link, pages, key, was))
    }

    /// `picture` is what the key shows, if Synesthesia knows it. Any other is copied to `keep`, because it goes with the key.
    pub fn take(&self, key: &str, picture: Option<PathBuf>, keep: &Path) -> Result<Option<Taken>, String> {
        self.run(|link, pages| {
            take(link, pages, key, |profile| {
                picture.clone().or_else(|| {
                    let from = pictures(profile).keys.remove(key)?;
                    let to = keep.with_extension(from.extension()?);
                    fs::copy(from, &to).ok().map(|_| to)
                })
            })
        })
    }

    pub fn put_back(&self, old: &Taken) -> Result<String, String> {
        self.run(|link, pages| put_back(link, pages, old))
    }

    /// Takes a key made earlier off the Stream Deck.
    pub fn remove(&self, key: &str) -> Result<(), String> {
        self.run(|link, pages| {
            let Some(page) = with_key(pages, key, movable) else { return Ok(()) };
            on_page(link, pages, page, |l| l.call("action_delete", json!({ "action_id": key })))?;
            Ok(())
        })
    }
}

/// The page with this key, as long as it still plays a sound.
fn holding<'a>(pages: &'a [Page], key: &str) -> Option<&'a Page> {
    with_key(pages, key, |k| k.sound)
}

/// The kinds of keys Synesthesia makes itself.
fn movable(k: &Key) -> bool {
    k.sound || k.action == OPEN
}

fn with_key<'a>(pages: &'a [Page], key: &str, fits: impl Fn(&Key) -> bool) -> Option<&'a Page> {
    pages.iter().find(|p| p.keys.iter().any(|k| k.id == key && fits(k)))
}

// ---- Stream Deck's own files, which are only read ----

fn profiles() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("Elgato").join("StreamDeck").join("ProfilesV3"))
}

/// Pictures the person has chosen in a profile: per key, and for the arrows in general.
#[derive(Default)]
struct Pictures {
    keys: HashMap<String, PathBuf>,
    actions: HashMap<String, PathBuf>,
}

fn pictures(profile: &str) -> Pictures {
    let mut found = Pictures::default();
    let Some(dir) = profiles().map(|p| p.join(format!("{profile}.sdProfile")).join("Profiles")) else { return found };
    for page in fs::read_dir(dir).into_iter().flatten().flatten() {
        let read = fs::read_to_string(page.path().join("manifest.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        for actions in list(&read["Controllers"]).iter().filter_map(|c| c["Actions"].as_object()) {
            for a in actions.values() {
                let Some(image) = a["States"][0]["Image"].as_str().map(|i| page.path().join(i)).filter(|i| i.is_file()) else { continue };
                if [NEXT, PREVIOUS, INDICATOR].iter().any(|x| a["UUID"] == *x) {
                    found.actions.insert(text(&a["UUID"]), image.clone());
                }
                found.keys.insert(text(&a["ActionID"]), image);
            }
        }
    }
    found
}

/// The output most sound keys use, read from Stream Deck's profiles. New sounds go
/// there too, so they reach the same mixer channel or virtual microphone.
pub fn usual_output() -> Option<String> {
    fn walk(dir: &Path, depth: u8, seen: &mut HashMap<String, usize>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() && depth > 0 {
                walk(&path, depth - 1, seen);
            } else if e.file_name() == "manifest.json" {
                let read = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok());
                count_outputs(&read.unwrap_or(Value::Null), seen);
            }
        }
    }
    let mut seen = HashMap::new();
    walk(&profiles()?, 3, &mut seen);
    seen.into_iter().max_by_key(|(_, n)| *n).map(|(o, _)| o)
}

fn count_outputs(v: &Value, seen: &mut HashMap<String, usize>) {
    match v {
        Value::Object(o) => {
            if v["UUID"] == SOUND {
                *seen.entry(text(&v["Settings"]["outputType"])).or_default() += 1;
            }
            o.values().for_each(|x| count_outputs(x, seen));
        }
        Value::Array(a) => a.iter().for_each(|x| count_outputs(x, seen)),
        _ => {}
    }
}

/// Breaks a name into short lines, because a key is only about nine letters wide.
/// If `base` is the name without what tells a copy apart, that addition is always there.
pub fn key_title(name: &str, base: Option<&str>) -> String {
    if let Some((base, more)) = base.and_then(|b| Some((b, name.strip_prefix(b)?))).filter(|(_, more)| !more.trim().is_empty()) {
        let (base, more) = (lines_of(base), lines_of(more));
        if base.len() + more.len() > 3 {
            let more = &more[..more.len().min(2)];
            return base.iter().take(3 - more.len()).chain(more).map(String::as_str).collect::<Vec<_>>().join("\n");
        }
    }
    let mut lines = lines_of(name);
    lines.truncate(3);
    lines.join("\n")
}

fn lines_of(name: &str) -> Vec<String> {
    const WIDE: usize = 9;
    let mut lines: Vec<String> = Vec::new();
    for word in name.split_whitespace() {
        let long = word.chars().count();
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + long <= WIDE => {
                l.push(' ');
                l.push_str(word);
            }
            _ if long > WIDE + 1 => lines.push(word.chars().take(WIDE - 1).chain(['…']).collect()),
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

#[cfg(test)]
#[path = "deck_tests.rs"]
mod tests;
