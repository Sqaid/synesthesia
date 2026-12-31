//! Ruins sounds on purpose, takes pops out of them, and changes their speed, pitch and loudness.
//! Everything here works on a whole part in memory, as interleaved samples from -1 to 1.

use std::f64::consts::{PI, SQRT_2, TAU};

struct Crush {
    /// How much bass and bite are added, in dB.
    bass: f64,
    bite: f64,
    /// How hard the sound is pushed against the ceiling.
    drive: f64,
    /// How many steps are left between silence and the ceiling, and how many samples a second.
    steps: f64,
    speed: usize,
    /// How loud that ends up. These are loud effects, but nobody's ears have to suffer for it.
    loud: f32,
}

const FRY: Crush = Crush { bass: 14.0, bite: 10.0, drive: 12.0, steps: 7.0, speed: 16_000, loud: 0.3 };
/// Fried much harder, and then what is left of it once more.
const NUKE: [Crush; 2] = [
    Crush { bass: 18.0, bite: 16.0, drive: 60.0, steps: 7.0, speed: 16_000, loud: 1.0 },
    Crush { bass: 6.0, bite: 14.0, drive: 4.0, steps: 2.0, speed: 8_000, loud: 0.5 },
];

/// Far too much bass and bite, far too loud for its own good, and crushed to a few steps.
/// `gain` is what brings the sound to a normal level first, so a quiet video gets just as crispy.
/// `amount` goes from 0, which is lightly fried, to 100, which is burnt. In the middle it is `FRY`.
pub fn deep_fry(x: &mut [f32], channels: usize, rate: u32, gain: f64, amount: u8) {
    let worse = (amount.min(100) as f64 - 50.0) / 50.0;
    let how = Crush {
        bass: FRY.bass + 6.0 * worse,
        bite: FRY.bite + 6.0 * worse,
        drive: FRY.drive * (2.0 * worse).exp2(),
        steps: (FRY.steps * (-worse).exp2()).round(),
        speed: (FRY.speed as f64 * (-worse).exp2()) as usize,
        loud: FRY.loud,
    };
    crush(x, channels, rate, gain, &how);
}

/// Deep fried until hardly anything is left of it.
pub fn nuke(x: &mut [f32], channels: usize, rate: u32, gain: f64) {
    crush(x, channels, rate, gain, &NUKE[0]);
    crush(x, channels, rate, 1.0, &NUKE[1]);
}

fn crush(x: &mut [f32], channels: usize, rate: u32, gain: f64, how: &Crush) {
    let hold = (rate as usize / how.speed).max(1);
    for c in 0..channels {
        let (mut bass, mut bite) = (Filter::shelf(rate, 120.0, how.bass), Filter::bell(rate, 3_000.0, how.bite));
        let mut held = 0.0;
        for (i, s) in x.iter_mut().skip(c).step_by(channels).enumerate() {
            let y = bite.next(bass.next(*s as f64 * gain)) * how.drive;
            if i % hold == 0 {
                held = ((y.clamp(-1.0, 1.0) * how.steps).round() / how.steps) as f32;
            }
            *s = held * how.loud;
        }
    }
}

struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    m: [f64; 2],
}

impl Filter {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b: b.map(|v| v / a[0]), a: [a[1] / a[0], a[2] / a[0]], m: [0.0; 2] }
    }

    /// Lifts everything below `frequency`.
    fn shelf(rate: u32, frequency: f64, db: f64) -> Self {
        let a = 10f64.powf(db / 40.0);
        let (sin, cos) = (TAU * frequency / rate as f64).sin_cos();
        let (up, down, slope) = (a + 1.0, a - 1.0, a.sqrt() * sin * SQRT_2);
        Self::new(
            [a * (up - down * cos + slope), 2.0 * a * (down - up * cos), a * (up - down * cos - slope)],
            [up + down * cos + slope, -2.0 * (down + up * cos), up + down * cos - slope],
        )
    }

    /// Lifts what is around `frequency`.
    fn bell(rate: u32, frequency: f64, db: f64) -> Self {
        let a = 10f64.powf(db / 40.0);
        let (sin, cos) = (TAU * frequency / rate as f64).sin_cos();
        let width = sin / 2.0;
        Self::new([1.0 + width * a, -2.0 * cos, 1.0 - width * a], [1.0 + width / a, -2.0 * cos, 1.0 - width / a])
    }

    fn next(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.m[0];
        self.m = [self.b[1] * x - self.a[0] * y + self.m[1], self.b[2] * x - self.a[1] * y];
        y
    }
}

/// Samples that are looked at together, which has to be a power of two.
const BLOCK: usize = 512;

/// What a far too small MP3 does: one channel, no highs, and only the strongest few
/// tones of every moment, with roughly the right loudness. That gives the bubbling.
/// `amount` goes from 0, which is an early internet radio, to 100, which is hardly a sound any more.
pub fn low_quality(x: &mut [f32], channels: usize, rate: u32, amount: u8) {
    let worse = (amount.min(100) as f64 - 50.0) / 50.0;
    // In the middle there are 12 tones, out of 254.
    let tones_kept = (12.0 * (-3.0 * worse).exp2()).round().max(2.0) as usize;
    let power = |x: &[f32]| (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt();
    let before = power(x);
    // In the middle there are about 8000 samples a second, which is telephone quality.
    let every = ((rate as f64 / (8_000.0 * (-worse).exp2())).round() as usize).max(1);
    let hop = BLOCK / 2;
    let mut small = vec![0f32; hop];
    small.extend(x.chunks(every * channels).map(|c| c.iter().sum::<f32>() / c.len() as f32));
    small.resize(small.len() + BLOCK, 0.0);

    let window: Vec<f64> = (0..BLOCK).map(|i| (PI * i as f64 / BLOCK as f64).sin()).collect();
    let mut out = vec![0f64; small.len()];
    for at in (0..=small.len() - BLOCK).step_by(hop) {
        let mut tones: Vec<[f64; 2]> = (0..BLOCK).map(|i| [small[at + i] as f64 * window[i], 0.0]).collect();
        fourier(&mut tones);
        let size = |t: &[f64; 2]| t[0].hypot(t[1]);
        let mut order: Vec<usize> = (2..hop).collect();
        order.sort_by(|a, b| size(&tones[*b]).total_cmp(&size(&tones[*a])));
        let mut kept = vec![[0.0; 2]; BLOCK];
        for i in order.into_iter().take(tones_kept) {
            let is = size(&tones[i]);
            if is > 1e-6 {
                let rough = is.log2().round().exp2() / is;
                let t = tones[i].map(|v| v * rough);
                // Turned around already, because the same function goes back that way.
                (kept[i], kept[BLOCK - i]) = ([t[0], -t[1]], t);
            }
        }
        fourier(&mut kept);
        for i in 0..BLOCK {
            out[at + i] += kept[i][0] / BLOCK as f64 * window[i];
        }
    }

    // Back to the old number of samples, with straight lines in between.
    for (i, frame) in x.chunks_mut(channels).enumerate() {
        let at = hop as f64 + (i as f64 - (every - 1) as f64 / 2.0) / every as f64;
        let (n, part) = (at as usize, at.fract());
        frame.fill((out[n] * (1.0 - part) + out[n + 1] * part) as f32);
    }
    let peak = x.iter().fold(0f32, |a, s| a.max(s.abs())) as f64;
    let gain = (before / power(x).max(1e-9)).min(4.0).min(0.95 / peak.max(1e-9)) as f32;
    x.iter_mut().for_each(|s| *s *= gain);
}

/// Plays a part `speed` times as fast, and `semitones` higher or lower. The two don't influence each other.
pub fn speed_and_pitch(x: Vec<f32>, channels: usize, rate: u32, speed: f64, semitones: f64) -> Vec<f32> {
    let (frames, higher) = (x.len() / channels, (semitones / 12.0).exp2());
    let wanted = ((frames as f64 / speed).round() as usize).max(1);
    // Reading faster makes a sound higher and shorter, so its length is put right first.
    let between = ((wanted as f64 * higher).round() as usize).max(1);
    let x = if between == frames { x } else { stretch(&x, channels, rate, between) };
    if between == wanted { x } else { resample(&x, channels, wanted) }
}

/// Makes a sound longer or shorter at the same pitch. It is cut into short pieces that overlap, and
/// each piece is taken from where it continues the one before it best.
fn stretch(x: &[f32], channels: usize, rate: u32, wanted: usize) -> Vec<f32> {
    let frames = x.len() / channels;
    let step = (rate as usize / 50).max(8); // 20 ms, which is half a piece
    let (piece, around) = (step * 2, step * 3 / 5);
    let ratio = frames as f64 / wanted as f64;
    let mono: Vec<f32> = x.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
    // The search is rough first, on every eighth sample, and then exact near the best place.
    const ROUGH: usize = 8;
    let small: Vec<f32> = mono.chunks(ROUGH).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let alike = |x: &[f32], a: i64, b: i64, n: usize| {
        let at = |i: i64| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0);
        let (mut both, mut size) = (0f32, 1e-9f32);
        for i in 0..n as i64 {
            let (p, q) = (at(a + i), at(b + i));
            both += p * q;
            size += q * q;
        }
        both / size.sqrt()
    };
    let best = |x: &[f32], goes_on: i64, places: std::ops::RangeInclusive<i64>, n: usize| {
        places.map(|b| (b, alike(x, goes_on, b, n))).fold((0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a }).0
    };
    let window: Vec<f32> = (0..piece).map(|i| (PI * (i as f64 + 0.5) / piece as f64).sin().powi(2) as f32).collect();
    let mut out = vec![0f32; wanted * channels];
    let mut before: Option<i64> = None;
    // The first piece starts early, because every piece fades in.
    for to in (-(step as i64)..wanted as i64).step_by(step) {
        let ideal = (to as f64 * ratio).round() as i64;
        let from = match before.map(|b| b + step as i64) {
            Some(goes_on) if to > 0 && goes_on != ideal => {
                let (reach, r) = ((around / ROUGH) as i64, ROUGH as i64);
                let near = best(&small, goes_on / r, ideal / r - reach..=ideal / r + reach, step / ROUGH) * r;
                best(&mono, goes_on, near - r..=near + r, step)
            }
            _ if to <= 0 => to, // the start stays exactly where it is
            _ => ideal,
        };
        for (i, w) in window.iter().enumerate() {
            let (o, p) = (to + i as i64, from + i as i64);
            if (0..wanted as i64).contains(&o) && (0..frames as i64).contains(&p) {
                for c in 0..channels {
                    out[o as usize * channels + c] += x[p as usize * channels + c] * w;
                }
            }
        }
        before = Some(from);
    }
    out
}

/// Reads a sound faster or slower, so it gets shorter and higher, or longer and lower.
fn resample(x: &[f32], channels: usize, wanted: usize) -> Vec<f32> {
    const PHASES: usize = 1024;
    let frames = x.len() / channels;
    let ratio = frames as f64 / wanted as f64;
    // What would be too high afterwards is left out, or it would come back as a different tone.
    let keep = (1.0 / ratio).min(1.0) * 0.95;
    let half = (12.0 / keep).ceil() as i64;
    let taps = half as usize * 2;
    let mut table = vec![0f32; PHASES * taps];
    for (phase, row) in table.chunks_exact_mut(taps).enumerate() {
        for (i, v) in row.iter_mut().enumerate() {
            let d = i as f64 - (half - 1) as f64 - phase as f64 / PHASES as f64;
            let sinc = if d.abs() < 1e-9 { 1.0 } else { (PI * d * keep).sin() / (PI * d * keep) };
            *v = (sinc * (PI * d / (2.0 * half as f64)).cos().max(0.0).powi(2)) as f32;
        }
        let sum: f32 = row.iter().sum();
        row.iter_mut().for_each(|v| *v /= sum);
    }
    let mut out = vec![0f32; wanted * channels];
    for (i, frame) in out.chunks_exact_mut(channels).enumerate() {
        let at = (i as f64 * ratio * PHASES as f64).round() as usize;
        let (whole, row) = ((at / PHASES) as i64 - half + 1, &table[at % PHASES * taps..][..taps]);
        for (j, w) in row.iter().enumerate() {
            let p = whole + j as i64;
            if (0..frames as i64).contains(&p) {
                for (c, y) in frame.iter_mut().enumerate() {
                    *y += x[p as usize * channels + c] * w;
                }
            }
        }
    }
    out
}

/// Makes everything `gain` times as loud. Peaks that would be too loud are turned down smoothly
/// instead of cut off, so it gets louder without crackling.
pub fn boost(x: &mut [f32], channels: usize, rate: u32, gain: f32) {
    const TOP: f32 = 0.97;
    let ahead = (rate as usize / 200).max(1); // 5 ms
    let back = 1.0 - (-1.0 / (0.08 * rate as f32)).exp();
    let mut now = 1f32;
    let mut turn: Vec<f32> = x
        .chunks_exact(channels)
        .map(|f| {
            let peak = f.iter().fold(0f32, |a, s| a.max(s.abs())) * gain;
            now = (now + (1.0 - now) * back).min(if peak > TOP { TOP / peak } else { 1.0 });
            now
        })
        .collect();
    // It turns down before a peak: the lowest of what comes next, and then the average of that.
    let mut low = std::collections::VecDeque::new();
    let n = turn.len();
    let mut lowest = vec![1f32; n];
    for i in (0..n).rev() {
        while low.back().is_some_and(|j: &usize| turn[*j] >= turn[i]) {
            low.pop_back();
        }
        low.push_back(i);
        while low.front().is_some_and(|j| *j >= i + ahead) {
            low.pop_front();
        }
        lowest[i] = turn[low[0]];
    }
    let mut sum = lowest.first().copied().unwrap_or(1.0) as f64 * ahead as f64;
    for i in 0..n {
        sum += lowest[i] as f64 - lowest[i.saturating_sub(ahead)] as f64;
        turn[i] = (sum / ahead as f64) as f32;
    }
    for (frame, turn) in x.chunks_exact_mut(channels).zip(turn) {
        frame.iter_mut().for_each(|s| *s *= gain * turn);
    }
}

/// Fades in and out over so many seconds, or less if the sound is shorter than both.
pub fn fade(x: &mut [f32], channels: usize, rate: u32, seconds: (f64, f64)) {
    let frames = x.len() / channels;
    let fits = (frames as f64 / rate as f64 / (seconds.0 + seconds.1).max(1e-9)).min(1.0);
    let (first, last) = (seconds.0 * fits * rate as f64, seconds.1 * fits * rate as f64);
    let rise = |i: f64, of: f64| if i < of { (PI / 2.0 * i / of).sin().powi(2) } else { 1.0 };
    for (i, frame) in x.chunks_exact_mut(channels).enumerate() {
        let gain = (rise(i as f64, first) * rise((frames - 1 - i) as f64, last)) as f32;
        frame.iter_mut().for_each(|s| *s *= gain);
    }
}

/// Splits a block into its tones (a fast Fourier transform). Doing it again to the
/// mirror image gives the block back, `BLOCK` times as large.
fn fourier(x: &mut [[f64; 2]]) {
    let n = x.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            x.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for i in 0..half {
            let (sin, cos) = (-PI * i as f64 / half as f64).sin_cos();
            for a in (i..n).step_by(half * 2) {
                let ([ar, ai], [br, bi]) = (x[a], x[a + half]);
                let (r, m) = (br * cos - bi * sin, br * sin + bi * cos);
                (x[a], x[a + half]) = ([ar + r, ai + m], [ar - r, ai - m]);
            }
        }
        half *= 2;
    }
}

/// Every sample is guessed from this many before it. Pops are what can't be guessed.
const ORDER: usize = 32;
/// Pops are shorter than this, in seconds. Anything longer belongs to the sound.
const POP: f64 = 0.005;
/// How much further off than usual the guess is at a pop. A big pop spoils the guesses around it,
/// so the first time only what is obvious is taken out, and the second time what is left.
const ODD: [f32; 2] = [10.0, 5.0];

/// Takes out clicks and pops, and fills each gap with what fits the sound around it. Returns how many there were.
pub fn remove_pops(x: &mut [f32], channels: usize, rate: u32) -> usize {
    let near = (POP * rate as f64) as usize;
    let mut at = Vec::new();
    let sides: Vec<_> = std::thread::scope(|all| {
        let sides: Vec<_> = (0..channels)
            .map(|c| {
                let mut one: Vec<f32> = x.iter().skip(c).step_by(channels).copied().collect();
                all.spawn(move || {
                    let at: Vec<usize> = ODD.iter().flat_map(|odd| repair(&mut one, rate, *odd)).collect();
                    (one, at)
                })
            })
            .collect();
        sides.into_iter().map(|s| s.join().unwrap()).collect()
    });
    for (c, (one, found)) in sides.into_iter().enumerate() {
        if !found.is_empty() {
            x.iter_mut().skip(c).step_by(channels).zip(one).for_each(|(s, y)| *s = y);
        }
        at.extend(found);
    }
    // The same pop on both sides is one pop.
    at.sort();
    at.dedup_by(|b, a| *b - *a < near);
    at.len()
}

/// Returns where the pops were.
fn repair(x: &mut [f32], rate: u32, odd: f32) -> Vec<usize> {
    let off = surprise(x);
    let part = (rate as usize * 3 / 1000).max(1);
    let worst: Vec<f32> = off.chunks(part).map(|c| c.iter().fold(0f32, |a, e| a.max(*e))).collect();
    let (reach, longest) = (rate as usize / 2000, (POP * rate as f64) as usize);
    let (mut found, mut done) = (Vec::new(), 0);
    for k in 0..worst.len() {
        // What is usual here is the third worst moment of the 25 ms on both sides. Voices have
        // a small click in every vibration and drums ring on, so theirs are usual. A pop is not.
        let mut around: Vec<f32> = (k.saturating_sub(8)..(k + 9).min(worst.len())).filter(|i| i.abs_diff(k) > 1).map(|i| worst[i]).collect();
        if around.len() < 4 {
            continue;
        }
        around.sort_by(|a, b| b.total_cmp(a));
        let usual = around[2];
        let next_to = |i: Option<usize>| i.and_then(|i| worst.get(i)).copied().unwrap_or(0.0);
        if worst[k] < (usual * odd).max(0.003) || worst[k] < next_to(k.checked_sub(1)).max(next_to(Some(k + 1))) {
            continue;
        }
        let peak = (k * part..off.len()).find(|i| off[*i] == worst[k]).unwrap_or(k * part);
        let limit = (usual * 1.5).max(worst[k] * 0.05);
        let (mut a, mut b) = (peak, peak);
        while let Some(i) = (a.saturating_sub(reach)..a).find(|i| off[*i] > limit).filter(|_| peak - a <= longest) {
            a = i;
        }
        while let Some(i) = (b + 1..(b + 1 + reach).min(off.len())).rfind(|i| off[*i] > limit).filter(|_| b - peak <= longest) {
            b = i;
        }
        if b - a > longest || a < done {
            continue;
        }
        // The guesses after a pop are off as well, because they are made from it. Guessing
        // backwards, from the samples after it, tells where it really ends.
        let how = predictor(&x[a.saturating_sub(1024)..(b + 1024).min(x.len())]);
        let back = |i: usize| (0..=ORDER.min(x.len() - 1 - i)).map(|k| how[k] * x[i + k] as f64).sum::<f64>().abs() as f32;
        b = (a..=b).rfind(|i| back(*i) > limit).unwrap_or(b);
        (a, b) = (a.saturating_sub(3), (b + 4).min(x.len()));
        fill(x, a, b);
        done = b;
        found.push(a);
    }
    found
}

/// How far off the guess is for every sample.
fn surprise(x: &[f32]) -> Vec<f32> {
    const HOP: usize = 1024;
    let mut off = Vec::with_capacity(x.len());
    for at in (0..x.len()).step_by(HOP) {
        let how = predictor(&x[at.saturating_sub(HOP / 2)..(at + HOP * 3 / 2).min(x.len())]);
        off.extend((at..(at + HOP).min(x.len())).map(|i| (0..=ORDER.min(i)).map(|k| how[k] * x[i - k] as f64).sum::<f64>().abs() as f32));
    }
    off
}

/// The filter that leaves only what can't be guessed from the samples before (linear prediction).
fn predictor(x: &[f32]) -> [f64; ORDER + 1] {
    let n = x.len();
    let y: Vec<f64> = x.iter().enumerate().map(|(i, s)| *s as f64 * (PI * (i as f64 + 0.5) / n as f64).sin().powi(2)).collect();
    let mut like = [0.0; ORDER + 1];
    for (lag, l) in like.iter_mut().enumerate().take(n) {
        *l = y[lag..].iter().zip(&y).map(|(a, b)| a * b).sum();
    }
    let mut a = [0.0; ORDER + 1];
    a[0] = 1.0;
    let mut left = like[0] * (1.0 + 1e-7) + 1e-12;
    for i in 1..=ORDER {
        let k = -(0..i).map(|j| a[j] * like[i - j]).sum::<f64>() / left;
        let old = a;
        for j in 1..=i {
            a[j] = old[j] + k * old[i - j];
        }
        left *= 1.0 - k * k;
    }
    a
}

/// Replaces the samples from `a` to `b` by those that can be guessed best from both sides (least squares).
fn fill(x: &mut [f32], a: usize, b: usize) {
    let n = b - a;
    let (from, to) = (if a > 0 { x[a - 1] } else { 0.0 }, x.get(b).copied().unwrap_or(0.0));
    for i in 0..n {
        x[a + i] = from + (to - from) * (i + 1) as f32 / (n + 1) as f32;
    }
    let how = predictor(&x[a.saturating_sub(1024)..(b + 1024).min(x.len())]);
    let like: Vec<f64> = (0..=ORDER).map(|l| (0..=ORDER - l).map(|k| how[k] * how[k + l]).sum()).collect();
    let mut y: Vec<f64> = (a..b)
        .map(|i| {
            let known = (i.saturating_sub(ORDER)..(i + ORDER + 1).min(x.len())).filter(|t| !(a..b).contains(t));
            -known.map(|t| like[t.abs_diff(i)] * x[t] as f64).sum::<f64>()
        })
        .collect();
    // Cholesky, where only the ORDER places before each row's end aren't zero: l[i][d] is row i, column i - d.
    let mut l = vec![[0.0f64; ORDER + 1]; n];
    for i in 0..n {
        for d in (0..=ORDER.min(i)).rev() {
            let j = i - d;
            let rest = like[d] - (i.saturating_sub(ORDER)..j).map(|k| l[i][i - k] * l[j][j - k]).sum::<f64>();
            l[i][d] = if d == 0 { rest.max(1e-12).sqrt() } else { rest / l[j][0] };
        }
    }
    for i in 0..n {
        y[i] = (y[i] - (1..=ORDER.min(i)).map(|d| l[i][d] * y[i - d]).sum::<f64>()) / l[i][0];
    }
    for i in (0..n).rev() {
        y[i] = (y[i] - (1..=ORDER.min(n - 1 - i)).map(|d| l[i + d][d] * y[i + d]).sum::<f64>()) / l[i][0];
    }
    if y.iter().all(|v| v.abs() <= 1.0) {
        x[a..b].iter_mut().zip(y).for_each(|(s, v)| *s = v as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A tone on both sides.
    fn tone(frequency: f64, peak: f64, frames: usize) -> Vec<f32> {
        (0..frames).flat_map(|i| [(peak * (TAU * frequency * i as f64 / RATE as f64).sin()) as f32; 2]).collect()
    }
    fn power(x: &[f32]) -> f64 {
        (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn there_and_back() {
        let x: Vec<f64> = (0..BLOCK).map(|i| ((i * 37 % 101) as f64 / 50.0) - 1.0).collect();
        let mut y: Vec<_> = x.iter().map(|v| [*v, 0.0]).collect();
        fourier(&mut y);
        y.iter_mut().for_each(|t| t[1] = -t[1]);
        fourier(&mut y);
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b[0] / BLOCK as f64).abs() < 1e-9));
    }

    #[test]
    fn fried_is_flat_and_crushed() {
        let mut x = tone(200.0, 0.1, 48_000);
        deep_fry(&mut x, 2, RATE, 1.5, 50);
        let peak = x.iter().fold(0f32, |a, s| a.max(s.abs()));
        assert_eq!((x.len(), peak), (96_000, FRY.loud));
        assert!(power(&x) / peak as f64 > 0.85, "nearly a square wave, where a tone has 0.71");
        let mut steps: Vec<_> = x.iter().map(|s| (s / FRY.loud * 7.0).round() as i32).collect();
        assert!(x.iter().zip(&steps).all(|(s, n)| (s - *n as f32 / 7.0 * FRY.loud).abs() < 1e-6));
        steps.sort();
        steps.dedup();
        assert!(steps.len() <= 15);

        let mut silence = vec![0.0; 1000];
        deep_fry(&mut silence, 2, RATE, 1.0, 100);
        assert!(silence.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn nuked_is_much_worse_than_fried() {
        // How much of the original tone is left, from 0 to 1.
        let clean: Vec<f32> = tone(200.0, 0.1, 48_000).iter().zip(tone(1_370.0, 0.05, 48_000)).map(|(a, b)| a + b).collect();
        let alike = |x: &[f32]| (x.iter().zip(&clean).map(|(a, b)| (a * b) as f64).sum::<f64>() / x.len() as f64 / power(x) / power(&clean)).abs();
        let (mut fried, mut nuked) = (clean.clone(), clean.clone());
        deep_fry(&mut fried, 2, RATE, 1.5, 50);
        nuke(&mut nuked, 2, RATE, 1.5);
        assert!(alike(&nuked) < alike(&fried) * 0.8, "{} {}", alike(&nuked), alike(&fried));
        assert!(power(&nuked) > power(&fried) && nuked.iter().all(|s| s.abs() <= NUKE[1].loud));
        let mut silence = vec![0.0; 1000];
        nuke(&mut silence, 2, RATE, 1.0);
        assert!(silence.iter().all(|s| *s == 0.0));
    }

    /// Something like a voice: a click for every vibration, that rings in a few places, and some breath.
    fn voice(frames: usize) -> Vec<f32> {
        let mut seed = 7u32;
        let (mut y1, mut y2, mut z1, mut z2) = (0f64, 0f64, 0f64, 0f64);
        (0..frames)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let breath = ((seed >> 8) as f64 / (1 << 23) as f64 - 1.0) * 0.004;
                let x = if i % 400 == 0 { 0.2 } else { 0.0 } + breath;
                let y = x + 1.96 * y1 - 0.97 * y2;
                (y2, y1) = (y1, y);
                let z = y * 0.05 + 1.7 * z1 - 0.95 * z2;
                (z2, z1) = (z1, z);
                (z * 0.25) as f32
            })
            .flat_map(|s| [s; 2])
            .collect()
    }

    #[test]
    fn pops_are_taken_out() {
        let clean = voice(96_000);
        assert!(clean.iter().fold(0f32, |a, s| a.max(s.abs())) < 1.0);
        let mut x = clean.clone();
        assert_eq!(remove_pops(&mut x, 2, RATE), 0, "a voice has none");
        assert_eq!(x, clean);
        let at: Vec<usize> = (1..19).map(|i| i * 5_003).collect();
        for (n, i) in at.iter().enumerate() {
            for j in 0..5 + n * 3 {
                let pop = 0.7 * (1.0 - j as f32 / (5 + n * 3) as f32) * if j % 4 < 2 { 1.0 } else { -1.0 };
                (0..2).for_each(|c| x[(i + j) * 2 + c] += pop);
            }
        }
        let wrong = |x: &[f32]| power(&x.iter().zip(&clean).map(|(a, b)| a - b).collect::<Vec<_>>());
        let before = wrong(&x);
        let found = remove_pops(&mut x, 2, RATE);
        // Beside a big pop it may smooth a vibration of the voice as well.
        assert!((18..=22).contains(&found), "{found}");
        assert!(wrong(&x) < before * 0.15, "{} of {before}", wrong(&x));
    }

    #[test]
    fn a_pop_in_silence_and_at_the_edge() {
        let mut x = vec![0f32; 20_000];
        for i in [0, 5_000, 9_999] {
            x[i * 2] = 0.8;
        }
        assert_eq!(remove_pops(&mut x, 2, RATE), 3);
        assert!(x.iter().all(|s| s.abs() < 0.01));
        for short in [0, 2, 200] {
            remove_pops(&mut vec![0.1; short], 2, 44_100);
        }
    }

    /// How many times a second it goes up through the middle, on the first channel and away from the ends.
    fn pitch_of(x: &[f32]) -> f64 {
        let one: Vec<f32> = x.iter().step_by(2).copied().collect();
        let part = &one[one.len() / 4..one.len() * 3 / 4];
        part.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64 / (part.len() as f64 / RATE as f64)
    }

    #[test]
    fn speed_and_pitch_are_separate() {
        let clean = tone(440.0, 0.3, 96_000);
        for (speed, semitones) in [(0.5, 0.0), (2.0, 0.0), (1.0, 12.0), (1.0, -12.0), (0.5, 12.0), (2.0, -12.0), (1.25, 5.0), (0.8, -4.0), (2.0, 12.0)] {
            let y = speed_and_pitch(clean.clone(), 2, RATE, speed, semitones);
            assert_eq!(y.len() / 2, (96_000.0 / speed) as usize, "{speed} {semitones}");
            let (is, wanted) = (pitch_of(&y), 440.0 * (semitones / 12.0f64).exp2());
            println!("speed {speed} pitch {semitones}: {is:.1} Hz of {wanted:.1}, {:.2} as loud", power(&y) / power(&clean));
            assert!((is / wanted - 1.0).abs() < 0.02, "{speed} {semitones}: {is} instead of {wanted}");
            assert!((power(&y) / power(&clean) - 1.0).abs() < 0.08, "{speed} {semitones}");
        }
        for short in [2, 20, 2000] {
            for (speed, semitones) in [(0.5, 12.0), (2.0, -12.0), (1.1, 0.0)] {
                assert!(speed_and_pitch(vec![0.1; short], 2, 44_100, speed, semitones).len() >= 2);
            }
        }
    }

    #[test]
    fn nothing_too_high_comes_back_lower() {
        // An octave up, 15 kHz can't be heard or stored any more, so hardly anything may be left.
        let clean = tone(15_000.0, 0.3, 48_000);
        let y = resample(&clean, 2, 24_000);
        assert!(power(&y) < power(&clean) / 100.0, "{}", power(&y) / power(&clean));
    }

    #[test]
    fn boosted_without_crackling() {
        // A quiet tone gets exactly that much louder, and a loud one reaches the top but never goes over it.
        let mut quiet = tone(440.0, 0.05, 48_000);
        let clean = quiet.clone();
        boost(&mut quiet, 2, RATE, 4.0);
        assert!(quiet.iter().zip(&clean).all(|(a, b)| (a - b * 4.0).abs() < 1e-5));
        let mut loud: Vec<f32> = tone(440.0, 0.1, 24_000);
        loud.extend(tone(440.0, 0.8, 24_000));
        boost(&mut loud, 2, RATE, 8.0);
        let peak = loud.iter().fold(0f32, |a, s| a.max(s.abs()));
        assert!((0.9..=0.971).contains(&peak), "{peak}");
        // Still a tone: no step between two samples is bigger than this tone can make.
        let step = loud.chunks(2).zip(loud.chunks(2).skip(1)).map(|(a, b)| (a[0] - b[0]).abs()).fold(0f32, f32::max);
        assert!(step < 0.97 * 440.0 * 6.3 / RATE as f32 * 1.25, "{step}");
        for short in [0, 2, 200] {
            boost(&mut vec![0.5; short], 2, 44_100, 8.0);
        }
    }

    #[test]
    fn fades() {
        let mut x = vec![1f32; 48_000 * 2 * 4];
        fade(&mut x, 2, RATE, (1.0, 2.0));
        let at = |s: f64| x[(s * RATE as f64) as usize * 2];
        assert!(at(0.0) == 0.0 && (at(0.5) - 0.5).abs() < 0.01 && at(1.5) == 1.0 && (at(3.0) - 0.5).abs() < 0.01 && at(3.999) < 0.01);
        // Longer than the sound: both get smaller, and meet.
        let mut x = vec![1f32; 48_000 * 2];
        fade(&mut x, 2, RATE, (5.0, 5.0));
        assert!((x[48_000] - 1.0).abs() < 0.01 && x[0] == 0.0);
        fade(&mut [], 2, RATE, (1.0, 1.0));
    }

    #[test]
    fn low_quality_keeps_time_and_loudness() {
        let clean = tone(440.0, 0.3, 48_123);
        let mut x = clean.clone();
        low_quality(&mut x, 2, RATE, 50);
        assert_eq!(x.len(), clean.len());
        assert!((power(&x) / power(&clean) - 1.0).abs() < 0.05);
        // It lines up with the original, so trimming still fits.
        let alike = x.iter().zip(&clean).map(|(a, b)| (a * b) as f64).sum::<f64>() / x.len() as f64 / power(&x) / power(&clean);
        assert!(alike > 0.95, "{alike}");
    }

    #[test]
    fn low_quality_throws_most_away() {
        let mut seed = 1u32;
        let mut noise = |_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
        };
        let clean: Vec<f32> = (0..96_000).map(&mut noise).map(|v| v * 0.3).collect();
        let mut x = clean.clone();
        low_quality(&mut x, 2, RATE, 50);
        assert!(x.chunks(2).all(|f| f[0] == f[1]), "one channel");
        // No highs: neighbouring samples hardly differ any more.
        let rough = |x: &[f32]| x.chunks(2).zip(x.chunks(2).skip(1)).map(|(a, b)| (a[0] - b[0]).powi(2) as f64).sum::<f64>().sqrt() / (x.len() as f64).sqrt() / power(x);
        assert!(rough(&x) < rough(&clean) / 3.0, "{} {}", rough(&x), rough(&clean));
        for short in [0, 2, 200] {
            for amount in [0, 50, 100, 255] {
                low_quality(&mut vec![0.1; short], 2, 44_100, amount);
            }
        }
    }

    #[test]
    fn fried_more_with_the_amount() {
        let clean = voice(96_000);
        let same = |ruin: &dyn Fn(&mut [f32])| {
            let mut x = clean.clone();
            ruin(&mut x);
            assert!(x.iter().all(|s| s.abs() <= NUKE[1].loud));
            x.iter().zip(&clean).map(|(a, b)| (a * b) as f64).sum::<f64>() / x.len() as f64 / power(&x) / power(&clean)
        };
        let all = [0, 25, 50, 75, 100].map(|amount| same(&|x| deep_fry(x, 1, RATE, 3.0, amount)));
        let nuked = same(&|x| nuke(x, 1, RATE, 3.0));
        println!("fried {all:.3?} nuked {nuked:.3}");
        assert!(all.windows(2).all(|w| w[0] > w[1]) && nuked < all[4], "{all:?} {nuked}");
    }

    #[test]
    fn low_quality_gets_worse_with_the_amount() {
        // A voice-like sound with many tones, and how much of it is still the same afterwards.
        let clean = voice(96_000);
        let same = |amount| {
            let mut x = clean.clone();
            low_quality(&mut x, 1, RATE, amount);
            assert_eq!(x.len(), clean.len());
            let n = x.len() as f64;
            assert!((power(&x) / power(&clean) - 1.0).abs() < 0.3, "about as loud at {amount}");
            x.iter().zip(&clean).map(|(a, b)| (a * b) as f64).sum::<f64>() / n / power(&x) / power(&clean)
        };
        let all = [0, 25, 50, 75, 100].map(same);
        println!("{all:.3?}");
        assert!(all.windows(2).all(|w| w[0] > w[1]), "{all:?}");
    }
}
