//! Draws the logo and gives Synesthesia.exe its icon, version and manifest.
//! Usually a resource compiler does that; here it is written out directly, so
//! nothing but Rust has to be installed.

use std::{env, fs, path::Path};

/// The logo, on a 512 by 512 square. `assets/icon.svg` is the same drawing.
mod logo {
    const TILE: [f32; 3] = [29.0, 31.0, 36.0];
    const PUPIL: [f32; 3] = [241.0, 238.0, 232.0];
    /// Sound bars that together have the shape of an eye, each with a colour of its own:
    /// the middle of the bar, half its height, and the colour.
    const BARS: [(f32, f32, [f32; 3]); 5] = [
        (96.0, 42.0, [255.0, 179.0, 71.0]),
        (176.0, 108.0, [255.0, 107.0, 77.0]),
        (256.0, 152.0, [240.0, 84.0, 140.0]),
        (336.0, 108.0, [155.0, 107.0, 242.0]),
        (416.0, 42.0, [76.0, 164.0, 255.0]),
    ];
    /// The smallest icons only have room for three.
    const FEW: [(f32, f32, [f32; 3]); 3] = [(112.0, 80.0, BARS[1].2), (256.0, 160.0, BARS[2].2), (400.0, 80.0, BARS[3].2)];

    fn rounded(x: f32, y: f32, half: f32, r: f32) -> f32 {
        let (qx, qy) = ((x - 256.0).abs() - half + r, (y - 256.0).abs() - half + r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    }
    /// Distance to an upright bar with round ends.
    fn bar(x: f32, y: f32, middle: f32, half: f32, width: f32) -> f32 {
        let past = ((y - 256.0).abs() - (half - width / 2.0)).max(0.0);
        (x - middle).hypot(past) - width / 2.0
    }

    pub fn draw(size: u32) -> Vec<u8> {
        let scale = 512.0 / size as f32;
        let (bars, width): (&[_], f32) = if size <= 24 { (&FEW, 96.0) } else { (&BARS, 52.0) };
        let mut out = Vec::with_capacity((size * size * 4) as usize);
        for py in 0..size {
            for px in 0..size {
                let (x, y) = ((px as f32 + 0.5) * scale, (py as f32 + 0.5) * scale);
                let cover = |d: f32| (0.5 - d / scale).clamp(0.0, 1.0);
                let mut c = TILE;
                let mut over = |top: [f32; 3], a: f32| (0..3).for_each(|i| c[i] += (top[i] - c[i]) * a);
                for (middle, half, colour) in bars {
                    over(*colour, cover(bar(x, y, *middle, *half, width)));
                }
                if size > 24 {
                    // The pupil, with a gap around it.
                    let far = (x - 256.0).hypot(y - 256.0);
                    over(TILE, cover(far - 50.0));
                    over(PUPIL, cover(far - 34.0));
                }
                out.extend(c.map(|v| v.round() as u8));
                out.push((cover(rounded(x, y, 256.0, 116.0)) * 255.0).round() as u8);
            }
        }
        out
    }
}

fn png(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, size, size);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&logo::draw(size)).unwrap();
    out
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>"#;

fn align(v: &mut Vec<u8>, to: usize) {
    while v.len() % to != 0 {
        v.push(0);
    }
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// What Explorer shows under Properties, Details.
fn version() -> Vec<u8> {
    fn block(key: &str, value: &[u8], value_len: usize, is_text: bool, children: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0, 0];
        b.extend((value_len as u16).to_le_bytes());
        b.extend((is_text as u16).to_le_bytes());
        b.extend(utf16(key));
        align(&mut b, 4);
        b.extend(value);
        for c in children {
            align(&mut b, 4);
            b.extend(c);
        }
        let len = (b.len() as u16).to_le_bytes();
        b[..2].copy_from_slice(&len);
        b
    }
    let number = |name: &str| env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap().parse::<u32>().unwrap();
    let (high, low) = (number("MAJOR") << 16 | number("MINOR"), number("PATCH") << 16);
    let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0u32].iter().flat_map(|n| n.to_le_bytes()).collect();
    let full = env::var("CARGO_PKG_VERSION").unwrap();
    let text: Vec<_> = [("FileDescription", "Synesthesia"), ("ProductName", "Synesthesia"), ("OriginalFilename", "Synesthesia.exe"), ("FileVersion", &full), ("ProductVersion", &full)]
        .iter()
        .map(|(k, v)| block(k, &utf16(v), v.encode_utf16().count() + 1, true, &[]))
        .collect();
    let language = [0x09, 0x04, 0xB0, 0x04]; // English, Unicode
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len(),
        false,
        &[
            block("StringFileInfo", &[], 0, true, &[block("040904b0", &[], 0, true, &text)]),
            block("VarFileInfo", &[], 0, true, &[block("Translation", &language, 4, false, &[])]),
        ],
    )
}

/// An object file with one `.rsrc` section. `items` is sorted by type, then number.
fn resources(items: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut kinds: Vec<u32> = items.iter().map(|i| i.0).collect();
    kinds.dedup();
    let table = |count: usize| {
        let mut t = vec![0u8; 12]; // no flags, date or version; no named entries
        t.extend(0u16.to_le_bytes());
        t.extend((count as u16).to_le_bytes());
        t
    };
    const DOWN: u32 = 0x8000_0000;
    // Types first, then one table per type, one per item (its language), then where the data is.
    let first = 16 + 8 * kinds.len();
    let languages = first + kinds.len() * 16 + items.len() * 8;
    let places = languages + items.len() * 24;
    let mut data_at = places + items.len() * 16;

    let mut s = table(kinds.len());
    let mut at = first;
    for k in &kinds {
        s.extend(k.to_le_bytes());
        s.extend((at as u32 | DOWN).to_le_bytes());
        at += 16 + 8 * items.iter().filter(|i| i.0 == *k).count();
    }
    for k in &kinds {
        let mine: Vec<_> = items.iter().enumerate().filter(|(_, i)| i.0 == *k).collect();
        s.extend(table(mine.len()));
        for (n, item) in mine {
            s.extend(item.1.to_le_bytes());
            s.extend(((languages + n * 24) as u32 | DOWN).to_le_bytes());
        }
    }
    for n in 0..items.len() {
        s.extend(table(1));
        s.extend(1033u32.to_le_bytes());
        s.extend(((places + n * 16) as u32).to_le_bytes());
    }
    let mut fixes = Vec::new();
    for (_, _, data) in items {
        fixes.push(s.len() as u32);
        for n in [data_at as u32, data.len() as u32, 0, 0] {
            s.extend(n.to_le_bytes());
        }
        data_at = (data_at + data.len()).next_multiple_of(8);
    }
    for (_, _, data) in items {
        s.extend(data);
        align(&mut s, 8);
    }

    let mut o = Vec::new();
    let symbols = 20 + 40 + s.len() + fixes.len() * 10;
    o.extend(0x8664u16.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend((symbols as u32).to_le_bytes());
    o.extend(1u32.to_le_bytes());
    o.extend([0; 4]);
    o.extend(b".rsrc\0\0\0");
    for n in [0, 0, s.len() as u32, 60, (60 + s.len()) as u32, 0, fixes.len() as u32, 0x4030_0040] {
        o.extend(n.to_le_bytes());
    }
    o.extend(&s);
    for f in fixes {
        o.extend(f.to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(3u16.to_le_bytes()); // "address without the image base"
    }
    o.extend(b".rsrc\0\0\0");
    o.extend(0u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend([3, 0]); // static, no extra records
    o.extend(4u32.to_le_bytes()); // empty string table
    o
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut items = Vec::new();
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    for (i, size) in sizes.iter().enumerate() {
        let data = png(*size);
        group.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]); // 256 is written as 0
        group.extend((data.len() as u32).to_le_bytes());
        group.extend((i as u16 + 1).to_le_bytes());
        items.push((3, i as u32 + 1, data));
    }
    items.push((14, 1, group));
    items.push((16, 1, version()));
    items.push((24, 1, MANIFEST.as_bytes().to_vec()));

    let out = env::var("OUT_DIR").unwrap();
    let object = Path::new(&out).join("resources.o");
    fs::write(&object, resources(&items)).unwrap();
    fs::write(Path::new(&out).join("icon.png"), png(512)).unwrap();
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
