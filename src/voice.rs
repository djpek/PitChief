//! Speaks the chief's messages: looks the phrases up in the voice pack, queues them,
//! and mixes the crew chief and the spotter into the sound output.

use crate::audio::{self, SpeakerSink, FRAME, RATE};
use crate::chief::Message;
use crate::pack::SoundPack;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Cmd {
    Say(Message),
    /// (sound pack folder, include sweary recordings)
    Pack(Option<PathBuf>, bool),
    /// chief and spotter volume, 0..2
    Volumes(f32, f32),
    Device(String),
    Bleeps(bool),
    /// drop everything queued
    Hush,
    Stop,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub time: String,
    pub text: String,
    pub spotter: bool,
    /// false: there was no recording for it (or no pack), so it was only shown
    pub spoken: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VoiceStatus {
    pub pack: Option<PathBuf>,
    pub phrases: usize,
    pub pack_error: String,
    pub output: String,
    pub output_error: String,
    pub speaking: bool,
    pub queued: usize,
}

#[derive(Clone)]
pub struct Voice {
    tx: Sender<Cmd>,
    pub log: Arc<Mutex<VecDeque<LogLine>>>,
    pub status: Arc<Mutex<VoiceStatus>>,
}

impl Voice {
    /// `notify` is called whenever there's something new to show.
    pub fn start(notify: Arc<dyn Fn() + Send + Sync>) -> Voice {
        let (tx, rx) = channel();
        let v = Voice { tx, log: Default::default(), status: Default::default() };
        let (log, status) = (v.log.clone(), v.status.clone());
        std::thread::spawn(move || Engine::new(rx, log, status, notify).run());
        v
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn say(&self, m: Message) {
        self.send(Cmd::Say(m));
    }
}

struct Engine {
    rx: Receiver<Cmd>,
    log: Arc<Mutex<VecDeque<LogLine>>>,
    status: Arc<Mutex<VoiceStatus>>,
    notify: Arc<dyn Fn() + Send + Sync>,
    pack: Option<SoundPack>,
    speaker: Option<Box<dyn SpeakerSink>>,
    speaker_try: Option<Instant>,
    device: String,
    queue: VecDeque<(Message, Instant)>,
    chief: VecDeque<i16>,
    spot: VecDeque<i16>,
    vol: (f32, f32),
    bleeps: bool,
    duck: f32,
    idle_since: Option<Instant>,
}

/// Resolves a message's phrases against the pack: the samples to play, or the first
/// phrase the pack has no recording for.
pub fn render(pack: &mut SoundPack, m: &Message, bleeps: bool) -> Result<Vec<i16>, String> {
    let mut keys = Vec::new();
    for part in &m.parts {
        match part.split('|').find(|k| pack.has(k)) {
            Some(k) => keys.push(k.to_string()),
            None => return Err(part.split('|').next().unwrap_or(part).to_string()),
        }
    }
    let mut out = Vec::new();
    let radio = bleeps && !m.spotter;
    if radio {
        if let Some(s) = pack.samples("fx/start_bleep") {
            out.extend_from_slice(&s);
        }
    }
    for k in &keys {
        let s = pack.samples(k).ok_or_else(|| k.clone())?;
        out.extend_from_slice(&s);
        // a breath between phrases; numbers run together
        let gap = if k.starts_with("numbers/") { RATE / 50 } else { RATE / 16 };
        out.extend(std::iter::repeat(0).take(gap));
    }
    if radio {
        if let Some(s) = pack.samples("fx/end_bleep") {
            out.extend_from_slice(&s);
        }
    }
    Ok(out)
}

impl Engine {
    fn new(rx: Receiver<Cmd>, log: Arc<Mutex<VecDeque<LogLine>>>, status: Arc<Mutex<VoiceStatus>>, notify: Arc<dyn Fn() + Send + Sync>) -> Engine {
        Engine {
            rx,
            log,
            status,
            notify,
            pack: None,
            speaker: None,
            speaker_try: None,
            device: String::new(),
            queue: VecDeque::new(),
            chief: VecDeque::new(),
            spot: VecDeque::new(),
            vol: (1.0, 1.0),
            bleeps: true,
            duck: 1.0,
            idle_since: None,
        }
    }

    fn note(&self, m: &Message, spoken: bool, extra: &str) {
        let mut l = self.log.lock().unwrap();
        l.push_back(LogLine { time: chrono::Local::now().format("%H:%M:%S").to_string(), text: format!("{}{extra}", m.text()), spotter: m.spotter, spoken });
        while l.len() > 200 {
            l.pop_front();
        }
        drop(l);
        (self.notify)();
    }

    fn speak(&mut self, m: Message) {
        let Some(pack) = self.pack.as_mut() else {
            self.note(&m, false, "");
            return;
        };
        match render(pack, &m, self.bleeps) {
            Ok(samples) => {
                if m.spotter {
                    // the spotter is always about right now: what he was saying is stale
                    self.spot.clear();
                    self.spot.extend(samples);
                } else {
                    self.chief.extend(samples);
                    self.chief.extend(std::iter::repeat(0).take(RATE / 4));
                }
                self.note(&m, true, "");
            }
            Err(missing) => self.note(&m, false, &format!("   (no recording: {missing})")),
        }
    }

    fn handle(&mut self, c: Cmd) -> bool {
        match c {
            Cmd::Say(m) => {
                if m.spotter {
                    self.speak(m);
                } else {
                    let until = Instant::now() + Duration::from_secs_f64(m.ttl.max(0.5));
                    self.queue.push_back((m, until));
                }
            }
            Cmd::Pack(path, sweary) => {
                let mut st = self.status.lock().unwrap();
                st.pack_error.clear();
                st.phrases = 0;
                st.pack = path.clone();
                self.pack = None;
                if let Some(p) = path {
                    match SoundPack::open(&p, sweary) {
                        Ok(pk) => {
                            st.phrases = pk.len();
                            self.pack = Some(pk);
                        }
                        Err(e) => st.pack_error = e,
                    }
                }
            }
            Cmd::Volumes(c, s) => self.vol = (c.clamp(0.0, 2.0), s.clamp(0.0, 2.0)),
            Cmd::Device(d) => {
                if d != self.device {
                    self.device = d;
                    self.speaker = None;
                    self.speaker_try = None;
                }
            }
            Cmd::Bleeps(b) => self.bleeps = b,
            Cmd::Hush => {
                self.queue.clear();
                self.chief.clear();
                self.spot.clear();
            }
            Cmd::Stop => return false,
        }
        true
    }

    fn ensure_speaker(&mut self) -> bool {
        if self.speaker.is_some() {
            return true;
        }
        if self.speaker_try.map(|t| t.elapsed() < Duration::from_secs(5)).unwrap_or(false) {
            return false;
        }
        self.speaker_try = Some(Instant::now());
        let res = if std::env::var("PITCHIEF_NO_AUDIO").is_ok() { Ok((Box::new(audio::NullSpeaker) as Box<dyn SpeakerSink>, "none".to_string())) } else { audio::open_speaker(&self.device) };
        let mut st = self.status.lock().unwrap();
        match res {
            Ok((s, name)) => {
                self.speaker = Some(s);
                st.output = name;
                st.output_error.clear();
                true
            }
            Err(e) => {
                st.output_error = e;
                false
            }
        }
    }

    fn run(mut self) {
        let mut frame = vec![0i16; FRAME * 2];
        loop {
            while let Ok(c) = self.rx.try_recv() {
                if !self.handle(c) {
                    return;
                }
            }
            // next message for the chief once he's nearly done with the last one
            if self.chief.len() < RATE / 10 {
                let now = Instant::now();
                self.queue.retain(|(_, until)| *until > now);
                let best = self.queue.iter().enumerate().max_by_key(|(i, (m, _))| (m.prio, std::cmp::Reverse(*i))).map(|(i, _)| i);
                if let Some((m, _)) = best.and_then(|i| self.queue.remove(i)) {
                    self.speak(m);
                }
            }
            let busy = !self.chief.is_empty() || !self.spot.is_empty();
            {
                let mut st = self.status.lock().unwrap();
                if st.speaking != busy || st.queued != self.queue.len() {
                    st.speaking = busy;
                    st.queued = self.queue.len();
                    drop(st);
                    (self.notify)();
                }
            }
            if !busy {
                // let the sound device go after a minute of silence
                let idle = *self.idle_since.get_or_insert_with(Instant::now);
                if idle.elapsed() > Duration::from_secs(60) {
                    self.speaker = None;
                }
                match self.rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(c) => {
                        if !self.handle(c) {
                            return;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) => {}
                }
                continue;
            }
            self.idle_since = None;
            if !self.ensure_speaker() {
                // nowhere to play it: don't let it pile up
                self.chief.clear();
                self.spot.clear();
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            // the chief dips while the spotter talks over him
            let target = if self.spot.is_empty() { 1.0 } else { 0.3 };
            for i in 0..FRAME {
                self.duck += (target - self.duck) * 0.002;
                let c = self.chief.pop_front().unwrap_or(0) as f32 * self.vol.0 * self.duck;
                let s = self.spot.pop_front().unwrap_or(0) as f32 * self.vol.1;
                let x = (c + s).clamp(-32768.0, 32767.0) as i16;
                frame[2 * i] = x;
                frame[2 * i + 1] = x;
            }
            if let Err(e) = self.speaker.as_mut().unwrap().write(&frame) {
                self.speaker = None;
                self.status.lock().unwrap().output_error = e;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::testpack;

    fn msg(parts: &[&str], spotter: bool, prio: u8) -> Message {
        Message { parts: parts.iter().map(|s| s.to_string()).collect(), spotter, ttl: 10.0, prio }
    }

    #[test]
    fn rendering() {
        let root = testpack::make(&["fx/start_bleep", "fx/end_bleep", "lap_times/time_intro", "numbers/1_43", "numbers/point52", "flags/yellow_flag", "spotter/car_left"]);
        let mut pack = SoundPack::open(&root, false).unwrap();
        let one = pack.samples("numbers/1_43").unwrap().len();
        let m = msg(&["lap_times/time_intro", "numbers/1_43", "numbers/point52"], false, 5);
        let plain = render(&mut pack, &m, false).unwrap();
        assert_eq!(plain.len(), 3 * one + RATE / 16 + 2 * (RATE / 50));
        let radio = render(&mut pack, &m, true).unwrap();
        assert_eq!(radio.len(), plain.len() + 2 * one, "bleeps before and after");
        // the spotter never gets bleeps
        assert_eq!(render(&mut pack, &msg(&["spotter/car_left"], true, 9), true).unwrap().len(), one + RATE / 16);
        // alternatives: the first one the pack has
        assert!(render(&mut pack, &msg(&["flags/yellow_flag_sector_2|flags/yellow_flag"], false, 5), false).is_ok());
        // a phrase with no recording drops the whole message, and says which one
        assert_eq!(render(&mut pack, &msg(&["lap_times/time_intro", "numbers/3_25"], false, 5), false).unwrap_err(), "numbers/3_25");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn speaks_in_priority_order_and_logs() {
        std::env::set_var("PITCHIEF_NO_AUDIO", "1");
        let root = testpack::make(&["a/low", "a/high", "spotter/car_left"]);
        let v = Voice::start(Arc::new(|| {}));
        // no pack yet: shown, not spoken
        v.say(msg(&["a/low"], false, 1));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!v.log.lock().unwrap().back().unwrap().spoken);
        v.send(Cmd::Pack(Some(root.clone()), false));
        v.send(Cmd::Bleeps(false));
        v.say(msg(&["a/low"], false, 1));
        v.say(msg(&["a/low"], false, 1));
        v.say(msg(&["a/high"], false, 9));
        v.say(msg(&["a/nothing"], false, 5));
        v.say(msg(&["spotter/car_left"], true, 10));
        std::thread::sleep(Duration::from_millis(1800));
        let log: Vec<(String, bool)> = v.log.lock().unwrap().iter().skip(1).map(|l| (l.text.clone(), l.spoken)).collect();
        let pos = |t: &str| log.iter().position(|(x, _)| x == t).unwrap();
        assert!(pos("car left") < pos("high"), "the spotter doesn't wait in the queue: {log:?}");
        assert!(pos("high") < log.iter().rposition(|(x, _)| x == "low").unwrap(), "higher priority first: {log:?}");
        assert!(log.iter().any(|(x, ok)| x.contains("no recording: a/nothing") && !ok));
        assert_eq!(v.status.lock().unwrap().phrases, 3);
        v.send(Cmd::Stop);
        let _ = std::fs::remove_dir_all(root);
    }
}
