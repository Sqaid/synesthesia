use super::*;

fn plan(pages: &[Page], wish: Option<&Spot>) -> Result<Plan, String> {
    super::plan(pages, "", wish)
}

/// A Stream Deck that exists only in memory. It is as strict as the real one:
/// keys change only on the page that is showing, and a taken key stays taken.
struct Pretend {
    pages: Vec<(String, Vec<Value>)>,
    showing: String,
    made: usize,
    gives_arrow: bool,
    /// Refuse this command the given number of calls from now.
    fail: Option<(&'static str, usize)>,
}

impl Pretend {
    /// Pages of sounds, given by which keys are taken. Two letters name an arrow.
    fn new(pages: &[&[(u32, u32, &str)]]) -> Self {
        let pages = pages.iter().enumerate().map(|(i, keys)| {
            let keys = keys.iter().map(|&(col, row, what)| {
                let uuid = match what { "->" => NEXT, "<-" => PREVIOUS, "##" => INDICATOR, "other" => "other", _ => SOUND };
                json!({ "id": format!("p{i}-{col}{row}"), "col": col, "row": row, "uuid": uuid, "title": what, "type_name": what, "controller": "Keypad", "settings": { "path": format!("{what}.wav"), "volume": 77 } })
            });
            (format!("p{i}"), keys.collect())
        });
        Self { pages: pages.collect(), showing: "p0".into(), made: 0, gives_arrow: true, fail: None }
    }
    fn layout(&self, page: usize) -> Vec<(u32, u32, &'static str)> {
        let mut keys: Vec<_> = self.pages[page].1.iter().map(|k| {
            let what = match k["uuid"].as_str().unwrap() { NEXT => "->", PREVIOUS => "<-", INDICATOR => "##", SOUND => "sound", _ => "other" };
            (number(&k["row"]), number(&k["col"]), what)
        }).collect();
        keys.sort();
        keys.into_iter().map(|(r, c, w)| (c, r, w)).collect()
    }
    fn find(&self, id: &str) -> Option<&Value> {
        self.pages.iter().flat_map(|p| &p.1).find(|k| k["id"] == id)
    }
    fn add(&mut self, wish: Option<&Spot>) -> Result<Put, Fault> {
        let pages = read_pages(self).unwrap();
        let plan = plan(&pages, wish).map_err(Fault::Refused)?;
        super::put(self, &pages, &plan, Some(&play().key()), |_| Pictures::default())
    }
}

fn play() -> Play<'static> {
    Play { file: Path::new("new.wav"), title: Some("new".into()), volume: 50, press: 1, output: Some(String::new()), picture: Picture::Keep }
}

impl Tools for Pretend {
    fn call(&mut self, tool: &str, a: Value) -> Result<Value, Fault> {
        if let Some((what, left)) = &mut self.fail {
            if *what == tool {
                if *left == 0 {
                    self.fail = None;
                    return Err(Fault::Refused("pretend trouble".into()));
                }
                *left -= 1;
            }
        }
        let no = |why: &str| Err(Fault::Refused(why.into()));
        let showing = self.showing.clone();
        let here = self.pages.iter_mut().find(|p| p.0 == showing).expect("a page is showing");
        let key = |here: &(String, Vec<Value>), id: &Value| here.1.iter().position(|k| k["id"] == *id);
        Ok(match tool {
            "device_list" => json!({ "devices": [{ "id": "d", "button_layout": { "columns": 5, "rows": 3 } }] }),
            "profile_list" => json!({ "profiles": [{ "id": "p", "name": "P" }] }),
            "layer_list" => json!({ "layers": self.pages.iter().enumerate().map(|(i, p)| json!({ "id": p.0, "page_index": i, "action_count": p.1.len(), "is_visible": p.0 == showing })).collect::<Vec<_>>() }),
            "layer_list_actions" => json!({ "actions": self.pages.iter().find(|p| a["layer_id"] == p.0).unwrap().1 }),
            "layer_get_visible" => json!({ "id": showing }),
            "profile_switch" => {
                let id = text(&a["layer_id"]);
                if !self.pages.iter().any(|p| p.0 == id) { return no("no such page"); }
                self.showing = id;
                Value::Null
            }
            "layer_create" => {
                self.made += 1;
                let id = format!("new{}", self.made);
                // The real one does this by itself too.
                let back = json!({ "id": format!("{id}-back"), "col": 0, "row": 2, "uuid": PREVIOUS, "title": "", "type_name": "", "controller": "Keypad", "settings": {} });
                let keys = if self.gives_arrow { vec![back] } else { vec![] };
                self.pages.insert(number(&a["index"]) as usize, (id.clone(), keys));
                json!({ "id": id })
            }
            "layer_delete" => {
                self.pages.retain(|p| a["layer_id"] != p.0);
                self.showing = self.pages[0].0.clone();
                Value::Null
            }
            "action_place" => {
                if a["layer_id"] != showing { return no("not showing"); }
                if here.1.iter().any(|k| k["col"] == a["col"] && k["row"] == a["row"]) { return no("taken"); }
                self.made += 1;
                let k = json!({ "id": format!("k{}", self.made), "col": a["col"], "row": a["row"], "uuid": a["action_type"], "title": a["title"], "settings": a["settings"], "controller": "Keypad", "type_name": "" });
                here.1.push(k.clone());
                k
            }
            "action_delete" => match key(here, &a["action_id"]) { Some(i) => here.1.remove(i), None => return no("not showing") },
            "action_get_settings" => match key(here, &a["id"]) { Some(i) => json!({ "settings": here.1[i]["settings"] }), None => return no("not showing") },
            "action_get_title" => match key(here, &a["action_id"]) { Some(i) => json!({ "states": [{ "title": here.1[i]["title"], "custom_style": false }] }), None => return no("not showing") },
            "action_set_title" => match key(here, &a["action_id"]) { Some(i) => { here.1[i]["title"] = a["title"].clone(); Value::Null } None => return no("not showing") },
            "action_set_icon" => match key(here, &a["action_id"]) { Some(i) => { here.1[i]["icon"] = a["icon"].clone(); Value::Null } None => return no("not showing") },
            "action_set_settings" => match key(here, &a["id"]) {
                Some(i) => { here.1[i]["settings"].as_object_mut().unwrap().extend(a["settings"].as_object().unwrap().clone()); Value::Null }
                None => return no("not showing"),
            },
            "action_move" => {
                if a["layer_id"] != showing { return no("not showing"); }
                let at = |c: &str, r: &str| here.1.iter().position(|k| k["col"] == a[c] && k["row"] == a[r]);
                let (Some(from), to) = (at("col", "row"), at("dest_col", "dest_row")) else { return no("no key there") };
                if let Some(to) = to {
                    (here.1[to]["col"], here.1[to]["row"]) = (a["col"].clone(), a["row"].clone());
                }
                (here.1[from]["col"], here.1[from]["row"]) = (a["dest_col"].clone(), a["dest_row"].clone());
                json!({ "action": here.1[from], "swapped_with": to.map(|i| here.1[i].clone()) })
            }
            other => panic!("unexpected {other}"),
        })
    }
}

/// Every key but the given ones, as sounds.
fn all_but(free: &[Place], special: &[(u32, u32, &'static str)]) -> Vec<(u32, u32, &'static str)> {
    (0..15).map(|i| (i % 5, i / 5)).filter(|k| !free.contains(k)).map(|(c, r)| (c, r, special.iter().find(|s| (s.0, s.1) == (c, r)).map_or("sound", |s| s.2))).collect()
}

fn decide(pages: &[&[(u32, u32, &str)]], wish: Option<(usize, Option<Place>)>) -> Result<Plan, String> {
    let pages = read_pages(&mut Pretend::new(pages)).unwrap();
    plan(&pages, wish.map(|(p, key)| Spot { page: format!("p{p}"), key }).as_ref())
}

#[test]
fn goes_where_the_sounds_are() {
    assert_eq!(decide(&[&[(0, 0, "other")], &[(0, 0, "other"), (1, 0, "a"), (0, 1, "b")]], None), Ok(Plan::Here { page: 1, key: (2, 0) }));
    assert!(plan(&[], None).is_err());
}

#[test]
fn wishes() {
    let pages: &[&[(u32, u32, &str)]] = &[&[(0, 0, "other")], &[(1, 0, "a")]];
    assert_eq!(decide(pages, Some((0, Some((3, 2))))), Ok(Plan::Here { page: 0, key: (3, 2) }));
    assert_eq!(decide(pages, Some((0, Some((0, 0))))), Ok(Plan::Here { page: 0, key: (1, 0) }), "a taken key is never replaced");
    assert_eq!(decide(pages, Some((0, Some((9, 9))))), Ok(Plan::Here { page: 0, key: (1, 0) }));
    assert_eq!(decide(pages, Some((7, None))), Ok(Plan::Here { page: 1, key: (0, 0) }), "a page that is gone");
}

#[test]
fn the_last_free_key_is_for_the_arrow() {
    let two = all_but(&[(0, 0), (1, 0)], &[]);
    let one = all_but(&[(1, 0)], &[]);
    assert_eq!(decide(&[&[], &two], None), Ok(Plan::Here { page: 1, key: (0, 0) }));
    assert_eq!(decide(&[&[], &one], None), Ok(Plan::NewPage { after: 1, arrow: Some((1, 0)), moves: None }));
    assert_eq!(decide(&[&[], &one], Some((1, Some((1, 0))))), Ok(Plan::Here { page: 1, key: (1, 0) }), "unless it was clicked");
    let with_arrow = all_but(&[(1, 0)], &[(4, 2, "->")]);
    assert_eq!(decide(&[&with_arrow], None), Ok(Plan::Here { page: 0, key: (1, 0) }));
}

#[test]
fn a_full_page() {
    let full = all_but(&[], &[]);
    assert_eq!(decide(&[&full], None), Ok(Plan::NewPage { after: 0, arrow: Some((4, 2)), moves: Some("p0-42".into()) }));
    let corner_used = all_but(&[], &[(4, 2, "other"), (3, 2, "other")]);
    assert_eq!(decide(&[&corner_used], None), Ok(Plan::NewPage { after: 0, arrow: Some((2, 2)), moves: Some("p0-22".into()) }));
    let with_arrow = all_but(&[], &[(4, 2, "->")]);
    assert_eq!(decide(&[&with_arrow], None), Ok(Plan::NewPage { after: 0, arrow: None, moves: None }));
    // The next page is used if it has sounds, but one for something else is left alone.
    assert_eq!(decide(&[&full, &[(0, 0, "a")]], None), Ok(Plan::Here { page: 1, key: (1, 0) }));
    assert!(matches!(decide(&[&full, &[(0, 0, "other")]], None), Ok(Plan::NewPage { after: 0, .. })));
}

#[test]
fn not_everything_can_grow() {
    let others: Vec<_> = (0..15).map(|i| (i % 5, i / 5, "other")).collect();
    assert!(decide(&[&others], Some((0, None))).unwrap_err().contains("make room"));
    let full = all_but(&[], &[]);
    let ten: Vec<&[(u32, u32, &str)]> = vec![&full; 10];
    assert!(decide(&ten, None).unwrap_err().contains("10 pages"));
    let mut keyboard = read_pages(&mut Pretend::new(&[&[(0, 0, "a"), (0, 1, "a")]])).unwrap();
    (keyboard[0].cols, keyboard[0].rows) = (1, 2);
    assert!(plan(&keyboard, None).unwrap_err().contains("full"));
}

#[test]
fn a_new_page_with_arrows_both_ways() {
    let mut d = Pretend::new(&[&[(4, 2, "->")], &all_but(&[(1, 0)], &[(0, 2, "<-"), (4, 0, "##")])]);
    let before = d.pages.clone();
    let put = d.add(None).unwrap();
    assert_eq!(d.pages.len(), 3);
    assert_eq!(d.layout(2), [(0, 0, "sound"), (4, 0, "##"), (0, 2, "<-")]);
    assert_eq!(d.find(&put.key).unwrap()["settings"]["path"], "new.wav");
    assert_eq!(d.pages[1].1.last().unwrap()["uuid"], NEXT);
    assert_eq!(d.pages[1].1[..14], before[1].1[..], "every key that was there still is");
    assert_eq!(d.pages[0], before[0]);
    assert_eq!((d.showing.as_str(), put.moved, put.warning), ("p0", None, None));
    // The next sound simply follows.
    d.add(None).unwrap();
    d.add(None).unwrap();
    assert_eq!((d.pages.len(), d.layout(2).len()), (3, 5));
}

#[test]
fn a_page_without_a_sound() {
    // Plenty of room: the arrow goes in the corner, and nothing moves.
    let mut d = Pretend::new(&[&[(0, 0, "a")], &[(0, 0, "other")]]);
    let pages = read_pages(&mut d).unwrap();
    let plan = new_page(&pages, 0).unwrap();
    assert_eq!(plan, Plan::NewPage { after: 0, arrow: Some((4, 2)), moves: None });
    let put = super::put(&mut d, &pages, &plan, None, |_| Pictures::default()).unwrap();
    assert_eq!((put.key.as_str(), put.page.as_deref(), &put.moved), ("", Some("new1"), &None));
    assert_eq!(d.layout(0), [(0, 0, "sound"), (4, 2, "->")]);
    assert_eq!(d.layout(1), [(4, 0, "##"), (0, 2, "<-"), (4, 2, "->")]);

    // From a page that has an arrow already, the new one comes in between.
    let pages = read_pages(&mut d).unwrap();
    let plan = new_page(&pages, 0).unwrap();
    assert_eq!(plan, Plan::NewPage { after: 0, arrow: None, moves: None });
    super::put(&mut d, &pages, &plan, None, |_| Pictures::default()).unwrap();
    assert_eq!((d.pages.len(), d.pages[2].0.as_str(), d.showing.as_str()), (4, "new1", "p0"));

    // Full: a sound moves along.
    let mut d = Pretend::new(&[&all_but(&[], &[(0, 0, "other")])]);
    let pages = read_pages(&mut d).unwrap();
    let put = super::put(&mut d, &pages, &new_page(&pages, 0).unwrap(), None, |_| Pictures::default()).unwrap();
    assert_eq!(put.moved.unwrap().0, "p0-42");
    assert_eq!(d.layout(1), [(0, 0, "sound"), (4, 0, "##"), (0, 2, "<-")]);
}

#[test]
fn other_devices() {
    let mut pages = read_pages(&mut Pretend::new(&[&[(0, 0, "a"), (1, 0, "a")], &[], &[]])).unwrap();
    for (i, p) in pages[1..].iter_mut().enumerate() {
        (p.device, p.profile, p.index) = ("mixer".into(), "banks".into(), i as u32);
        (p.cols, p.rows, p.fixed) = (2, 1, true);
    }
    let on = |pages: &[Page], wish| super::plan(pages, "mixer", wish);
    assert_eq!(on(&pages, None), Ok(Plan::Here { page: 1, key: (0, 0) }));
    let elsewhere = Spot { page: "p0".into(), key: Some((3, 0)) };
    assert_eq!(on(&pages, Some(&elsewhere)), Ok(Plan::Here { page: 1, key: (0, 0) }), "a page of another device");
    // A full bank goes on to the next, though it is empty. After the last there is no more.
    let key = |col| Key { id: String::new(), col, row: 0, label: String::new(), sound: true, action: String::new() };
    pages[1].keys = vec![key(0)];
    assert_eq!(on(&pages, None), Ok(Plan::Here { page: 1, key: (1, 0) }), "no key is kept for an arrow");
    pages[1].keys = vec![key(0), key(1)];
    assert_eq!(on(&pages, None), Ok(Plan::Here { page: 2, key: (0, 0) }));
    pages[2].keys = vec![key(0), key(1)];
    assert!(on(&pages, None).unwrap_err().contains("full"));
}

#[test]
fn a_sound_makes_room_on_a_full_page() {
    let mut d = Pretend::new(&[&all_but(&[], &[]), &[(0, 0, "other")]]);
    d.gives_arrow = false; // nor may it depend on that
    let put = d.add(None).unwrap();
    let (old, new) = put.moved.unwrap();
    assert_eq!(old, "p0-42");
    assert!(d.find(&old).is_none());
    let moved = d.find(&new).unwrap();
    assert_eq!((&moved["settings"]["volume"], &moved["title"]), (&json!(77), &json!("sound")));
    assert_eq!(d.layout(0).last(), Some(&(4, 2, "->")));
    assert_eq!(d.layout(1), [(0, 0, "sound"), (1, 0, "sound"), (4, 0, "##"), (0, 2, "<-"), (4, 2, "->")], "with an arrow on to the page behind it");
    assert_eq!(d.layout(2), [(0, 0, "other")]);
}

#[test]
fn trouble_halfway_leaves_everything_as_it_was() {
    let start = || Pretend { gives_arrow: false, ..Pretend::new(&[&[(4, 2, "->")], &all_but(&[], &[])]) };
    let failures = [("layer_create", 0), ("action_place", 0), ("action_place", 1), ("action_place", 2), ("action_place", 3), ("action_delete", 0), ("action_get_settings", 0), ("profile_switch", 1)];
    for fail in failures {
        let mut d = start();
        d.fail = Some(fail);
        assert!(d.add(None).is_err(), "{fail:?}");
        assert_eq!(d.pages, start().pages, "{fail:?}");
        assert_eq!(d.showing, "p0", "{fail:?}");
    }
    // Only the arrow itself comes after the point of no return. Then the sounds are safe, and it says so.
    let mut d = start();
    d.fail = Some(("action_place", 4));
    let put = d.add(None).unwrap();
    assert!(put.warning.unwrap().contains("arrow"));
    assert_eq!(d.pages.iter().flat_map(|p| &p.1).filter(|k| k["uuid"] == SOUND).count(), 16);
}

#[test]
fn thumbnails() {
    let with = |picture| Play { picture, ..play() };
    let thumbnail = || with(Picture::Set("t.png".into()));
    let mut d = Pretend::new(&[&[], &[(0, 0, "a"), (1, 0, "b")]]);
    let pages = read_pages(&mut d).unwrap();
    let there = plan(&pages, None).unwrap();
    let put = super::put(&mut d, &pages, &there, Some(&thumbnail().key()), |_| Pictures::default()).unwrap();
    assert_eq!(d.find(&put.key).unwrap()["icon"], "t.png");

    // On a key that is already there. Without a wish, its picture is left alone.
    assert_eq!(change(&mut d, &pages, "p1-10", &thumbnail()).unwrap().as_deref(), Some("p1-10"));
    assert_eq!(change(&mut d, &pages, "p1-10", &play()).unwrap().as_deref(), Some("p1-10"));
    assert_eq!((&d.find("p1-10").unwrap()["icon"], &d.find("p1-10").unwrap()["title"]), (&json!("t.png"), &json!("new")));

    // Off again: the same place, sound and title, without the picture.
    let new = change(&mut d, &pages, "p1-10", &with(Picture::Clear)).unwrap().unwrap();
    let key = d.find(&new).unwrap();
    assert_eq!((&key["col"], &key["row"], &key["title"], &key["settings"]["path"], &key["icon"]), (&json!(1), &json!(0), &json!("new"), &json!("new.wav"), &Value::Null));
    assert_eq!((d.find("p1-10"), d.pages[1].1.len(), d.showing.as_str()), (None, 3, "p0"));
    assert_eq!(change(&mut d, &pages, "gone", &play()).unwrap(), None);

    // The sound is what matters: a picture that fails is a warning.
    d.fail = Some(("action_set_icon", 0));
    let pages = read_pages(&mut d).unwrap();
    let put = super::put(&mut d, &pages, &plan(&pages, None).unwrap(), Some(&thumbnail().key()), |_| Pictures::default()).unwrap();
    assert!(put.warning.unwrap().contains("picture") && d.find(&put.key).is_some());
}

#[test]
fn a_key_that_starts_a_program() {
    let mut d = Pretend::new(&[&[], &[(0, 0, "a")]]);
    let pages = read_pages(&mut d).unwrap();
    let key = NewKey { action: OPEN, title: "Get link".into(), settings: json!({ "path": "\"C:\\x y.exe\" --link" }), picture: Some("p.png".into()) };
    let put = super::put(&mut d, &pages, &plan(&pages, None).unwrap(), Some(&key), |_| Pictures::default()).unwrap();
    let there = d.find(&put.key).unwrap();
    assert_eq!((&there["uuid"], &there["settings"]["path"], &there["icon"]), (&json!(OPEN), &json!("\"C:\\x y.exe\" --link"), &json!("p.png")));
    // It isn't taken for a sound, and never moves or changes like one.
    let pages = read_pages(&mut d).unwrap();
    assert_eq!((pages[1].sounds(), holding(&pages, &put.key).is_some()), (1, false));
    assert_eq!(change(&mut d, &pages, &put.key, &play()).unwrap(), None);
    assert!(with_key(&pages, &put.key, |k| k.action == OPEN).is_some());
}
#[test]
fn a_keyboard_is_not_the_first_choice() {
    let mut pages = read_pages(&mut Pretend::new(&[&[], &[]])).unwrap();
    (pages[0].cols, pages[0].rows) = (1, 6);
    assert_eq!(plan(&pages, None), Ok(Plan::Here { page: 1, key: (0, 0) }));
}

#[test]
fn titles_fit_a_key() {
    assert_eq!(key_title("Metal pipe falling", None), "Metal\npipe\nfalling");
    assert_eq!(key_title("oh no", None), "oh no");
    assert_eq!(key_title("Supercalifragilistic", None), "Supercal…");
    assert_eq!(key_title("a very long name that goes on", None), "a very\nlong name\nthat goes");
    // What tells a copy apart is always there.
    let copy = |base: &str, more: &str| key_title(&format!("{base} {more}"), Some(base));
    assert_eq!(copy("Air horn", "(fried)"), "Air horn\n(fried)");
    assert_eq!(copy("a very long name that goes on", "(fried)"), "a very\nlong name\n(fried)");
    assert_eq!(copy("a very long name that goes on", "(low quality)"), "a very\n(low\nquality)");
    assert_eq!(copy("a very long name", "2"), "a very\nlong name\n2");
    assert_eq!(copy("oh no", "2"), "oh no 2");
    assert_eq!(key_title("Boom", Some("Boom")), "Boom");
}

#[test]
fn finds_the_usual_output() {
    let key = |o: &str| json!({ "UUID": SOUND, "Settings": { "outputType": o } });
    let v = json!({ "Controllers": [{ "Actions": { "0,0": key("mixer"), "1,0": key("mixer"), "2,0": key(""), "3,0": { "UUID": "other" } } }] });
    let mut seen = HashMap::new();
    count_outputs(&v, &mut seen);
    assert_eq!((seen["mixer"], seen[""]), (2, 1));
}

#[test]
fn reads_what_a_key_plays() {
    let mut t = Pretend::new(&[&[(0, 0, "other")], &[(1, 0, "a")]]);
    let pages = read_pages(&mut t).unwrap();
    let found = sound_on(&mut t, &pages, "p1-10").unwrap();
    assert_eq!(found, Found { file: "a.wav".into(), title: "a".into(), volume: 77, press: 0, was: json!({ "title": "a", "settings": { "path": "a.wav", "volume": 77 } }) });
    assert_eq!(t.showing, "p0", "the page that was showing shows again");
    assert!(sound_on(&mut t, &pages, "p0-00").is_err(), "not a sound");
    assert!(sound_on(&mut t, &pages, "gone").is_err());
}

#[test]
fn moving_a_key() {
    let start = || Pretend::new(&[&[(0, 0, "a"), (1, 0, "b"), (2, 0, "other")], &[(1, 0, "c"), (4, 2, "->")]]);
    let go = |t: &mut Pretend, key: &str, page: &str, at| {
        let pages = read_pages(t).unwrap();
        relocate(t, &pages, key, &Spot { page: page.into(), key: Some(at) }, |_| Some("own.png".into()))
    };
    let at = |t: &Pretend, id: &str| t.find(id).map(|k| (number(&k["col"]), number(&k["row"])));
    let mut t = start();
    assert_eq!(go(&mut t, "p0-00", "p0", (3, 1)).unwrap(), [], "a key keeps its id on its own page");
    assert_eq!(t.layout(0), [(1, 0, "sound"), (2, 0, "other"), (3, 1, "sound")]);
    // Two sounds change places.
    go(&mut t, "p0-00", "p0", (1, 0)).unwrap();
    assert_eq!((at(&t, "p0-00"), at(&t, "p0-10")), (Some((1, 0)), Some((3, 1))));

    // To another page, with everything it had.
    let mut t = start();
    let new = go(&mut t, "p0-00", "p1", (0, 0)).unwrap();
    assert_eq!((new.len(), new[0].0.as_str()), (1, "p0-00"));
    let key = t.find(&new[0].1).unwrap();
    assert_eq!((&key["title"], &key["settings"], &key["icon"]), (&json!("a"), &json!({ "path": "a.wav", "volume": 77 }), &json!("own.png")));
    assert_eq!(t.layout(0), [(1, 0, "sound"), (2, 0, "other")]);
    assert_eq!(t.showing, "p0");

    // Anything but a sound is never replaced, and nothing on another page is.
    let same = |t: &Pretend| assert_eq!((t.layout(0), t.layout(1)), (start().layout(0), start().layout(1)));
    for (page, at) in [("p0", (2, 0)), ("p1", (1, 0)), ("p1", (4, 2)), ("gone", (0, 0))] {
        let mut t = start();
        assert!(go(&mut t, "p0-00", page, at).is_err());
        same(&t);
    }
    // If the old key can't go, the new one goes again.
    let mut t = start();
    t.fail = Some(("action_delete", 0));
    assert!(go(&mut t, "p0-00", "p1", (0, 0)).is_err());
    same(&t);
}

#[test]
fn undoing_a_change_to_a_key() {
    let mut t = Pretend::new(&[&[(0, 0, "a")], &[(1, 0, "b")]]);
    let pages = read_pages(&mut t).unwrap();
    let was = sound_on(&mut t, &pages, "p1-10").unwrap().was;
    change(&mut t, &pages, "p1-10", &play()).unwrap();
    assert_eq!(t.find("p1-10").unwrap()["title"], "new");
    restore(&mut t, &pages, "p1-10", &was).unwrap();
    let key = t.find("p1-10").unwrap();
    assert_eq!((&key["title"], &key["settings"]["path"], &key["settings"]["volume"]), (&json!("b"), &json!("b.wav"), &json!(77)));
    assert_eq!(t.showing, "p0");
}

#[test]
fn undoing_that_a_key_was_taken_off() {
    let mut t = Pretend::new(&[&[(0, 0, "a")], &[(1, 0, "b"), (2, 0, "other")]]);
    let pages = read_pages(&mut t).unwrap();
    let old = take(&mut t, &pages, "p1-10", |_| Some("own.png".into())).unwrap().unwrap();
    assert_eq!(t.layout(1), [(2, 0, "other")]);
    let pages = read_pages(&mut t).unwrap();
    let new = put_back(&mut t, &pages, &old).unwrap();
    let key = t.find(&new).unwrap();
    assert_eq!((&key["title"], &key["settings"]["volume"], &key["icon"]), (&json!("b"), &json!(77), &json!("own.png")));
    assert_eq!((t.layout(1), t.showing.as_str()), (vec![(1, 0, "sound"), (2, 0, "other")], "p0"));
    // Not over something that is there by now.
    let pages = read_pages(&mut t).unwrap();
    assert!(put_back(&mut t, &pages, &old).is_err());
    assert!(take(&mut t, &pages, "gone", |_| None).unwrap().is_none());
    assert!(take(&mut t, &pages, "p1-20", |_| None).unwrap().is_none(), "not one of our kinds");
}

#[test]
fn what_stays_the_way_it_is() {
    let mut t = Pretend::new(&[&[(0, 0, "a")]]);
    let pages = read_pages(&mut t).unwrap();
    change(&mut t, &pages, "p0-00", &Play { title: None, output: None, ..play() }).unwrap();
    let key = t.find("p0-00").unwrap();
    assert_eq!((&key["title"], &key["settings"]["volume"], &key["settings"]["outputType"]), (&json!("a"), &json!(50), &Value::Null));
}

/// Only reads. Needs the Stream Deck app: `cargo test -- --ignored`
#[test]
#[ignore]
fn real_pages() {
    let pages = Deck::default().pages().unwrap();
    for p in &pages {
        println!("{} / {} {}x{}: {} keys, {} sounds, free {:?}", p.profile_name, p.name, p.cols, p.rows, p.keys.len(), p.sounds(), p.free_keys().next());
    }
    println!("next: {:?}, output: {:?}", plan(&pages, None), usual_output());
    assert!(!pages.is_empty());
}

/// Makes a profile of its own on the real Stream Deck, fills it, and deletes it again.
/// Because that is visible, it also wants SYNESTHESIA_TEST_PROFILE to be set.
#[test]
#[ignore]
fn real_new_pages() {
    if env::var_os("SYNESTHESIA_TEST_PROFILE").is_none() {
        return;
    }
    let deck = Deck::default();
    let work = deck.run(|t, pages| {
        let big = pages.iter().find(|p| p.cols >= 3 && p.rows >= 2).expect("a Stream Deck with room for arrows");
        let (device, all) = (big.device.clone(), (big.cols * big.rows) as usize);
        let showing = text(&t.call("layer_get_visible", json!({ "device_id": device }))?["id"]);
        let home = pages.iter().find(|p| p.id == showing).expect("the page that is showing").clone();
        let profile = text(&t.call("profile_create", json!({ "device_id": device, "name": "Synesthesia test" }))?["id"]);
        assert!(!profile.is_empty() && pages.iter().all(|p| p.profile != profile));

        // Whatever happens in here, the profile is deleted below.
        let tried = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), Fault> {
            let mine = |t: &mut Link| Ok::<_, Fault>(read_pages(t)?.into_iter().filter(|p| p.profile == profile).collect::<Vec<_>>());
            let play = |n: usize| Play { file: Path::new(r"C:\Windows\Media\ding.wav"), title: Some(format!("test {n}")), volume: 10 + n as u8, press: 1, output: Some(String::new()), picture: Picture::Keep };
            for n in 0..all * 2 - 2 {
                let pages = mine(t)?;
                let plan = plan(&pages, None).map_err(Fault::Refused)?;
                let put = super::put(t, &pages, &plan, Some(&play(n).key()), |_| super::pictures(&home.profile)).inspect_err(|e| {
                    let keys = |p: &Page| p.keys.iter().map(|k| (k.col, k.row)).collect::<Vec<_>>();
                    println!("sound {n}: {e:?}\n{plan:?}\nbefore {:?}\nnow {:?}", pages.iter().map(keys).collect::<Vec<_>>(), mine(t).unwrap().iter().map(keys).collect::<Vec<_>>());
                })?;
                assert_eq!(put.warning, None);
            }
            let look = |pages: &[Page]| pages.iter().map(|p| p.keys.iter().map(|k| (k.row, k.col, k.action.rsplit('.').next().unwrap().to_owned())).collect::<std::collections::BTreeSet<_>>()).collect::<Vec<_>>();
            let pages = mine(t)?;
            for (p, keys) in pages.iter().zip(look(&pages)) {
                println!("{}: {} sounds, {:?}", p.name, p.sounds(), keys.iter().filter(|k| k.2 != "playaudio").collect::<Vec<_>>());
            }
            assert_eq!(pages.iter().map(Page::sounds).collect::<Vec<_>>(), [all - 1, all - 3, 2]);

            // Now a page that is full without an arrow: take the arrow on page 1 away and put a sound there.
            let first = &pages[0];
            let arrow = first.keys.iter().find(|k| k.action == NEXT).unwrap().clone();
            on_page(t, &pages, first, |t| t.call("action_delete", json!({ "action_id": arrow.id })))?;
            for p in pages[1..].iter().rev() {
                show(t, &profile, &p.id)?;
                t.call("layer_delete", json!({ "layer_id": p.id }))?;
            }
            let pages = mine(t)?;
            let last = Spot { page: pages[0].id.clone(), key: Some((arrow.col, arrow.row)) };
            let there = plan(&pages, Some(&last)).map_err(Fault::Refused)?;
            super::put(t, &pages, &there, Some(&play(40).key()), |_| Pictures::default())?;
            let pages = mine(t)?;
            let grow = plan(&pages, None).map_err(Fault::Refused)?;
            println!("full: {grow:?}");
            let put = super::put(t, &pages, &grow, Some(&play(41).key()), |_| super::pictures(&home.profile))?;
            let (_, new) = put.moved.expect("a sound moved");
            let pages = mine(t)?;
            show(t, &profile, &pages[1].id)?;
            let copy = read_key(t, &new)?;
            println!("moved: {copy}");
            assert_eq!((&copy["title"], &copy["settings"]["volume"]), (&json!("test 40"), &json!(50)));
            assert_eq!(pages.iter().map(Page::sounds).collect::<Vec<_>>(), [all - 1, 2]);
            assert!(pages[0].has(NEXT) && pages[1].has(PREVIOUS) && pages[1].has(INDICATOR));
            Ok(())
        }));
        t.call("profile_delete", json!({ "profile_id": profile }))?;
        show(t, &home.profile, &home.id)?;
        let after = read_pages(t)?;
        let same = |p: &[Page]| p.iter().map(|p| (p.id.clone(), p.keys.clone())).collect::<Vec<_>>();
        assert_eq!(same(&after), same(pages), "the person's own pages are as they were");
        tried.unwrap_or_else(|e| std::panic::resume_unwind(e))
    });
    work.unwrap();
}
