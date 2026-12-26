//! Records the microphone while the talk button is held (16 kHz mono, what whisper wants).

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub const MIC_RATE: u32 = 16000;

fn has(cmd: &str) -> bool {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file())).unwrap_or(false)
}

pub struct Recorder {
    child: Child,
    buf: Arc<Mutex<Vec<u8>>>,
}

impl Recorder {
    pub fn start(mic: &str) -> Result<Recorder, String> {
        let mut cmd = if has("parecord") {
            let mut c = Command::new("parecord");
            c.args(["--raw", "--channels=1", &format!("--rate={MIC_RATE}"), "--format=s16le", "--client-name=pitchief"]);
            if !mic.is_empty() {
                c.arg(format!("--device={mic}"));
            }
            c
        } else if has("pw-record") {
            let mut c = Command::new("pw-record");
            c.args(["--raw", "--format=s16", &format!("--rate={MIC_RATE}"), "--channels=1", "-"]);
            c
        } else {
            let mut c = Command::new("arecord");
            c.args(["-q", "-t", "raw", "-f", "S16_LE", "-r", &MIC_RATE.to_string(), "-c", "1"]);
            c
        };
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("couldn't start the microphone: {e}"))?;
        let mut out = child.stdout.take().ok_or("no audio")?;
        let buf: Arc<Mutex<Vec<u8>>> = Default::default();
        let b2 = buf.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = out.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut g = b2.lock().unwrap();
                if g.len() < MIC_RATE as usize * 2 * 15 {
                    g.extend_from_slice(&chunk[..n]);
                }
            }
        });
        Ok(Recorder { child, buf })
    }

    /// Stops and returns what was heard.
    pub fn stop(mut self) -> Vec<i16> {
        // a little extra so the last word isn't clipped
        std::thread::sleep(std::time::Duration::from_millis(150));
        let _ = self.child.kill();
        let _ = self.child.wait();
        std::thread::sleep(std::time::Duration::from_millis(40));
        let b = self.buf.lock().unwrap();
        b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }
}

/// Microphones, as PulseAudio names them, for the settings list.
pub fn list_mics() -> Vec<(String, String)> {
    let Ok(out) = Command::new("pactl").args(["list", "sources"]).env("LC_ALL", "C").output() else { return vec![] };
    let text = String::from_utf8_lossy(&out.stdout);
    let (mut name, mut desc) = (String::new(), String::new());
    let mut v = vec![];
    for line in text.lines().chain(std::iter::once("Source #")) {
        let t = line.trim();
        if t.starts_with("Source #") {
            if !name.is_empty() && !name.ends_with(".monitor") {
                v.push((name.clone(), if desc.is_empty() { name.clone() } else { desc.clone() }));
            }
            name.clear();
            desc.clear();
        } else if let Some(n) = t.strip_prefix("Name: ") {
            name = n.to_string();
        } else if let Some(d) = t.strip_prefix("Description: ") {
            desc = d.to_string();
        }
    }
    v
}
