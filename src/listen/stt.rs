//! Speech to text with whisper.cpp, built into the program. The model file is
//! fetched the first time it's needed.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Shares LMU Chat's models folder, so the model isn't downloaded twice.
pub fn models_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let lmu_chat = base.join("lmu-chat").join("models");
    if lmu_chat.is_dir() {
        return lmu_chat;
    }
    base.join("PitChief").join("models")
}

pub fn model_path(name: &str) -> PathBuf {
    models_dir().join(format!("ggml-{name}.bin"))
}

pub fn have_model(name: &str) -> bool {
    model_path(name).exists()
}

/// Rough sizes, so the window can say what the download is.
pub fn model_size_mb(name: &str) -> u32 {
    match name {
        "tiny.en" => 75,
        "base.en" => 142,
        "small.en" => 466,
        _ => 0,
    }
}

/// Downloads a whisper.cpp model (once).
pub fn fetch_model(name: &str, progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let p = model_path(name);
    if p.exists() {
        return Ok(p);
    }
    std::fs::create_dir_all(models_dir()).map_err(|e| e.to_string())?;
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin");
    let resp = ureq::get(&url).call().map_err(|e| format!("couldn't download the {name} model: {e}"))?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let tmp = p.with_extension("part");
    let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, total);
    }
    drop(file);
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    Ok(p)
}

pub struct Transcriber {
    ctx: Mutex<WhisperContext>,
    threads: i32,
}

impl Transcriber {
    pub fn load(name: &str, threads: u32) -> Result<Transcriber, String> {
        let p = model_path(name);
        whisper_rs::install_logging_hooks();
        let ctx = WhisperContext::new_with_params(&p.to_string_lossy(), WhisperContextParameters::default()).map_err(|e| format!("couldn't load the {name} model: {e:?}"))?;
        Ok(Transcriber { ctx: Mutex::new(ctx), threads: threads.clamp(1, 16) as i32 })
    }

    /// 16 kHz mono in, words out.
    pub fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        if pcm.len() < 16000 * 3 / 10 {
            return Ok(String::new());
        }
        let audio: Vec<f32> = pcm.iter().map(|s| *s as f32 / 32768.0).collect();
        let ctx = self.ctx.lock().unwrap();
        let mut state = ctx.create_state().map_err(|e| format!("{e:?}"))?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(Some("en"));
        params.set_print_progress(false);
        params.set_print_special(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_suppress_blank(true);
        params.set_single_segment(true);
        params.set_no_context(true);
        state.full(params, &audio).map_err(|e| format!("{e:?}"))?;
        let n = state.full_n_segments().map_err(|e| format!("{e:?}"))?;
        let mut out = String::new();
        for i in 0..n {
            if let Ok(t) = state.full_get_segment_text(i) {
                out.push_str(t.trim());
                out.push(' ');
            }
        }
        Ok(clean(&out))
    }
}

/// Whisper's habits: bracketed noises, stray "you", odd spacing.
pub fn clean(text: &str) -> String {
    let mut t = text.trim().to_string();
    for tag in ["[BLANK_AUDIO]", "(silence)", "[silence]", "[Music]", "(music)", "[inaudible]", "[ Silence ]"] {
        t = t.replace(tag, " ");
    }
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.eq_ignore_ascii_case("you") || t.eq_ignore_ascii_case("you.") || t == "." {
        return String::new();
    }
    t
}

