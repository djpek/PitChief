//! The CrewChief voice pack on disk: Sounds/voice/<category>/<phrase>/*.wav and Sounds/fx/*.wav.
//!
//! PitChief doesn't ship any recordings. It plays the pack CrewChief already downloaded.

use rand::seq::SliceRandom;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const RATE: u32 = 48_000;

#[derive(Default)]
pub struct SoundPack {
    pub root: PathBuf,
    /// "fuel/four_laps_fuel" -> its recordings
    phrases: HashMap<String, Vec<PathBuf>>,
    cache: HashMap<PathBuf, std::sync::Arc<Vec<i16>>>,
    cache_samples: usize,
    last_pick: HashMap<String, PathBuf>,
}

/// Places a CrewChief sound pack is usually found.
pub fn find_packs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut add = |p: PathBuf| {
        if p.join("voice").is_dir() && !out.contains(&p) {
            out.push(p);
        }
    };
    if let Some(d) = dirs::data_local_dir() {
        add(d.join("CrewChiefV4").join("sounds"));
        add(d.join("CrewChiefV4").join("Sounds"));
    }
    if let Some(home) = dirs::home_dir() {
        // linux-simracing-utils keeps CrewChief in its own Wine prefix
        for base in [home.join("linux-simracing-utils").join("pfx"), home.join(".wine")] {
            if let Ok(users) = std::fs::read_dir(base.join("drive_c").join("users")) {
                for u in users.filter_map(|e| e.ok()) {
                    for s in ["Sounds", "sounds"] {
                        add(u.path().join("AppData").join("Local").join("CrewChiefV4").join(s));
                    }
                }
            }
        }
    }
    out
}

impl SoundPack {
    /// Indexes the pack (names only; recordings are loaded when first played).
    pub fn open(root: &Path, allow_sweary: bool) -> Result<SoundPack, String> {
        let voice = root.join("voice");
        if !voice.is_dir() {
            return Err(format!("no voice folder in {}", root.display()));
        }
        let mut phrases: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let dirs = |p: &Path| -> Vec<PathBuf> { std::fs::read_dir(p).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default() };
        for cat in dirs(&voice) {
            let Some(cname) = cat.file_name().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            for ph in dirs(&cat) {
                let Some(pname) = ph.file_name().and_then(|s| s.to_str()) else { continue };
                let mut wavs = wav_files(&ph, allow_sweary);
                wavs.sort();
                if !wavs.is_empty() {
                    phrases.insert(format!("{cname}/{pname}"), wavs);
                }
            }
        }
        // recorded surnames, for answers about other drivers ("driver_names/smith")
        for d in ["driver_names", "Driver_names"] {
            for w in wav_files(&root.join(d), true) {
                if let Some(stem) = w.file_stem().and_then(|s| s.to_str()) {
                    phrases.entry(format!("driver_names/{}", stem.to_lowercase())).or_default().push(w);
                }
            }
        }
        for w in wav_files(&root.join("fx"), true) {
            if let Some(stem) = w.file_stem().and_then(|s| s.to_str()) {
                phrases.insert(format!("fx/{stem}"), vec![w]);
            }
        }
        if phrases.is_empty() {
            return Err(format!("no recordings found in {}", root.display()));
        }
        Ok(SoundPack { root: root.to_path_buf(), phrases, ..Default::default() })
    }

    pub fn has(&self, key: &str) -> bool {
        self.phrases.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.phrases.len()
    }

    pub fn is_empty(&self) -> bool {
        self.phrases.is_empty()
    }

    /// One recording of the phrase (a different one from last time when there's a
    /// choice), as 48 kHz mono samples.
    pub fn samples(&mut self, key: &str) -> Option<std::sync::Arc<Vec<i16>>> {
        let files = self.phrases.get(key)?;
        let last = self.last_pick.get(key);
        let choices: Vec<&PathBuf> = if files.len() > 1 { files.iter().filter(|f| Some(*f) != last).collect() } else { files.iter().collect() };
        let pick = (*choices.choose(&mut rand::thread_rng())?).clone();
        self.last_pick.insert(key.to_string(), pick.clone());
        if let Some(s) = self.cache.get(&pick) {
            return Some(s.clone());
        }
        let s = std::sync::Arc::new(load_wav(&pick)?);
        // keep up to about 60 s of decoded audio around
        if self.cache_samples > RATE as usize * 60 {
            self.cache.clear();
            self.cache_samples = 0;
        }
        self.cache_samples += s.len();
        self.cache.insert(pick, s.clone());
        Some(s)
    }
}

fn wav_files(dir: &Path, allow_sweary: bool) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("wav")).unwrap_or(false))
                .filter(|p| allow_sweary || !p.file_name().and_then(|n| n.to_str()).map(|n| n.to_lowercase().contains("sweary")).unwrap_or(false))
                .collect()
        })
        .unwrap_or_default()
}

/// Reads any PCM or float WAV and converts it to 48 kHz mono.
pub fn load_wav(p: &Path) -> Option<Vec<i16>> {
    let mut rd = hound::WavReader::open(p).ok()?;
    let spec = rd.spec();
    let ch = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => rd.samples::<f32>().filter_map(|s| s.ok()).collect(),
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample.clamp(8, 32) - 1)) as f32;
            rd.samples::<i32>().filter_map(|s| s.ok()).map(|s| s as f32 / scale).collect()
        }
    };
    let mono: Vec<f32> = raw.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    if mono.is_empty() || spec.sample_rate == 0 {
        return None;
    }
    let step = spec.sample_rate as f64 / RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let x = i as f64 * step;
        let k = x as usize;
        let t = (x - k as f64) as f32;
        let a = mono[k];
        let b = *mono.get(k + 1).unwrap_or(&a);
        out.push(((a + (b - a) * t).clamp(-1.0, 1.0) * 32767.0) as i16);
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod testpack {
    use super::*;

    /// Writes a tiny pack with these phrases (each a short tone) into a temp folder.
    pub fn make(phrases: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("pitchief-pack-{}-{}", std::process::id(), rand::random::<u32>()));
        for (i, key) in phrases.iter().enumerate() {
            let (dir, file) = match key.strip_prefix("fx/") {
                Some(name) => (root.join("fx"), format!("{name}.wav")),
                None => (root.join("voice").join(key), "1.wav".to_string()),
            };
            std::fs::create_dir_all(&dir).unwrap();
            let spec = hound::WavSpec { channels: 1, sample_rate: 22050, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
            let mut w = hound::WavWriter::create(dir.join(file), spec).unwrap();
            for k in 0..2205 {
                w.write_sample((6000.0 * (k as f32 * (0.05 + 0.01 * i as f32)).sin()) as i16).unwrap();
            }
            w.finalize().unwrap();
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_and_resamples() {
        let root = testpack::make(&["spotter/car_left", "numbers/1_43", "fx/start_bleep"]);
        std::fs::write(root.join("voice/spotter/car_left/sweary_2.wav"), std::fs::read(root.join("voice/spotter/car_left/1.wav")).unwrap()).unwrap();
        std::fs::write(root.join("voice/spotter/car_left/subtitles.csv"), "x").unwrap();
        let mut p = SoundPack::open(&root, false).unwrap();
        assert_eq!(p.len(), 3);
        assert!(p.has("spotter/car_left") && p.has("fx/start_bleep") && !p.has("spotter/car_right"));
        assert_eq!(p.phrases["spotter/car_left"].len(), 1, "sweary recordings are left out unless asked for");
        // 0.1 s at 22.05 kHz comes back as 0.1 s at 48 kHz
        let s = p.samples("numbers/1_43").unwrap();
        assert!((s.len() as i32 - 4800).abs() < 10, "{}", s.len());
        assert!(p.samples("nope/nothing").is_none());
        assert_eq!(SoundPack::open(&root, true).unwrap().phrases["spotter/car_left"].len(), 2);
        assert!(SoundPack::open(&root.join("voice"), false).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
