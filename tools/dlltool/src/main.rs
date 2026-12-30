//! A stand-in for GNU `dlltool`, used only while building.
//!
//! rustc calls `dlltool` to make import libraries, and the copy that comes with
//! the GNU toolchain needs an assembler that doesn't come with it. This one
//! writes the finished object files itself, so MinGW doesn't have to be installed.
//!
//! The library has the layout GNU ld expects, which is not Microsoft's short one:
//! a first object with the import descriptor, one object per function, and a last
//! one that ends the tables. ld puts the pieces in order by file name. Every
//! library has its own names for its first and last object, so that several
//! crates can each import from the same DLL.

use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    process::exit,
};

fn main() {
    if let Err(e) = run() {
        eprintln!("dlltool: {e}");
        exit(1);
    }
}

struct Export {
    name: String,
    /// What the DLL calls it, if that is something else.
    import: String,
    ordinal: Option<u16>,
    data: bool,
}

fn run() -> Result<(), String> {
    let (mut def, mut dll, mut lib) = (None, None, None);
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-d" => def = Some(value()?),
            "-D" => dll = Some(value()?),
            "-l" => lib = Some(value()?),
            "-m" => {
                let machine = value()?;
                if machine != "i386:x86-64" {
                    return Err(format!("only 64-bit x86 is supported, not {machine}"));
                }
            }
            "-f" | "--temp-prefix" => drop(value()?),
            _ => {} // --no-leading-underscore and the like already hold here
        }
    }
    let def = def.ok_or("no .def file given")?;
    let dll = dll.ok_or("no DLL name given")?;
    let lib = lib.ok_or("no output given")?;

    let text = fs::read_to_string(&def).map_err(|e| format!("{def}: {e}"))?;
    let exports: Vec<_> = text.lines().skip_while(|l| l.trim() != "EXPORTS").skip(1).filter_map(export).collect();
    if exports.is_empty() {
        return Err(format!("{def} lists no exports"));
    }

    let mut hash = DefaultHasher::new();
    lib.hash(&mut hash);
    let unique = format!("{:016x}", hash.finish());
    let (head, name) = (format!("_head_{unique}"), format!("_{unique}_iname"));

    let mut members = vec![(format!("{dll}_a.o"), first(&head, &name))];
    for (i, e) in exports.iter().enumerate() {
        members.push((format!("{dll}_b{i:05}.o"), function(e, &head)));
    }
    members.push((format!("{dll}_c.o"), last(&dll, &name)));
    fs::write(&lib, archive(&members)).map_err(|e| format!("{lib}: {e}"))
}

/// Reads one line such as `CreateFileW` or `Something @12 NONAME`.
fn export(line: &str) -> Option<Export> {
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let (name, import) = first.split_once("==").unwrap_or((first, first));
    let mut e = Export { name: name.trim_matches('"').into(), import: import.trim_matches('"').into(), ordinal: None, data: false };
    let (mut number, mut noname) = (None, false);
    for w in words {
        match w {
            "NONAME" => noname = true,
            "DATA" => e.data = true,
            _ => number = w.strip_prefix('@').and_then(|n| n.parse().ok()).or(number),
        }
    }
    e.ordinal = number.filter(|_| noname);
    Some(e)
}

// ---- object files ----

const CODE: u32 = 0x6000_0020;
const DATA: u32 = 0xC000_0040;
const ADDRESS: u16 = 3; // relative to the image base
const NEARBY: u16 = 4; // relative to the next instruction

struct Section {
    name: &'static str,
    align: u32,
    flags: u32,
    data: Vec<u8>,
    /// Where an address goes, whose it is, and how it is written.
    fixes: Vec<(u32, &'static str, u16)>,
}

fn section(name: &'static str, align: u32, data: Vec<u8>) -> Section {
    Section { name, align, flags: DATA, data, fixes: vec![] }
}

/// A symbol others can see: what this file calls it, its real name, and its section (0: elsewhere).
type Symbol<'a> = (&'static str, &'a str, u16);

struct Object {
    data: Vec<u8>,
    symbols: Vec<String>,
}

fn object(sections: Vec<Section>, symbols: &[Symbol]) -> Object {
    let mut strings: Vec<u8> = vec![0; 4];
    let mut table = Vec::new();
    // Each section has a symbol with its own name, then come the public ones.
    let all = sections.iter().enumerate().map(|(i, s)| (s.name, s.name, i as u16 + 1, 3u8)).chain(symbols.iter().map(|s| (s.0, s.1, s.2, 2u8)));
    let mut index = Vec::new();
    for (alias, name, place, class) in all {
        index.push(alias);
        if name.len() <= 8 {
            table.extend(name.bytes().chain(std::iter::repeat(0)).take(8));
        } else {
            table.extend(0u32.to_le_bytes());
            table.extend((strings.len() as u32).to_le_bytes());
            strings.extend(name.bytes().chain([0]));
        }
        table.extend(0u32.to_le_bytes());
        table.extend(place.to_le_bytes());
        let function = class == 2 && place > 0 && sections[place as usize - 1].flags == CODE;
        table.extend(if function { 0x20u16 } else { 0 }.to_le_bytes());
        table.extend([class, 0]);
    }
    let size = strings.len() as u32;
    strings[..4].copy_from_slice(&size.to_le_bytes());

    let start = 20 + 40 * sections.len();
    let body: usize = sections.iter().map(|s| s.data.len() + s.fixes.len() * 10).sum();
    let mut o = Vec::new();
    o.extend(0x8664u16.to_le_bytes());
    o.extend((sections.len() as u16).to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend(((start + body) as u32).to_le_bytes());
    o.extend((index.len() as u32).to_le_bytes());
    o.extend([0; 4]);
    let mut at = start as u32;
    for s in &sections {
        o.extend(s.name.bytes().chain(std::iter::repeat(0)).take(8));
        let (size, fixes) = (s.data.len() as u32, s.fixes.len() as u32);
        let flags = s.flags | (s.align.trailing_zeros() + 1) << 20;
        for n in [0, 0, size, if size > 0 { at } else { 0 }, if fixes > 0 { at + size } else { 0 }, 0, fixes, flags] {
            o.extend(n.to_le_bytes());
        }
        at += size + fixes * 10;
    }
    for s in &sections {
        o.extend(&s.data);
        for (offset, whose, kind) in &s.fixes {
            o.extend(offset.to_le_bytes());
            o.extend((index.iter().position(|a| a == whose).expect("a known symbol") as u32).to_le_bytes());
            o.extend(kind.to_le_bytes());
        }
    }
    o.extend(table);
    o.extend(strings);
    Object { data: o, symbols: symbols.iter().filter(|s| s.2 > 0).map(|s| s.1.to_owned()).collect() }
}

/// The import descriptor, and where this DLL's two tables begin.
fn first(head: &str, name: &str) -> Object {
    let mut descriptor = section(".idata$2", 4, vec![0; 20]);
    descriptor.fixes = vec![(0, ".idata$4", ADDRESS), (12, "name", ADDRESS), (16, ".idata$5", ADDRESS)];
    object(vec![descriptor, section(".idata$5", 8, vec![]), section(".idata$4", 8, vec![])], &[("head", head, 1), ("name", name, 0)])
}

fn function(e: &Export, head: &str) -> Object {
    let jump = Section { name: ".text", align: 4, flags: CODE, data: vec![0xFF, 0x25, 0, 0, 0, 0, 0x90, 0x90], fixes: vec![(2, "pointer", NEARBY)] };
    let mut needs = section(".idata$7", 4, vec![0; 4]); // brings in the first object
    needs.fixes = vec![(0, "head", ADDRESS)];
    let entry = |name| {
        let mut s = section(name, 8, vec![0; 8]);
        match e.ordinal {
            Some(n) => s.data = (1u64 << 63 | n as u64).to_le_bytes().to_vec(),
            None => s.fixes = vec![(0, ".idata$6", ADDRESS)],
        }
        s
    };
    let mut hint: Vec<u8> = [0, 0].into_iter().chain(e.import.bytes()).chain([0]).collect();
    hint.resize(hint.len().next_multiple_of(2), 0);
    let sections = vec![jump, needs, entry(".idata$5"), entry(".idata$4"), section(".idata$6", 2, hint)];
    let pointer = format!("__imp_{}", e.name);
    let mut symbols: Vec<Symbol> = vec![("pointer", &pointer, 3), ("head", head, 0)];
    if !e.data {
        symbols.push(("function", &e.name, 1));
    }
    object(sections, &symbols)
}

/// Ends both tables and names the DLL.
fn last(dll: &str, name: &str) -> Object {
    let text = dll.bytes().chain([0]).collect();
    object(vec![section(".idata$4", 8, vec![0; 8]), section(".idata$5", 8, vec![0; 8]), section(".idata$7", 4, text)], &[("name", name, 3)])
}

// ---- the archive around them ----

fn archive(members: &[(String, Object)]) -> Vec<u8> {
    let entry = |name: &str, size: usize| format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`\n", 0, 0, 0, 644).into_bytes();
    let even = |v: &mut Vec<u8>| if v.len() % 2 == 1 { v.push(b'\n') };

    let mut names = Vec::new();
    let mut headers = Vec::new();
    for (name, o) in members {
        headers.push(entry(&format!("/{}", names.len()), o.data.len()));
        names.extend(format!("{name}/\n").bytes());
    }
    even(&mut names);
    let count: usize = members.iter().map(|m| m.1.symbols.len()).sum();
    let mut text: Vec<u8> = members.iter().flat_map(|m| &m.1.symbols).flat_map(|s| s.bytes().chain([0])).collect();
    if text.len() % 2 == 1 {
        text.push(0);
    }

    let index = 4 + 4 * count + text.len();
    let mut at = 8 + 60 + index + 60 + names.len();
    let mut out = b"!<arch>\n".to_vec();
    out.extend(entry("/", index));
    out.extend((count as u32).to_be_bytes());
    for (_, o) in members {
        for _ in &o.symbols {
            out.extend((at as u32).to_be_bytes());
        }
        at += 60 + o.data.len().next_multiple_of(2);
    }
    out.extend(text);
    out.extend(entry("//", names.len()));
    out.extend(&names);
    for (header, (_, o)) in headers.iter().zip(members) {
        out.extend(header);
        out.extend(&o.data);
        even(&mut out);
    }
    out
}
