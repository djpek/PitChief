//! The loop that ties it together: read the game, ask the chief, speak.

use crate::chief::{class_place, Chief, Message, Options};
use crate::lmu::{Snapshot, Source};
use crate::settings::Settings;
use crate::sim::DemoRace;
use crate::voice::{Cmd, Voice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the window shows about the game right now.
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// the game's data can be read at all
    pub connected: bool,
    /// you're in the car in a live session
    pub driving: bool,
    pub track: String,
    pub session: String,
    pub cars: usize,
    pub place: usize,
    pub class: String,
    pub class_cars: usize,
    pub laps: i32,
    pub last_lap: f64,
    pub best_lap: f64,
    pub fuel: f64,
    pub fuel_per_lap: Option<f64>,
    pub fuel_laps: Option<f64>,
    pub car_left: bool,
    pub car_right: bool,
    /// other cars the spotter can see: (from full-rate telemetry, from scoring)
    pub spotter_cars: (usize, usize),
    pub demo: bool,
}

pub struct Runtime {
    pub voice: Voice,
    pub live: Arc<Mutex<Live>>,
    pub listen: Arc<Mutex<crate::ask::ListenState>>,
    ask: std::sync::mpsc::Sender<(crate::ask::Question, Vec<String>)>,
    pub settings: Arc<Mutex<Settings>>,
    stop: Arc<AtomicBool>,
    demo: bool,
}

impl Runtime {
    pub fn start(settings: Settings, demo: bool, notify: Arc<dyn Fn() + Send + Sync>) -> Runtime {
        let voice = Voice::start(notify.clone());
        let (ask_tx, ask_rx) = std::sync::mpsc::channel();
        let rt = Runtime { voice, live: Default::default(), listen: Default::default(), ask: ask_tx, settings: Arc::new(Mutex::new(settings)), stop: Arc::new(AtomicBool::new(false)), demo };
        rt.apply_settings(true);
        let (voice, live, settings, stop) = (rt.voice.clone(), rt.live.clone(), rt.settings.clone(), rt.stop.clone());
        let n2 = notify.clone();
        std::thread::spawn(move || run(voice, live, settings, stop, demo, ask_rx, n2));
        #[cfg(target_os = "linux")]
        {
            let (settings, state, tx, stop) = (rt.settings.clone(), rt.listen.clone(), rt.ask.clone(), rt.stop.clone());
            std::thread::spawn(move || crate::listen::run(settings, state, tx, stop, notify));
        }
        rt
    }

    /// Pushes the current settings to the voice (and reloads the pack if asked).
    pub fn apply_settings(&self, reload_pack: bool) {
        let s = self.settings.lock().unwrap().clone();
        let (c, sp) = if s.muted { (0.0, 0.0) } else { (s.chief_volume as f32 / 100.0, s.spotter_volume as f32 / 100.0) };
        self.voice.send(Cmd::Volumes(c, sp));
        self.voice.send(Cmd::Bleeps(s.radio_bleeps));
        self.voice.send(Cmd::Device(s.output_device.clone()));
        if reload_pack {
            self.voice.send(Cmd::Pack(s.pack_path(), s.sweary));
        }
    }

    pub fn radio_check(&self) {
        self.voice.say(Message { parts: vec!["radio_check/test|acknowledge/radio_check".into()], spotter: false, ttl: 10.0, prio: 9 });
    }

    pub fn spotter_check(&self) {
        self.voice.say(Message { parts: vec!["spotter/car_left".into()], spotter: true, ttl: 5.0, prio: 10 });
    }

    /// Asks the chief a question as if it had been said on the radio (the window's buttons).
    pub fn ask(&self, q: crate::ask::Question) {
        let _ = self.ask.send((q, vec![]));
    }

    pub fn is_demo(&self) -> bool {
        self.demo
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.voice.send(Cmd::Stop);
    }
}

fn describe(s: &Snapshot, chief: &Chief, live: &mut Live) {
    live.track = s.session.track.clone();
    live.session = s.session.kind().to_string();
    live.cars = s.cars.len();
    let Some(me) = s.me() else {
        live.driving = false;
        return;
    };
    live.driving = s.session.in_realtime && me.control == 0;
    live.place = class_place(s, me);
    live.class = me.class.clone();
    live.class_cars = s.cars.iter().filter(|c| c.class == me.class).count();
    live.laps = me.laps;
    live.last_lap = me.last_lap;
    live.best_lap = me.best_lap;
    live.fuel = s.telem.as_ref().map(|t| t.fuel).unwrap_or(0.0);
    live.fuel_per_lap = chief.fuel_per_lap();
    live.fuel_laps = chief.laps_of_fuel(s);
    let (l, r) = crate::spotter::Spotter::alongside(s, chief.opt.swap_spotter_sides);
    live.car_left = l && chief.opt.spotter;
    live.car_right = r && chief.opt.spotter;
}

fn run(voice: Voice, live: Arc<Mutex<Live>>, settings: Arc<Mutex<Settings>>, stop: Arc<AtomicBool>, demo: bool, ask: std::sync::mpsc::Receiver<(crate::ask::Question, Vec<String>)>, notify: Arc<dyn Fn() + Send + Sync>) {
    let mut last: Option<Snapshot> = None;
    let mut positions = crate::spotter::Positions::default();
    let t0 = Instant::now();
    let mut opts: Options = settings.lock().unwrap().calls.clone();
    let mut chief = Chief::new(opts.clone());
    let mut race = DemoRace::default();
    let mut data_file = settings.lock().unwrap().data_file.clone();
    let mut source = Source::new((!data_file.is_empty()).then(|| data_file.clone().into()));
    let mut last_et = f64::NAN;
    let mut et_moved = Instant::now();
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        // 30 times a second: fast enough for the spotter, far too little to cost anything
        std::thread::sleep(Duration::from_millis(33));
        n += 1;
        {
            let s = settings.lock().unwrap();
            if s.calls != opts {
                opts = s.calls.clone();
                chief.opt = opts.clone();
            }
            if s.data_file != data_file {
                data_file = s.data_file.clone();
                source = Source::new((!data_file.is_empty()).then(|| data_file.clone().into()));
            }
        }
        let snap = if demo { Some(race.step(0.033)) } else { source.read() };
        let wall = t0.elapsed().as_secs_f64();
        let mut l = Live { demo, ..Default::default() };
        if let Some(mut s) = snap {
            // the game leaves the last session's data behind in the menus: it only
            // counts while the session clock is moving
            if s.session.et != last_et {
                last_et = s.session.et;
                et_moved = Instant::now();
            }
            let fresh = et_moved.elapsed() < Duration::from_secs(3) && !s.cars.is_empty();
            l.connected = true;
            if fresh {
                positions.fill(&mut s, wall);
                l.spotter_cars = positions.sources;
                for m in chief.tick(&s, wall) {
                    voice.say(m);
                }
                describe(&s, &chief, &mut l);
                last = Some(s);
            } else {
                last = None;
            }
        }
        // questions asked on the radio
        while let Ok((q, who)) = ask.try_recv() {
            let m = match &last {
                Some(s) => chief.answer_about(q, &who, s).unwrap_or_else(|| chief.answer(q, s)),
                None if q == crate::ask::Question::RadioCheck => chief.answer(q, &Snapshot::default()),
                None => Message { parts: vec!["acknowledge/no_data".into()], spotter: false, ttl: 10.0, prio: 9 },
            };
            voice.say(m);
        }
        let changed = {
            let mut g = live.lock().unwrap();
            let c = g.connected != l.connected || g.driving != l.driving || g.car_left != l.car_left || g.car_right != l.car_right || g.laps != l.laps || g.place != l.place;
            *g = l;
            c
        };
        if changed || n % 15 == 0 {
            notify();
        }
    }
}
