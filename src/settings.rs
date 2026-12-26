//! What's saved between runs.

use crate::chief::Options;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// folder with the CrewChief voice pack ("" = look in the usual places)
    pub sound_pack: String,
    pub output_device: String,
    /// percent
    pub chief_volume: i32,
    pub spotter_volume: i32,
    pub radio_bleeps: bool,
    pub sweary: bool,
    pub muted: bool,
    pub always_on_top: bool,
    /// read the game's data from this file instead of the default place
    pub data_file: String,
    pub calls: Options,
    /// hold this wheel button to ask the chief something
    pub talk_button: Option<Button>,
    /// microphone ("" = the default one)
    pub mic: String,
    /// whisper model for understanding you
    pub whisper_model: String,
    pub cpu_cores: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Button {
    /// the input device's name (paths change between boots, names don't)
    pub device: String,
    pub code: u16,
    pub label: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            sound_pack: String::new(),
            output_device: String::new(),
            chief_volume: 100,
            spotter_volume: 100,
            radio_bleeps: true,
            sweary: false,
            muted: false,
            always_on_top: false,
            data_file: String::new(),
            calls: Options::default(),
            talk_button: None,
            mic: String::new(),
            whisper_model: "base.en".into(),
            cpu_cores: 4,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PITCHIEF_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("PitChief")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read(config_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        // write-then-rename, so a crash can't leave half a file
        let tmp = dir.join("settings.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap()).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("settings.json"));
        }
    }

    /// The pack to use: the chosen folder, or the first one found.
    pub fn pack_path(&self) -> Option<PathBuf> {
        if !self.sound_pack.trim().is_empty() {
            return Some(PathBuf::from(self.sound_pack.trim()));
        }
        crate::pack::find_packs().into_iter().next()
    }
}
