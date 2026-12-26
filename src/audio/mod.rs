//! Sound output: 48 kHz stereo in 20 ms frames. (Shared with RingLink, which also
//! records; the microphone half is unused here.)
#![allow(dead_code)]

pub const RATE: usize = 48000;
/// samples per 20 ms
pub const FRAME: usize = 960;

/// An output the user can pick. An empty id means the system default.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}

pub trait MicSource: Send {
    fn read(&mut self, frame: &mut [i16]) -> Result<(), String>;
}

pub trait SpeakerSink: Send {
    /// Takes one interleaved stereo frame; blocks to pace playback.
    fn write(&mut self, stereo: &[i16]) -> Result<(), String>;
}

/// Discards audio (tests, and `PITCHIEF_NO_AUDIO=1`).
pub struct NullSpeaker;

impl SpeakerSink for NullSpeaker {
    fn write(&mut self, _: &[i16]) -> Result<(), String> {
        std::thread::sleep(std::time::Duration::from_millis(20));
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{list_speakers, open_speaker};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{list_speakers, open_speaker};

#[cfg(not(any(target_os = "linux", windows)))]
pub fn open_speaker(_: &str) -> Result<(Box<dyn SpeakerSink>, String), String> {
    Err("no sound output on this system".into())
}
#[cfg(not(any(target_os = "linux", windows)))]
pub fn list_speakers() -> Vec<AudioDevice> {
    vec![]
}
