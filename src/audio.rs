//! Turns a downloaded or imported sound into a trimmed sound file, which every device can play.
//! Everything is streamed, so a long video doesn't fill the memory.

use crate::{
    effects,
    encode::{Encoder, Format},
};
use serde::Deserialize;
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, codecs::CODEC_TYPE_NULL, errors::Error, formats::FormatOptions, io::MediaSourceStream,
    meta::MetadataOptions, probe::Hint,
};

/// How many bars the waveform in the editor has.
const BARS: usize = 400;
/// And how many bars a second there are when it is zoomed in.
const FINE: u32 = 500;
/// Effects need the whole part in memory, so it can't be too long.
const LONGEST: f64 = 600.0;
/// Fade at a cut, so it doesn't click.
const FADE: f64 = 0.008;
/// How loud sounds are made when they are evened out, in LUFS. Loud enough for
/// a soundboard, and low enough that most sounds get there without distortion.
const LEVEL: f64 = -16.0;
/// No sample gets louder than this (-1 dB), and nothing more than ten times as loud.
const CEILING: f64 = 0.891;
const MOST: f64 = 10.0;

pub struct Sound {
    pub seconds: f64,
    /// Loudness over time, 0 to 100 per bar.
    pub peaks: Vec<u8>,
}

/// Decodes `file` and hands every block to `sink` as interleaved samples with
/// their rate and channel count. `sink` returns false when it has enough.
fn decode(file: &Path, mut sink: impl FnMut(&[f32], u32, usize) -> Result<bool, String>) -> Result<(), String> {
    const BAD: &str = "This sound can't be read. Its file may be damaged, or of a kind Synesthesia doesn't know.";
    let source = File::open(file).map_err(|_| "The original sound is missing. Add it again.")?;
    let stream = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(&file.extension().unwrap_or_default().to_string_lossy());
    let mut format = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|_| BAD)?
        .format;
    // A video with sound has a picture track too, which has no sample rate.
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
        .ok_or(BAD)?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|_| BAD)?;
    let mut samples: Option<SampleBuffer<f32>> = None;
    let mut mixed = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(Error::ResetRequired) => return Ok(()),
            Err(_) => return Err(BAD.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let block = match decoder.decode(&packet) {
            Ok(b) => b,
            Err(Error::DecodeError(_)) => continue, // one damaged block is a tiny gap, not a reason to stop
            Err(_) => return Err(BAD.into()),
        };
        let spec = *block.spec();
        let need = block.capacity() * spec.channels.count();
        if samples.as_ref().is_none_or(|s| s.capacity() < need) {
            samples = Some(SampleBuffer::new(block.capacity() as u64, spec));
        }
        let s = samples.as_mut().unwrap();
        s.copy_interleaved_ref(block);
        let (mut block, mut channels) = (s.samples(), spec.channels.count());
        if channels > 2 {
            // Surround sound: what the other speakers would play goes to both sides.
            mixed.clear();
            mixed.extend(block.chunks_exact(channels).flat_map(|f| {
                let rest = f[2..].iter().sum::<f32>() / (channels - 2) as f32;
                [(f[0] + rest) * 0.7, (f[1] + rest) * 0.7]
            }));
            (block, channels) = (&mixed, 2);
        }
        if !sink(block, spec.rate, channels)? {
            return Ok(());
        }
    }
}

/// The loudest sample of every moment, `per_second` times a second, and the length in seconds.
fn loudest(file: &Path, per_second: u32) -> Result<(Vec<f32>, f64), String> {
    let (mut frames, mut rate) = (0usize, 44_100);
    let mut fine: Vec<f32> = Vec::new();
    decode(file, |s, r, channels| {
        rate = r;
        let step = (r / per_second).max(1) as usize;
        for frame in s.chunks_exact(channels) {
            let i = frames / step;
            if i == fine.len() {
                fine.push(0.0);
            }
            fine[i] = frame.iter().fold(fine[i], |a, x| a.max(x.abs()));
            frames += 1;
        }
        Ok(true)
    })?;
    if frames == 0 {
        return Err("There is no sound in this.".into());
    }
    Ok((fine, frames as f64 / rate as f64))
}

fn percent(x: f32) -> u8 {
    (x.min(1.0) * 100.0).round() as u8
}

/// The waveform for zooming in: 0 to 100, evenly spread over the whole sound.
pub fn waveform(file: &Path) -> Result<Vec<u8>, String> {
    Ok(loudest(file, FINE)?.0.into_iter().map(percent).collect())
}

/// How long the sound is and how loud it is over time.
pub fn measure(file: &Path) -> Result<Sound, String> {
    let (fine, seconds) = loudest(file, 100)?;
    let bars = BARS.min(fine.len());
    let peaks = (0..bars)
        .map(|i| {
            let (a, b) = (i * fine.len() / bars, (i + 1) * fine.len() / bars);
            percent(fine[a..b.max(a + 1)].iter().fold(0f32, |a, x| a.max(*x)))
        })
        .collect();
    Ok(Sound { seconds, peaks })
}

/// Measures loudness the way radio and streaming do (ITU-R BS.1770): highs count
/// more than lows, and quiet moments don't count.
struct Meter {
    /// Two filters, as b0 b1 b2 a1 a2.
    filters: [[f64; 5]; 2],
    /// What the filters remember, for each channel.
    memory: Vec<[[f64; 2]; 2]>,
    /// Frames in a tenth of a second.
    step: usize,
    frames: usize,
    sum: f64,
    /// The energy of every tenth of a second.
    steps: Vec<f64>,
    peak: f64,
}

impl Meter {
    fn new(rate: u32, channels: usize) -> Self {
        let filter = |frequency: f64, q: f64, gain: Option<f64>| {
            let k = (std::f64::consts::PI * frequency / rate as f64).tan();
            let a0 = 1.0 + k / q + k * k;
            let (a1, a2) = (2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0);
            match gain {
                Some(db) => {
                    let high = 10f64.powf(db / 20.0);
                    let band = high.powf(0.499_666_774_154_541_6);
                    [(high + band * k / q + k * k) / a0, 2.0 * (k * k - high) / a0, (high - band * k / q + k * k) / a0, a1, a2]
                }
                None => [1.0, -2.0, 1.0, a1, a2],
            }
        };
        let filters = [filter(1_681.974_450_955_533, 0.707_175_236_955_419_6, Some(3.999_843_853_973_347)), filter(38.135_470_876_024_44, 0.500_327_037_323_877_3, None)];
        Self { filters, memory: vec![[[0.0; 2]; 2]; channels], step: (rate as usize / 10).max(1), frames: 0, sum: 0.0, steps: vec![], peak: 0.0 }
    }

    fn add(&mut self, frame: &[f32]) {
        for (memory, x) in self.memory.iter_mut().zip(frame) {
            let mut x = *x as f64;
            self.peak = self.peak.max(x.abs());
            for (m, [b0, b1, b2, a1, a2]) in memory.iter_mut().zip(self.filters) {
                let y = b0 * x + m[0];
                *m = [b1 * x - a1 * y + m[1], b2 * x - a2 * y];
                x = y;
            }
            self.sum += x * x;
        }
        self.frames += 1;
        if self.frames == self.step {
            self.steps.push(self.sum / self.step as f64);
            (self.frames, self.sum) = (0, 0.0);
        }
    }

    /// In LUFS. Nothing if it is silent.
    fn loudness(&self) -> Option<f64> {
        // One channel comes out of two speakers.
        let speakers = if self.memory.len() == 1 { 2.0 } else { 1.0 };
        let level = |energy: f64| -0.691 + 10.0 * (energy * speakers).log10();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let blocks: Vec<f64> = if self.steps.len() < 4 {
            // Shorter than one block, so it counts as a whole.
            let frames = self.steps.len() * self.step + self.frames;
            vec![(self.steps.iter().sum::<f64>() * self.step as f64 + self.sum) / frames.max(1) as f64]
        } else {
            self.steps.windows(4).map(mean).collect()
        };
        let heard: Vec<f64> = blocks.into_iter().filter(|e| level(*e) > -70.0).collect();
        if heard.is_empty() {
            return None;
        }
        let gate = level(mean(&heard)) - 10.0;
        let counted: Vec<f64> = heard.into_iter().filter(|e| level(*e) > gate).collect();
        Some(level(mean(&counted)))
    }

    fn gain(&self) -> f64 {
        let Some(loudness) = self.loudness() else { return 1.0 };
        10f64.powf((LEVEL - loudness) / 20.0).min(CEILING / self.peak).min(MOST)
    }
}

/// How many times louder a part has to be to sound as loud as other sounds.
pub fn even_out(from: &Path, start: f64, end: f64) -> Result<f64, String> {
    let mut meter = None;
    span(from, start, end, |frame, rate, _| {
        meter.get_or_insert_with(|| Meter::new(rate, frame.len())).add(frame);
        Ok(())
    })?;
    Ok(meter.map_or(1.0, |m| m.gain()))
}

/// What is done to a sound besides trimming it.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Finish {
    pub normalize: bool,
    pub fry: bool,
    pub nuke: bool,
    pub low: bool,
    pub pops: bool,
    /// How low the quality is if it is `low`, from 0 to 100.
    pub amount: u8,
    /// How deep fried it is if it is `fry`, from 0 to 100.
    pub fry_amount: u8,
    /// How many times as fast, and how many semitones higher.
    pub speed: f64,
    pub pitch: f64,
    /// In seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    /// How much louder, in dB, after everything else.
    pub boost: f64,
}

impl Default for Finish {
    fn default() -> Self {
        Self { normalize: false, fry: false, nuke: false, low: false, pops: false, amount: 50, fry_amount: 50, speed: 1.0, pitch: 0.0, fade_in: 0.0, fade_out: 0.0, boost: 0.0 }
    }
}

impl Finish {
    /// Whether samples change by more than how loud they are.
    fn effects(self) -> bool {
        self.fry || self.nuke || self.low || self.pops || (self.speed, self.pitch, self.fade_in, self.fade_out, self.boost) != (1.0, 0.0, 0.0, 0.0, 0.0)
    }
    /// With every number inside its limits.
    pub fn sane(self) -> Self {
        Self {
            amount: self.amount.min(100),
            fry_amount: self.fry_amount.min(100),
            speed: self.speed.clamp(0.5, 2.0),
            pitch: self.pitch.clamp(-12.0, 12.0),
            fade_in: self.fade_in.clamp(0.0, 10.0),
            fade_out: self.fade_out.clamp(0.0, 10.0),
            boost: self.boost.clamp(0.0, 24.0),
            ..self
        }
    }
}

/// Makes the file that a key plays. Returns how much louder it is than the original, if that is all that changed.
pub fn make(from: &Path, to: &Path, start: f64, end: f64, finish: Finish) -> Result<f64, String> {
    if finish.effects() {
        let (data, _) = with_effects(from, start, end, finish)?;
        let format = Format::of(to);
        replace(to, |partial| {
            if format == Format::Wav {
                return std::fs::write(partial, data).map_err(|e| format!("The sound can't be saved: {e}"));
            }
            let wav = parse(&data, 100).ok_or("The effects went wrong.")?;
            let mut out = Encoder::new(partial, format, wav.rate, wav.channels as usize)?;
            wav.samples.chunks(wav.rate as usize).try_for_each(|x| out.add(x))?;
            out.finish()
        })?;
        return Ok(1.0);
    }
    let gain = if finish.normalize { even_out(from, start, end)? } else { 1.0 };
    cut(from, to, start, end, gain)?;
    Ok(gain)
}

/// The same as a WAV in memory, for listening before it is saved, and how many pops were taken out.
pub fn with_effects(from: &Path, start: f64, end: f64, finish: Finish) -> Result<(Vec<u8>, usize), String> {
    let finish = finish.sane();
    if end - start > LONGEST {
        return Err("Remove pops and the effects work on up to 10 minutes. Choose a shorter part.".into());
    }
    let (mut x, mut rate, mut channels) = (Vec::new(), 44_100, 2);
    span(from, start, end, |frame, r, _| {
        (rate, channels) = (r, frame.len());
        x.extend_from_slice(frame);
        Ok(())
    })?;
    if x.is_empty() {
        return Err("There is no sound in this part.".into());
    }
    let level = |x: &[f32]| {
        let mut meter = Meter::new(rate, channels);
        x.chunks_exact(channels).for_each(|frame| meter.add(frame));
        meter.gain()
    };
    let pops = if finish.pops { effects::remove_pops(&mut x, channels, rate) } else { 0 };
    if (finish.speed, finish.pitch) != (1.0, 0.0) {
        x = effects::speed_and_pitch(x, channels, rate, finish.speed, finish.pitch);
    }
    if finish.low {
        effects::low_quality(&mut x, channels, rate, finish.amount);
    }
    if finish.nuke {
        let gain = level(&x);
        effects::nuke(&mut x, channels, rate, gain);
    } else if finish.fry {
        let gain = level(&x);
        effects::deep_fry(&mut x, channels, rate, gain, finish.fry_amount);
    }
    let mut gain = if finish.normalize { level(&x) as f32 } else { 1.0 };
    if finish.boost > 0.0 {
        effects::boost(&mut x, channels, rate, gain * 10f32.powf(finish.boost as f32 / 20.0));
        gain = 1.0;
    }
    if finish.fade_in + finish.fade_out > 0.0 {
        effects::fade(&mut x, channels, rate, (finish.fade_in, finish.fade_out));
    }
    let (frames, fade) = (x.len() / channels, (FADE * rate as f64) as usize);
    let mut data = header(rate, channels as u16, x.len() as u32 * 2);
    for (i, frame) in x.chunks_exact(channels).enumerate() {
        let near = if start == 0.0 { frames - i } else { (i + 1).min(frames - i) };
        let gain = if near < fade { gain * near as f32 / fade as f32 } else { gain };
        data.extend(frame.iter().flat_map(|x| ((x * gain * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()));
    }
    Ok((data, pops))
}

/// The same part without the silence at its start and end.
pub fn without_silence(from: &Path, start: f64, end: f64) -> Result<(f64, f64), String> {
    let (mut blocks, mut sum, mut frames) = (Vec::new(), 0.0, 0);
    span(from, start, end, |frame, rate, _| {
        sum += frame.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / frame.len() as f64;
        frames += 1;
        if frames == (rate / 100).max(1) {
            blocks.push((sum / frames as f64).sqrt());
            (sum, frames) = (0.0, 0);
        }
        Ok(())
    })?;
    let (first, last) = heard(&blocks).ok_or("There is no sound in this part.")?;
    // A little room, so a soft start and the end of an echo stay.
    Ok(((start + first as f64 / 100.0 - 0.02).max(start), (start + (last + 1) as f64 / 100.0 + 0.06).min(end)))
}

/// When there is a boom, in seconds.
pub fn booms(file: &Path) -> Result<Vec<f64>, String> {
    let mut finder = None;
    decode(file, |s, rate, channels| {
        let f = finder.get_or_insert_with(|| Bass::new(rate));
        s.chunks_exact(channels).for_each(|frame| f.add(frame.iter().map(|x| *x as f64).sum::<f64>() / channels as f64));
        Ok(true)
    })?;
    Ok(finder.map_or(vec![], |f| f.booms()))
}

/// The energy of every 10 ms: of the bass, of what is clearly above it, and of everything.
struct Bass {
    step: usize,
    /// How far each of the filters goes along with a sample. They let through what is below 150, 300 and 1500 Hz.
    follow: [f64; 3],
    memory: [[f64; 4]; 3],
    frames: usize,
    sum: [f64; 3],
    blocks: Vec<[f64; 3]>,
    /// The sound between 300 and 1500 Hz, with only every eighth of a millisecond or so, for finding the same sound again.
    wave: Vec<f32>,
    /// How many samples each of those stands for, and how many went by.
    hop: usize,
    at: usize,
    under: [f64; 3],
}
const DEEP: usize = 0;
const HIGH: usize = 1;
const ALL: usize = 2;

impl Bass {
    fn new(rate: u32) -> Self {
        let follow = [150.0, 300.0, 1500.0].map(|hz| 1.0 - (-std::f64::consts::TAU * hz / rate as f64).exp());
        let (step, hop) = ((rate as usize / 100).max(1), (rate as usize / 5_500).max(1));
        Self { step, follow, memory: [[0.0; 4]; 3], frames: 0, sum: [0.0; 3], blocks: vec![], wave: vec![], hop, at: 0, under: [0.0; 3] }
    }

    fn add(&mut self, x: f64) {
        let mut below = [x; 3];
        for ((memory, follow), y) in self.memory.iter_mut().zip(self.follow).zip(&mut below) {
            for m in memory {
                *m += (*y - *m) * follow;
                *y = *m;
            }
        }
        for (sum, y) in self.sum.iter_mut().zip([below[0], x - below[1], x]) {
            *sum += y * y;
        }
        // Three filters take the bass out, and what is too fast for so few samples is gone already.
        let mut y = below[2];
        for m in &mut self.under {
            *m += (y - *m) * self.follow[1];
            y -= *m;
        }
        if self.at % self.hop == 0 {
            self.wave.push(y as f32);
        }
        self.at += 1;
        self.frames += 1;
        if self.frames == self.step {
            self.blocks.push(self.sum.map(|s| s / self.step as f64));
            (self.frames, self.sum) = (0, [0.0; 3]);
        }
    }

    /// A boom is a sudden, loud sound that is mostly bass and lingers. A drum is gone
    /// sooner, a voice has less bass, and a bass line doesn't start that suddenly.
    /// Some booms rumble and rattle as well. Those have to hold on longer, without
    /// the gaps that there are between syllables.
    fn booms(&self) -> Vec<f64> {
        let n = self.blocks.len();
        // How loud one of the three is between two blocks.
        let level = |kind: usize, a: usize, b: usize| {
            let part = &self.blocks[a.min(n)..b.min(n)];
            (part.iter().map(|x| x[kind]).sum::<f64>() / part.len().max(1) as f64).sqrt()
        };
        let mut found = Vec::new();
        let (mut i, mut last) = (0, None::<(usize, f64, f64)>);
        while i + 25 < n {
            let peak = (i..i + 10).map(|k| level(DEEP, k, k + 3)).fold(0.0, f64::max);
            let before = level(DEEP, i.saturating_sub(12), i.saturating_sub(2));
            let hit = |i: usize| level(HIGH, i, i + 8);
            let calm = level(HIGH, i.saturating_sub(12), i.saturating_sub(2));
            // Another one often starts while the last one still lingers. That one's own ups and
            // downs don't count: they are only bass, without the hit at the start.
            let sudden = match last {
                Some((at, was, hard)) if i - at < 200 => peak > before * 1.8 && peak > was * 0.7 && (0..6).any(|k| hit(i + k) > hard.max(calm * 1.6 / 0.7) * 0.7),
                _ => peak > before * 3.0,
            };
            let starts = level(DEEP, i, i + 2) > peak * 0.25;
            let part = |to: usize| level(DEEP, i, i + to) / level(ALL, i, i + to).max(1e-9);
            let lingers = level(DEEP, i + 15, i + 40) > peak * 0.2;
            let holds = i + 70 <= n && (0..7).all(|k| level(DEEP, i + k * 10, i + k * 10 + 10) > peak * 0.2);
            if peak > 0.1 && sudden && starts && lingers && (part(30) > 0.7 || part(60) > 0.4 && holds) {
                // It starts at the first big step up.
                let rise = |k: &usize| level(DEEP, *k, k + 2) - level(DEEP, k.saturating_sub(2), *k);
                let most = (i..i + 12).map(|k| rise(&k)).fold(0.0, f64::max);
                i = (i..i + 12).find(|k| rise(k) >= most * 0.5).unwrap_or(i);
                found.push(i as f64 / 100.0);
                last = Some((i, peak, hit(i)));
                i += 20;
            } else {
                i += 1;
            }
        }
        self.with_repeats(found)
    }

    /// When booms follow each other quickly, a new one drowns in the last one. But then it is
    /// nearly always the same sound, so that is what is looked for during two seconds after each.
    fn with_repeats(&self, found: Vec<f64>) -> Vec<f64> {
        let second = self.step as f64 * 100.0 / self.hop as f64;
        let after = |seconds: f64| (second * seconds) as usize;
        let long = after(0.25);
        let energy = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
        let mut repeats = Vec::new();
        for &boom in &found {
            if repeats.iter().any(|t: &f64| (t - boom).abs() < 0.15) {
                continue; // the one it repeats is cleaner
            }
            let from = after(boom);
            let Some(sound) = self.wave.get(from..from + long) else { continue };
            let whole = energy(sound);
            // Without anything but bass there is nothing to recognize it by.
            let blocks = &self.blocks[((boom * 100.0) as usize).min(self.blocks.len())..];
            if whole / long as f64 <= blocks.iter().take(25).map(|b| b[ALL]).sum::<f64>() / 25.0 * 0.0005 {
                continue;
            }
            // How much what is played at a moment is the same, up to 1. It has to be at least half as loud.
            let same = |at: usize| {
                let Some(there) = self.wave.get(at..at + long) else { return 0.0 };
                let both = sound.iter().zip(there).map(|(a, b)| (a * b) as f64).sum::<f64>();
                if both < whole * 0.5 { 0.0 } else { both / (energy(there) * whole).sqrt() }
            };
            // A steady tone is the same all the time, so that says nothing.
            if (from + after(0.05)..from + after(0.15)).any(|at| same(at) > 0.45) {
                continue;
            }
            let mut last = from;
            while let Some(at) = (last + after(0.15)..last + after(2.0)).find(|at| same(*at) > 0.45) {
                last = (at..at + after(0.1)).max_by(|a, b| same(*a).total_cmp(&same(*b))).unwrap_or(at);
                repeats.push((last as f64 / second * 100.0).round() / 100.0);
            }
        }
        let mut all = [found, repeats].concat();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|b, a| *b - *a < 0.15);
        all
    }
}
/// The first and last moment with sound, from how loud every 10 ms is. Silence is 40 dB below
/// the loudest moment, because recordings are never quite silent. One tick isn't sound yet.
fn heard(blocks: &[f64]) -> Option<(usize, usize)> {
    let limit = (blocks.iter().fold(0.0f64, |a, b| a.max(*b)) * 0.01).max(0.0005);
    let sound = |i: &usize| blocks[*i] > limit && blocks[*i + 1] > limit;
    let ends = 0..blocks.len().saturating_sub(1);
    Some((ends.clone().find(sound)?, ends.rev().find(sound)? + 1))
}

/// Writes the part from `start` to `end` (seconds), `gain` times as loud. The name of the file
/// says which format it gets, and it only gets that name once it is complete.
pub fn cut(from: &Path, to: &Path, start: f64, end: f64, gain: f64) -> Result<f64, String> {
    replace(to, |partial| write_cut(from, partial, Format::of(to), start, end, gain))
}

fn replace<T>(to: &Path, write: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let partial = to.with_extension(format!("{}.part", Format::of(to).extension()));
    let result = write(&partial).and_then(|done| {
        std::fs::rename(&partial, to).map_err(|_| "The sound is in use. Stop it and try again.".to_owned())?;
        Ok(done)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// Hands every frame between `start` and `end` to `sink`, with the sample rate
/// and how many frames it is away from the nearest cut.
fn span(from: &Path, start: f64, end: f64, mut sink: impl FnMut(&[f32], u32, u64) -> Result<(), String>) -> Result<(), String> {
    let mut at = 0u64;
    decode(from, |s, rate, channels| {
        let (first, last) = ((start * rate as f64) as u64, (end * rate as f64) as u64);
        for frame in s.chunks_exact(channels) {
            if at >= last {
                return Ok(false);
            }
            if at >= first {
                // The very start of a video isn't a cut.
                let near = if start == 0.0 { last - at } else { (at - first + 1).min(last - at) };
                sink(frame, rate, near)?;
            }
            at += 1;
        }
        Ok(true)
    })
}

/// A sound that is being written: a WAV by us, and anything else by Windows.
enum Out {
    Wav { file: BufWriter<File>, frames: u64, rate: u32, channels: usize },
    Other(Encoder),
}

fn full(e: std::io::Error) -> String {
    format!("The sound can't be saved: {e}")
}

impl Out {
    fn new(to: &Path, format: Format, rate: u32, channels: usize) -> Result<Self, String> {
        if format != Format::Wav {
            return Encoder::new(to, format, rate, channels).map(Self::Other);
        }
        let mut file = BufWriter::new(File::create(to).map_err(full)?);
        file.write_all(&[0; 44]).map_err(full)?;
        Ok(Self::Wav { file, frames: 0, rate, channels })
    }

    fn add(&mut self, frame: &[i16]) -> Result<(), String> {
        match self {
            Self::Wav { file, frames, .. } => {
                *frames += 1;
                frame.iter().try_for_each(|x| file.write_all(&x.to_le_bytes())).map_err(full)
            }
            Self::Other(out) => out.add(frame),
        }
    }

    fn finish(self) -> Result<(), String> {
        match self {
            Self::Wav { mut file, frames, rate, channels } => {
                let bytes = u32::try_from(frames * channels as u64 * 2).ok().filter(|b| *b < u32::MAX - 36).ok_or("That part is too long for one sound.")?;
                file.seek(SeekFrom::Start(0)).map_err(full)?;
                file.write_all(&header(rate, channels as u16, bytes)).map_err(full)?;
                file.flush().map_err(full)
            }
            Self::Other(out) => out.finish(),
        }
    }
}

fn write_cut(from: &Path, to: &Path, format: Format, start: f64, end: f64, gain: f64) -> Result<f64, String> {
    let mut out: Option<Out> = None;
    let (mut written, mut rate, mut samples) = (0u64, 44_100, Vec::new());
    span(from, start, end, |frame, r, near| {
        rate = r;
        let fade = (FADE * r as f64) as u64;
        let gain = if near < fade { gain as f32 * near as f32 / fade as f32 } else { gain as f32 };
        samples.clear();
        samples.extend(frame.iter().map(|x| (x * gain * 32767.0).round().clamp(-32768.0, 32767.0) as i16));
        if out.is_none() {
            out = Some(Out::new(to, format, r, frame.len())?);
        }
        written += 1;
        out.as_mut().map_or(Ok(()), |out| out.add(&samples))
    })?;
    out.ok_or("There is no sound in this part.")?.finish()?;
    Ok(written as f64 / rate as f64)
}
/// One of our own sounds, read back into memory.
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

/// Reads a sound that `cut` or `make` has written, with its volume changed (0 to 100).
pub fn read(file: &Path, volume: u8) -> Result<Wav, String> {
    const AGAIN: &str = "Open the sound and save it to make it again.";
    let damaged = || format!("The sound's file is damaged. {AGAIN}");
    let data = std::fs::read(file).map_err(|_| format!("The sound's file is missing. {AGAIN}"))?;
    if Format::of(file) == Format::Wav {
        return parse(&data, volume).ok_or_else(damaged);
    }
    let gain = volume.min(100) as f32 / 100.0;
    let mut wav = Wav { rate: 0, channels: 0, samples: Vec::new() };
    decode(file, |s, rate, channels| {
        (wav.rate, wav.channels) = (rate, channels as u16);
        wav.samples.extend(s.iter().map(|x| (x * gain * 32767.0).round().clamp(-32768.0, 32767.0) as i16));
        Ok(true)
    })
    .map_err(|_| damaged())?;
    if wav.samples.is_empty() { Err(damaged()) } else { Ok(wav) }
}

/// One of our own WAVs, which have nothing between the header and the samples.
fn parse(data: &[u8], volume: u8) -> Option<Wav> {
    if data.len() < 46 || !data.starts_with(b"RIFF") || &data[36..40] != b"data" {
        return None;
    }
    let gain = volume.min(100) as i32;
    let samples = data[44..].chunks_exact(2).map(|b| (i16::from_le_bytes([b[0], b[1]]) as i32 * gain / 100) as i16).collect();
    let number = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    Some(Wav { rate: number(24), channels: number(22) as u16, samples })
}

/// What kind of sound file this is, for the window.
pub fn mime(data: &[u8]) -> &'static str {
    match data {
        [b'R', b'I', b'F', b'F', ..] => "audio/wav",
        [b'f', b'L', b'a', b'C', ..] => "audio/flac",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "audio/mp4",
        [b'O', b'g', b'g', b'S', ..] => "audio/ogg",
        [0xFF, x, ..] if x & 0xF6 == 0xF0 => "audio/aac",
        _ => "audio/mpeg",
    }
}
/// Writes a copy with another volume, always as WAV.
pub fn with_volume(from: &Path, to: &Path, volume: u8) -> Result<(), String> {
    let wav = read(from, volume)?;
    let mut data = header(wav.rate, wav.channels, wav.samples.len() as u32 * 2);
    data.extend(wav.samples.iter().flat_map(|s| s.to_le_bytes()));
    std::fs::write(to, data).map_err(|e| format!("The sound can't be saved: {e}"))
}

/// What evening out would still change about a WAV.
#[cfg(test)]
pub fn gain_of_wav(file: &Path) -> f64 {
    let wav = read(file, 100).unwrap();
    let mut meter = Meter::new(wav.rate, wav.channels as usize);
    for frame in wav.samples.chunks_exact(wav.channels as usize) {
        meter.add(&frame.iter().map(|s| *s as f32 / 32767.0).collect::<Vec<_>>());
    }
    meter.gain()
}

#[cfg(test)]
pub fn booms_in(x: &[f32]) -> Vec<f64> {
    let mut bass = Bass::new(44_100);
    x.chunks_exact(2).for_each(|f| bass.add((f[0] + f[1]) as f64 / 2.0));
    bass.booms()
}

/// Every sample of a part.
#[cfg(test)]
pub fn samples(from: &Path, start: f64, end: f64) -> Vec<f32> {
    let mut x = Vec::new();
    span(from, start, end, |frame, _, _| {
        x.extend_from_slice(frame);
        Ok(())
    })
    .unwrap();
    x
}

/// A WAV with this many samples, all as loud as can be.
#[cfg(test)]
pub fn test_wav(samples: usize) -> Vec<u8> {
    [header(44_100, 2, samples as u32 * 2), i16::MAX.to_le_bytes().repeat(samples)].concat()
}

fn header(rate: u32, channels: u16, bytes: u32) -> Vec<u8> {
    let block = channels * 2;
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((36 + bytes).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(channels.to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * block as u32).to_le_bytes());
    h.extend(block.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(bytes.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surround_sound() {
        // Six channels, with a sound only in the middle, where voices are.
        let (rate, frames) = (48_000, 24_000);
        let mut data = header(rate, 6, frames * 12).to_vec();
        for i in 0..frames {
            let x = ((i as f32 * 0.06).sin() * 20_000.0) as i16;
            [0, 0, x, 0, 0, 0].iter().for_each(|v| data.extend(v.to_le_bytes()));
        }
        let folder = std::env::temp_dir().join(format!("synesthesia-surround-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("a.wav"), folder.join("b.wav"));
        std::fs::write(&from, data).unwrap();
        let measured = measure(&from).map(|m| m.seconds);
        let gain = make(&from, &to, 0.0, 0.5, Finish::default());
        let made = std::fs::read(&to);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!((measured.unwrap() - 0.5).abs() < 0.001);
        gain.unwrap();
        let made = made.unwrap();
        assert_eq!(made[22], 2, "two sides");
        let loudest = |side: usize| made[44..].chunks_exact(4).map(|f| i16::from_le_bytes([f[side], f[side + 1]]).unsigned_abs()).max().unwrap();
        assert!(loudest(0) > 2000 && loudest(0) == loudest(2), "{} {}", loudest(0), loudest(2));
    }

    #[test]
    fn wav_header() {
        let h = header(44_100, 2, 1000);
        assert_eq!(h.len(), 44);
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 1036);
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 176_400);
    }

    /// A meter that heard a tone of 997 Hz for so many seconds at each of these peaks.
    fn tone(rate: u32, channels: usize, parts: &[(f64, f64)]) -> Meter {
        let mut m = Meter::new(rate, channels);
        for &(peak, seconds) in parts {
            for i in 0..(rate as f64 * seconds) as usize {
                let x = peak * (i as f64 * 997.0 * std::f64::consts::TAU / rate as f64).sin();
                m.add(&vec![x as f32; channels]);
            }
        }
        m
    }

    #[test]
    fn loudness() {
        let is = |m: Meter, lufs: f64| assert!((m.loudness().unwrap() - lufs).abs() < 0.1, "{:?}, not {lufs}", m.loudness());
        // By definition, a full tone on both sides is 0 LUFS, and a tenth of it 20 less.
        is(tone(48_000, 2, &[(1.0, 2.0)]), 0.0);
        is(tone(44_100, 2, &[(0.1, 2.0)]), -20.0);
        is(tone(44_100, 1, &[(0.1, 2.0)]), -20.0);
        is(tone(44_100, 2, &[(0.1, 0.2)]), -20.0);
        // A long pause doesn't make it quieter.
        is(tone(48_000, 2, &[(0.1, 30.0), (0.0, 20.0)]), -20.0);
        assert_eq!(tone(48_000, 2, &[(0.0, 1.0)]).loudness(), None);
        assert_eq!(Meter::new(48_000, 2).loudness(), None);
    }

    #[test]
    fn sounds_are_evened_out() {
        let is = |m: Meter, gain: f64| assert!((m.gain() - gain).abs() < 0.02, "{}, not {gain}", m.gain());
        is(tone(48_000, 2, &[(1.0, 2.0)]), 0.158); // 16 dB down
        is(tone(48_000, 2, &[(0.1, 2.0)]), 1.585); // 4 dB up
        is(tone(48_000, 2, &[(0.001, 2.0)]), 10.0); // hardly anything there, so not all the way
        is(tone(48_000, 2, &[(0.0, 2.0)]), 1.0);
        let mut m = tone(48_000, 2, &[(0.05, 5.0)]);
        m.add(&[0.8, 0.0]); // one loud click
        is(m, 0.891 / 0.8);
    }

    /// Sounds that start at a time: how high, how loud, and how many seconds until little is left.
    fn heard_booms(seconds: f64, hits: &[(f64, f64, f64, f64)]) -> Vec<f64> {
        let mut bass = Bass::new(48_000);
        for i in 0..(seconds * 48_000.0) as usize {
            let t = i as f64 / 48_000.0;
            let hit = |&(at, hz, loud, long): &(f64, f64, f64, f64)| if t < at { 0.0 } else { loud * (-(t - at) / long).exp() * ((t - at) * hz * std::f64::consts::TAU).sin() };
            bass.add(hits.iter().map(hit).sum());
        }
        bass.booms()
    }

    #[test]
    fn booms_are_found() {
        let is = |found: Vec<f64>, want: &[f64]| assert!(found.len() == want.len() && found.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.05), "{found:?}, not {want:?}");
        is(heard_booms(3.0, &[(0.0, 55.0, 0.8, 0.6)]), &[0.0]);
        is(heard_booms(4.0, &[(1.0, 50.0, 0.7, 0.7), (1.5, 50.0, 0.7, 0.7), (2.0, 50.0, 0.7, 0.7), (3.0, 50.0, 0.7, 0.7)]), &[1.0, 1.5, 2.0, 3.0]);
        is(heard_booms(3.0, &[(1.0, 55.0, 0.7, 0.6), (0.0, 900.0, 0.1, 99.0)]), &[1.0]); // with something else going on
        is(heard_booms(3.0, &[(0.5, 55.0, 0.8, 0.05), (1.0, 55.0, 0.8, 0.05), (1.5, 55.0, 0.8, 0.05)]), &[]); // drums
        is(heard_booms(3.0, &[(0.5, 440.0, 0.8, 0.6)]), &[]); // a bell
        is(heard_booms(3.0, &[(0.5, 55.0, 0.05, 0.6)]), &[]); // far away
        is(heard_booms(3.0, &[]), &[]);
        // Half of it is a rattle, and its bass goes up and down.
        is(heard_booms(6.0, &[(1.0, 50.0, 0.35, 0.8), (1.0, 57.0, 0.25, 0.8), (1.0, 700.0, 0.4, 0.5), (3.5, 50.0, 0.35, 0.8), (3.5, 57.0, 0.25, 0.8), (3.5, 700.0, 0.4, 0.5)]), &[1.0, 3.5]);
        // A deep voice, very close to the microphone: four syllables a second, each with bass and more.
        let voice: Vec<_> = (0..16).flat_map(|i| [(i as f64 * 0.25, 95.0, 0.5, 0.07), (i as f64 * 0.25, 190.0, 0.4, 0.07), (i as f64 * 0.25, 600.0, 0.3, 0.07)]).collect();
        is(heard_booms(5.0, &voice), &[]);
        is(heard_booms(0.1, &[(0.0, 55.0, 0.8, 0.6)]), &[]);
    }

    #[test]
    fn quick_repeats_are_all_found() {
        let mut seed = 3u32;
        let clip: Vec<f32> = (0..66_150)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let (t, rattle) = (i as f64 / 44_100.0, (seed >> 8) as f64 / (1 << 23) as f64 - 1.0);
                [((0.35 * (t * 50.0 * std::f64::consts::TAU).sin() + 0.2 * rattle) * (-t / 0.7).exp()) as f32; 2]
            })
            .collect();
        for gap in [0.35, 0.8] {
            let n = (gap * 44_100.0) as usize * 2;
            let mut x = vec![0f32; n * 3 + clip.len()];
            for k in 0..4 {
                clip.iter().enumerate().for_each(|(i, c)| x[k * n + i] += c);
            }
            let found = booms_in(&x);
            assert!(found.len() == 4 && found.iter().enumerate().all(|(k, t)| (t - k as f64 * gap).abs() < 0.04), "{found:?} every {gap}");
        }
    }

    #[test]
    fn silence_is_found() {
        let part = |n: usize, level: f64| vec![level; n];
        let is = |parts: &[Vec<f64>], want| assert_eq!(heard(&parts.concat()), want);
        is(&[part(50, 0.0002), part(100, 0.2), part(30, 0.0), part(10, 0.1), part(70, 0.001)], Some((50, 189))); // a pause in between stays
        is(&[part(10, 0.0), part(1, 0.5), part(10, 0.0), part(20, 0.1), part(5, 0.0)], Some((21, 40))); // one tick isn't sound
        is(&[part(20, 0.1)], Some((0, 19)));
        is(&[part(20, 0.0001)], None);
        is(&[], None);
    }

    #[test]
    fn volume() {
        let at = |n: &str| std::env::temp_dir().join(format!("synesthesia-volume-{}-{n}.wav", std::process::id()));
        std::fs::write(at("a"), test_wav(4)).unwrap();
        with_volume(&at("a"), &at("b"), 50).unwrap();
        let half = read(&at("b"), 100).unwrap();
        std::fs::write(at("a"), "RIFF").unwrap();
        let broken = read(&at("a"), 100).err().unwrap();
        ["a", "b"].iter().for_each(|n| std::fs::remove_file(at(n)).unwrap());
        assert_eq!((half.rate, half.channels, half.samples), (44_100, 2, vec![i16::MAX / 2; 4]));
        assert!(broken.contains("damaged"));
    }

    /// A sound keeps its part, its loudness and its effects in every format.
    #[test]
    fn every_format_is_made() {
        let at = |n: &str| std::env::temp_dir().join(format!("synesthesia-make-{}-{n}", std::process::id()));
        // Any sound will do as the original, so this one is a FLAC of three seconds.
        let mut out = Encoder::new(&at("from.flac"), Format::Flac, 44_100, 2).unwrap();
        (0..44_100 * 3).for_each(|i| out.add(&[((i as f64 * 0.06).sin() * 3000.0) as i16; 2]).unwrap());
        out.finish().unwrap();
        for fry in [false, true] {
            let finish = Finish { normalize: true, fry, ..Default::default() };
            for name in ["a.wav", "a.mp3", "a.m4a", "a.flac"] {
                make(&at("from.flac"), &at(name), 0.5, 2.5, finish).unwrap();
                let (made, data) = (read(&at(name), 100).unwrap(), std::fs::read(at(name)).unwrap());
                let seconds = made.samples.len() as f64 / 2.0 / 44_100.0;
                println!("{name} fry {fry}: {seconds:.3} s, {} bytes, {}, {:.2} to go", data.len(), mime(&data), gain_of_wav(&at(name)));
                assert!((1.99..2.12).contains(&seconds) && (gain_of_wav(&at(name)) - 1.0).abs() < 0.08);
                assert!(mime(&data).ends_with(match name { "a.wav" => "wav", "a.mp3" => "mpeg", "a.m4a" => "mp4", _ => "flac" }));
                with_volume(&at(name), &at("half.wav"), 50).unwrap();
                assert_eq!(read(&at("half.wav"), 100).unwrap().samples.len(), made.samples.len());
                assert!(!at(name).with_extension(format!("{}.part", &name[2..])).exists());
            }
        }
        ["from.flac", "a.wav", "a.mp3", "a.m4a", "a.flac", "half.wav"].iter().for_each(|n| std::fs::remove_file(at(n)).unwrap());
    }

    #[test]
    fn a_missing_file_is_explained() {
        assert!(measure(Path::new("nope.m4a")).err().unwrap().contains("missing"));
    }
}
