//! The wheel button you hold to ask the chief something, read straight from the input device.
//! (Same as LMU Chat's talk button.)

use crate::settings::Button;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EV_KEY: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Down,
    Up,
}

/// Splits raw event bytes into (type, code, value); the timestamp is skipped.
pub fn events(buf: &[u8]) -> impl Iterator<Item = (u16, u16, i32)> + '_ {
    let size = std::mem::size_of::<libc::input_event>();
    let off = std::mem::size_of::<libc::timeval>();
    buf.chunks_exact(size).map(move |e| (u16::from_le_bytes([e[off], e[off + 1]]), u16::from_le_bytes([e[off + 2], e[off + 3]]), i32::from_le_bytes([e[off + 4], e[off + 5], e[off + 6], e[off + 7]])))
}

/// Every input device by name and path.
pub fn devices() -> Vec<(String, String)> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir("/sys/class/input") {
        for e in rd.filter_map(|e| e.ok()) {
            let n = e.file_name().to_string_lossy().into_owned();
            if !n.starts_with("event") {
                continue;
            }
            let name = std::fs::read_to_string(e.path().join("device/name")).unwrap_or_default().trim().to_string();
            v.push((name, format!("/dev/input/{n}")));
        }
    }
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

fn open(path: &str) -> Option<File> {
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()
}

/// Waits for the next button press on any device (for picking the talk button).
pub fn pick(timeout: Duration, cancel: Arc<AtomicBool>) -> Option<Button> {
    let mut files: Vec<(String, File)> = devices().into_iter().filter_map(|(name, path)| open(&path).map(|f| (name, f))).collect();
    let start = Instant::now();
    let mut buf = [0u8; 24 * 64];
    while start.elapsed() < timeout && !cancel.load(Ordering::Relaxed) {
        for (name, f) in files.iter_mut() {
            if let Ok(n) = f.read(&mut buf) {
                for (ty, code, val) in events(&buf[..n]) {
                    // keyboards count too, but a wheel or button box is what's wanted
                    if ty == EV_KEY && val == 1 && code >= 0x100 {
                        return Some(Button { device: name.clone(), code, label: label(code) });
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    None
}

pub fn label(code: u16) -> String {
    match code {
        0x120..=0x12f => format!("button {}", code - 0x120 + 1),
        0x130 => "A / cross".into(),
        0x131 => "B / circle".into(),
        0x133 => "X / square".into(),
        0x134 => "Y / triangle".into(),
        0x136 => "left bumper".into(),
        0x137 => "right bumper".into(),
        0x138 => "left trigger".into(),
        0x139 => "right trigger".into(),
        0x13a => "select".into(),
        0x13b => "start".into(),
        0x13d => "left stick".into(),
        0x13e => "right stick".into(),
        0x2c0..=0x2ff => format!("button {}", code - 0x2c0 + 17),
        _ => format!("code {code}"),
    }
}

/// Watches one button and reports presses and releases.
pub struct Watcher {
    file: Option<File>,
    button: Button,
    retry: Instant,
    buf: Vec<u8>,
}

impl Watcher {
    pub fn new(button: Button) -> Watcher {
        Watcher { file: None, button, retry: Instant::now(), buf: vec![0u8; 24 * 64] }
    }
    fn connect(&mut self) {
        if self.file.is_none() && self.retry <= Instant::now() {
            self.retry = Instant::now() + Duration::from_secs(5);
            self.file = devices().into_iter().find(|(n, _)| *n == self.button.device).and_then(|(_, p)| open(&p));
        }
    }
    pub fn connected(&self) -> bool {
        self.file.is_some()
    }
    /// Polls; returns any press or release since last time.
    pub fn poll(&mut self) -> Vec<Press> {
        self.connect();
        let mut out = vec![];
        let Some(f) = self.file.as_mut() else { return out };
        match f.read(&mut self.buf) {
            Ok(n) if n > 0 => {
                for (ty, code, val) in events(&self.buf[..n]) {
                    if ty == EV_KEY && code == self.button.code {
                        if val == 1 {
                            out.push(Press::Down);
                        } else if val == 0 {
                            out.push(Press::Up);
                        }
                    }
                }
            }
            Ok(_) => self.file = None,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => self.file = None,
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_input_events() {
        let mut raw = vec![0u8; 24];
        let off = std::mem::size_of::<libc::timeval>();
        raw[off..off + 2].copy_from_slice(&1u16.to_le_bytes());
        raw[off + 2..off + 4].copy_from_slice(&0x130u16.to_le_bytes());
        raw[off + 4..off + 8].copy_from_slice(&1i32.to_le_bytes());
        let got: Vec<_> = events(&raw).collect();
        assert_eq!(got, vec![(1, 0x130, 1)]);
        assert_eq!(label(0x130), "A / cross");
        assert_eq!(label(0x121), "button 2");
    }
}
