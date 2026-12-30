//! Writes MP3, M4A and FLAC with the encoders that come with Windows. They are looked up
//! when they are needed, because Windows N doesn't have them and Synesthesia should start there too.

use serde::{Deserialize, Serialize};
use std::{ffi::c_void, path::Path, ptr::null_mut, sync::OnceLock};
use windows::{
    core::{s, w, Interface, Result as Reply, GUID, HRESULT, HSTRING, PCSTR, PCWSTR},
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::{CoInitializeEx, COINIT_MULTITHREADED},
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        },
    },
};

/// What a sound is saved as. A Stream Deck plays all of these.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Wav,
    Mp3,
    M4a,
    Flac,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Flac => "flac",
        }
    }

    pub fn of(file: &Path) -> Self {
        let extension = file.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        [Self::Mp3, Self::M4a, Self::Flac].into_iter().find(|f| f.extension() == extension).unwrap_or_default()
    }
}

/// 192 kbit/s. YouTube's sound has 128, so more would only make the file bigger.
const MOST: u32 = 24_000;

type Out = *mut *mut c_void;

struct Media {
    attributes: unsafe extern "system" fn(Out, u32) -> HRESULT,
    kind: unsafe extern "system" fn(Out) -> HRESULT,
    sample: unsafe extern "system" fn(Out) -> HRESULT,
    buffer: unsafe extern "system" fn(u32, Out) -> HRESULT,
    writer: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, Out) -> HRESULT,
    kinds: unsafe extern "system" fn(*const GUID, u32, *mut c_void, Out) -> HRESULT,
}

/// The media functions of Windows, or nothing on a Windows without them.
fn media() -> Option<&'static Media> {
    static FOUND: OnceLock<Option<Media>> = OnceLock::new();
    unsafe fn find<T>(library: PCWSTR, name: PCSTR) -> Option<T> {
        let function = GetProcAddress(LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name)?;
        Some(std::mem::transmute_copy(&function))
    }
    FOUND
        .get_or_init(|| unsafe {
            let (platform, writing, all) = (w!("mfplat.dll"), w!("mfreadwrite.dll"), w!("mf.dll"));
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = find(platform, s!("MFStartup"))?;
            let media = Media {
                attributes: find(platform, s!("MFCreateAttributes"))?,
                kind: find(platform, s!("MFCreateMediaType"))?,
                sample: find(platform, s!("MFCreateSample"))?,
                buffer: find(platform, s!("MFCreateMemoryBuffer"))?,
                writer: find(writing, s!("MFCreateSinkWriterFromURL"))?,
                kinds: find(all, s!("MFTranscodeGetAudioOutputAvailableTypes"))?,
            };
            start(MF_VERSION, MFSTARTUP_LITE).is_ok().then_some(media)
        })
        .as_ref()
}

/// Takes what one of the functions above has made.
unsafe fn made<T: Interface>(make: impl FnOnce(Out) -> HRESULT) -> Reply<T> {
    let mut it = null_mut();
    make(&mut it).ok()?;
    Ok(T::from_raw(it))
}

/// A file that is being written.
pub struct Encoder {
    media: &'static Media,
    writer: IMFSinkWriter,
    stream: u32,
    rate: u32,
    channels: u32,
    waiting: Vec<i16>,
    frames: u64,
}

impl Encoder {
    pub fn new(to: &Path, format: Format, rate: u32, channels: usize) -> Result<Self, String> {
        let name = format.extension().to_uppercase();
        let media = media().ok_or_else(|| format!("This Windows can't make {name} files. Choose WAV, or install the Media Feature Pack in Windows Settings."))?;
        Self::open(media, to, format, rate, channels as u32).map_err(|e| format!("The sound can't be saved as {name}. Choose WAV instead. ({})", e.message()))
    }

    fn open(media: &'static Media, to: &Path, format: Format, rate: u32, channels: u32) -> Reply<Self> {
        let (subtype, container) = match format {
            Format::M4a => (MFAudioFormat_AAC, MFTranscodeContainerType_MPEG4),
            Format::Flac => (MFAudioFormat_FLAC, MFTranscodeContainerType_FLAC),
            _ => (MFAudioFormat_MP3, MFTranscodeContainerType_MP3),
        };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let output = best(media, &subtype, rate, channels, format == Format::Flac)?;
            // The file has another name until it is complete, so the name doesn't say what it is.
            let how: IMFAttributes = made(|it| (media.attributes)(it, 1))?;
            how.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &container)?;
            let path = HSTRING::from(to);
            let writer: IMFSinkWriter = made(|it| (media.writer)(PCWSTR(path.as_ptr()), null_mut(), how.as_raw(), it))?;
            let stream = writer.AddStream(&output)?;

            let input: IMFMediaType = made(|it| (media.kind)(it))?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            for (what, value) in [
                (MF_MT_AUDIO_BITS_PER_SAMPLE, 16),
                (MF_MT_AUDIO_SAMPLES_PER_SECOND, rate),
                (MF_MT_AUDIO_NUM_CHANNELS, channels),
                (MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2),
                (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * 2),
            ] {
                input.SetUINT32(&what, value)?;
            }
            writer.SetInputMediaType(stream, &input, None)?;
            writer.BeginWriting()?;
            Ok(Self { media, writer, stream, rate, channels, waiting: Vec::new(), frames: 0 })
        }
    }

    /// Takes one frame or more.
    pub fn add(&mut self, samples: &[i16]) -> Result<(), String> {
        self.waiting.extend_from_slice(samples);
        // About half a second at a time.
        if self.waiting.len() >= (self.rate * self.channels / 2) as usize {
            self.pass_on()?;
        }
        Ok(())
    }

    fn pass_on(&mut self) -> Result<(), String> {
        let (frames, bytes) = (self.waiting.len() as u64 / self.channels as u64, self.waiting.len() * 2);
        if frames == 0 {
            return Ok(());
        }
        // Windows counts in steps of 100 nanoseconds.
        let time = |frames: u64| (frames * 10_000_000 / self.rate as u64) as i64;
        let work = || unsafe {
            let buffer: IMFMediaBuffer = made(|it| (self.media.buffer)(bytes as u32, it))?;
            let mut to = null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(self.waiting.as_ptr().cast::<u8>(), to, bytes);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes as u32)?;
            let sample: IMFSample = made(|it| (self.media.sample)(it))?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time(self.frames))?;
            sample.SetSampleDuration(time(self.frames + frames) - time(self.frames))?;
            self.writer.WriteSample(self.stream, &sample)
        };
        work().map_err(full)?;
        self.frames += frames;
        self.waiting.clear();
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.pass_on()?;
        unsafe { self.writer.Finalize() }.map_err(full)
    }
}

fn full(e: windows::core::Error) -> String {
    format!("The sound can't be saved: {}", e.message())
}

/// The best of what an encoder offers for this kind of sound, up to `MOST`.
unsafe fn best(media: &Media, subtype: &GUID, rate: u32, channels: u32, lossless: bool) -> Reply<IMFMediaType> {
    let all: IMFCollection = made(|it| (media.kinds)(subtype, MFT_ENUM_FLAG_ALL.0 as u32, null_mut(), it))?;
    let mut best: Option<(u32, IMFMediaType)> = None;
    for i in 0..all.GetElementCount()? {
        let kind: IMFMediaType = all.GetElement(i)?.cast()?;
        let is = |what: &GUID, value: u32| kind.GetUINT32(what).is_ok_and(|x| x == value);
        let absent_or = |what: &GUID, value: u32| kind.GetUINT32(what).map_or(true, |x| x == value);
        let size = kind.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(0);
        let fits = is(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)
            && is(&MF_MT_AUDIO_NUM_CHANNELS, channels)
            // An M4A takes plain AAC, without headers of its own.
            && absent_or(&MF_MT_AAC_PAYLOAD_TYPE, 0)
            && if lossless { absent_or(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16) } else { size <= MOST };
        if fits && best.as_ref().is_none_or(|b| size > b.0) {
            best = Some((size, kind));
        }
    }
    best.map(|b| b.1).ok_or_else(|| MF_E_INVALIDMEDIATYPE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(Format::of(Path::new(r"C:\a.b\c.MP3")), Format::Mp3);
        assert_eq!(Format::of(Path::new("c")), Format::Wav);
        assert_eq!(serde_json::to_string(&Format::M4a).unwrap(), "\"m4a\"");
    }

    /// Every format is written and read back: same length, same loudness, right channel.
    #[test]
    fn what_is_written_can_be_read() {
        for format in [Format::Mp3, Format::M4a, Format::Flac] {
            for (rate, channels) in [(44_100, 2), (48_000, 2), (44_100, 1)] {
                let file = std::env::temp_dir().join(format!("synesthesia-encode-{}-{rate}-{channels}.{}", std::process::id(), format.extension()));
                let mut out = Encoder::new(&file, format, rate, channels).unwrap();
                for i in 0..rate * 5 {
                    let x = ((i as f64 / rate as f64 * 440.0 * std::f64::consts::TAU).sin() * 16_000.0) as i16;
                    out.add(&[x, 0][..channels]).unwrap();
                }
                out.finish().unwrap();
                let size = std::fs::metadata(&file).unwrap().len();
                let back = crate::audio::read(&file, 100).unwrap();
                std::fs::remove_file(&file).unwrap();
                let seconds = back.samples.len() as f64 / channels as f64 / rate as f64;
                let level = |c: usize| (back.samples.iter().skip(c).step_by(channels).map(|x| (*x as f64).powi(2)).sum::<f64>() / (rate * 5) as f64).sqrt();
                println!("{format:?} {rate} {channels}: {size} bytes, {seconds:.3} s, level {:.0}", level(0));
                assert_eq!((back.rate, back.channels as usize), (rate, channels));
                // What Discord's soundboard takes at most: 512 KB and 5.2 seconds.
                assert!((4.99..5.2).contains(&seconds) && (format != Format::Mp3 || size < 512_000));
                assert!((level(0) / 11_313.0 - 1.0).abs() < 0.03, "{}", level(0));
                assert!(channels == 1 || level(1) < 200.0, "the other side is silent");
            }
        }
    }

    #[test]
    fn what_windows_cannot_do_is_explained() {
        let file = std::env::temp_dir().join(format!("synesthesia-encode-{}-odd.mp3", std::process::id()));
        let error = Encoder::new(&file, Format::Mp3, 12_345, 2).err().unwrap();
        assert!(error.contains("MP3") && error.contains("WAV"), "{error}");
        assert!(!file.exists());
    }
}
