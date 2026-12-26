//! The crew chief: watches the session and decides what to say.
//!
//! `Chief::tick` takes one snapshot of the game and returns the messages to speak, as
//! lists of voice pack phrases. It never touches audio or files, so every call it makes
//! can be tested from made-up snapshots.

use crate::lmu::{Car, Snapshot};
use crate::numbers;
use crate::spotter::Spotter;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// voice pack phrases, in order. "a|b" means "a, or b if the pack has no a".
    pub parts: Vec<String>,
    /// said by the spotter: straight away, over the top of anything else
    pub spotter: bool,
    /// seconds it stays worth saying
    pub ttl: f64,
    /// higher is said first
    pub prio: u8,
}

impl Message {
    fn new(parts: &[&str]) -> Message {
        Message { parts: parts.iter().map(|s| s.to_string()).collect(), spotter: false, ttl: 12.0, prio: 5 }
    }
    fn with(mut self, more: Vec<String>) -> Message {
        self.parts.extend(more);
        self
    }
    fn then(mut self, key: &str) -> Message {
        self.parts.push(key.to_string());
        self
    }
    fn prio(mut self, p: u8) -> Message {
        self.prio = p;
        self
    }
    fn ttl(mut self, t: f64) -> Message {
        self.ttl = t;
        self
    }

    /// Readable text for the on-screen log.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for p in &self.parts {
            let first = p.split('|').next().unwrap_or(p);
            let t = numbers::readable(first);
            let joins = (t.starts_with('.') || t.starts_with(':')) && out.ends_with(|c: char| c.is_ascii_digit());
            if !out.is_empty() && !joins {
                out.push(' ');
            }
            if t.starts_with('.') && !joins {
                out.push('0');
            }
            out.push_str(&t);
        }
        out
    }
}

/// What the chief talks about.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Options {
    pub spotter: bool,
    pub lap_times: bool,
    /// read every race lap's time, not just the notable ones
    pub every_lap_time: bool,
    pub position: bool,
    pub gaps: bool,
    pub fuel: bool,
    pub tyres: bool,
    pub flags: bool,
    pub race_time: bool,
    pub damage: bool,
    pub penalties: bool,
    pub pit_exit: bool,
    pub multiclass: bool,
    pub weather: bool,
    /// if "car left" comes out when the car is on your right
    pub swap_spotter_sides: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            spotter: true,
            lap_times: true,
            every_lap_time: false,
            position: true,
            gaps: true,
            fuel: true,
            tyres: true,
            flags: true,
            race_time: true,
            damage: true,
            penalties: true,
            pit_exit: true,
            multiclass: true,
            weather: true,
            swap_spotter_sides: false,
        }
    }
}

#[derive(Default)]
pub struct Chief {
    pub opt: Options,
    spotter: Spotter,
    session_key: Option<(String, i32)>,
    last_et: f64,
    laps: Option<i32>,
    phase: u8,
    cool: HashMap<&'static str, f64>,
    // position and gaps
    said_place: Option<usize>,
    said_place_lap: i32,
    start_place: Option<usize>,
    gap_ahead: Option<f64>,
    gap_behind: Option<f64>,
    // fuel and energy
    fuel_lap_start: Option<f64>,
    fuel_use: VecDeque<f64>,
    energy_lap_start: Option<f64>,
    energy_use: VecDeque<f64>,
    last_fuel: Option<f64>,
    pitted_this_lap: bool,
    fuel_warned: i32,
    half_tank_said: bool,
    half_distance_said: bool,
    // clock
    remaining: Option<f64>,
    // flags and penalties
    blue: bool,
    yellow: [bool; 3],
    had_yellow: bool,
    penalties: Option<i32>,
    limit_steps: Option<u8>,
    lap_invalid: bool,
    // car health
    dent: u8,
    flats: [bool; 4],
    detached: bool,
    tyre_temps: (i8, i8),
    wear_level: (u8, u8),
    last_wear: f64,
    // misc
    in_pits: Option<bool>,
    raining: Option<bool>,
    finished: bool,
    session_over: bool,
    lap_times: VecDeque<f64>,
}

fn class_cars<'a>(s: &'a Snapshot, class: &str) -> Vec<&'a Car> {
    let mut v: Vec<&Car> = s.cars.iter().filter(|c| c.class == class).collect();
    v.sort_by_key(|c| c.place);
    v
}

fn classes(s: &Snapshot) -> usize {
    s.cars.iter().map(|c| c.class.as_str()).collect::<HashSet<_>>().len()
}

/// Your place among the cars of your class (1 = leading it).
pub fn class_place(s: &Snapshot, me: &Car) -> usize {
    1 + s.cars.iter().filter(|c| c.class == me.class && c.place < me.place).count()
}

/// Seconds between two cars on the same lap in a race.
fn gap(ahead: &Car, behind: &Car) -> Option<f64> {
    if ahead.laps_behind_leader != behind.laps_behind_leader {
        return None;
    }
    let g = behind.time_behind_leader - ahead.time_behind_leader;
    (g > 0.0 && g < 120.0).then_some(g)
}

/// Metres `other` is behind `me` along the lap (wrapping at the line).
fn behind_by(me: &Car, other: &Car, lap: f64) -> f64 {
    let d = me.lap_dist - other.lap_dist;
    if lap > 0.0 && d < 0.0 {
        d + lap
    } else {
        d
    }
}

fn avg(v: &VecDeque<f64>) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

impl Chief {
    pub fn new(opt: Options) -> Chief {
        Chief { opt, fuel_warned: i32::MAX, ..Default::default() }
    }

    fn reset(&mut self) {
        let opt = self.opt.clone();
        *self = Chief::new(opt);
    }

    /// True (and starts the clock) if `name` hasn't fired in the last `secs` seconds.
    fn ready(&mut self, name: &'static str, secs: f64, wall: f64) -> bool {
        match self.cool.get(name) {
            Some(t) if wall - t < secs => false,
            _ => {
                self.cool.insert(name, wall);
                true
            }
        }
    }

    /// Laps the fuel and the virtual energy will last, whichever runs out first.
    pub fn laps_of_fuel(&self, s: &Snapshot) -> Option<f64> {
        let t = s.telem.as_ref()?;
        let fuel = avg(&self.fuel_use).filter(|u| *u > 0.0).map(|u| t.fuel / u);
        let energy = avg(&self.energy_use).filter(|u| *u > 0.0).map(|u| t.virtual_energy as f64 / u);
        match (fuel, energy) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn fuel_per_lap(&self) -> Option<f64> {
        avg(&self.fuel_use)
    }

    /// A question about another driver ("what's the fastest lap of Matos"). None when no
    /// driver in the session matches the words, or the question isn't one about drivers.
    pub fn answer_about(&self, q: crate::ask::Question, words: &[String], s: &Snapshot) -> Option<Message> {
        use crate::ask::Question as Q;
        if words.is_empty() || !matches!(q, Q::LastLap | Q::BestLap | Q::Gaps | Q::GapAhead | Q::GapBehind | Q::Position) {
            return None;
        }
        let me = s.me();
        let others: Vec<&Car> = s.cars.iter().filter(|c| !c.is_player).collect();
        let names: Vec<&str> = others.iter().map(|c| c.driver.as_str()).collect();
        let who = others[crate::ask::find_driver(words, &names)?];
        let reply = |parts: Vec<String>| Message { parts, spotter: false, ttl: 15.0, prio: 9 };
        // their recorded surname if the pack has it, otherwise "can't pronounce the name"
        let name = format!("driver_names/{}|opponents/cant_pronounce_name", crate::ask::surname(&who.driver));
        let mut parts = vec![name];
        match q {
            Q::LastLap | Q::BestLap => {
                let t = if q == Q::BestLap { who.best_lap } else { who.last_lap };
                if t <= 0.0 {
                    parts.push("acknowledge/no_data".into());
                } else {
                    parts.extend(numbers::lap_time(t));
                }
            }
            Q::Position => {
                let place = class_place(s, who);
                if place <= 56 {
                    parts.push(format!("position/p{place}"));
                } else {
                    parts.push("acknowledge/no_data".into());
                }
            }
            _ => {
                let Some(me) = me else { return Some(reply(vec!["acknowledge/no_data".into()])) };
                let (ahead_of_me, g) = if who.place < me.place { (true, gap(who, me)) } else { (false, gap(me, who)) };
                match g.and_then(numbers::gap) {
                    Some(g) => {
                        parts.extend(g);
                        parts.push(if ahead_of_me { "position/ahead".into() } else { "position/behind".into() });
                    }
                    None if who.laps_behind_leader != me.laps_behind_leader => {
                        parts.push(if ahead_of_me { "position/laps_ahead|position/one_lap_ahead".into() } else { "position/laps_behind|position/one_lap_down".into() });
                    }
                    None => parts.push("acknowledge/no_data".into()),
                }
            }
        }
        Some(reply(parts))
    }

    /// The answer to a question you asked on the radio, from the latest snapshot.
    pub fn answer(&self, q: crate::ask::Question, s: &Snapshot) -> Message {
        use crate::ask::Question as Q;
        let reply = |parts: Vec<String>| Message { parts, spotter: false, ttl: 15.0, prio: 9 };
        let no_data = || reply(vec!["acknowledge/no_data".into()]);
        let me = s.me();
        match q {
            Q::RadioCheck => reply(vec!["radio_check/test|acknowledge/radio_check".into()]),
            Q::Unknown => reply(vec!["acknowledge/didnt_understand".into()]),
            Q::Fuel => {
                let Some(t) = s.telem.as_ref() else { return no_data() };
                let mut parts: Vec<String> = Vec::new();
                match self.laps_of_fuel(s) {
                    Some(l) if l >= 1.0 => {
                        parts.push("fuel/we_estimate".into());
                        parts.extend(numbers::int(l.floor() as u32));
                        parts.push("fuel/laps_remaining".into());
                    }
                    Some(_) => parts.push("fuel/about_to_run_out".into()),
                    None => parts.push("fuel/not_enough_laps_for_average".into()),
                }
                if t.fuel > 0.5 && avg(&self.energy_use).is_none() {
                    parts.extend(numbers::int(t.fuel.round() as u32));
                    parts.push("fuel/litres_remaining".into());
                }
                reply(parts)
            }
            Q::Position => {
                let Some(me) = me else { return no_data() };
                let place = class_place(s, me);
                if place == 1 {
                    reply(vec!["position/leading|position/p1".into()])
                } else if place <= 56 {
                    reply(vec![format!("position/p{place}")])
                } else {
                    no_data()
                }
            }
            Q::Gaps | Q::GapAhead | Q::GapBehind => {
                let Some(me) = me else { return no_data() };
                let in_class: Vec<&Car> = {
                    let mut v: Vec<&Car> = s.cars.iter().filter(|c| c.class == me.class).collect();
                    v.sort_by_key(|c| c.place);
                    v
                };
                let ahead = in_class.iter().rev().find(|c| c.place < me.place).and_then(|c| gap(c, me)).and_then(numbers::gap);
                let behind = in_class.iter().find(|c| c.place > me.place).and_then(|c| gap(me, c)).and_then(numbers::gap);
                let mut parts: Vec<String> = Vec::new();
                if q != Q::GapBehind {
                    if let Some(a) = ahead {
                        parts.push("timings/gap_in_front_is_now".into());
                        parts.extend(a);
                    } else if q == Q::GapAhead && class_place(s, me) == 1 {
                        parts.push("position/leading|position/p1".into());
                    }
                }
                if q != Q::GapAhead {
                    if let Some(b) = behind {
                        parts.push("timings/gap_behind_is_now".into());
                        parts.extend(b);
                    }
                }
                if parts.is_empty() { no_data() } else { reply(parts) }
            }
            Q::LastLap => match me.map(|m| m.last_lap).filter(|t| *t > 0.0) {
                Some(t) => reply(std::iter::once("lap_times/time_intro".to_string()).chain(numbers::lap_time(t)).collect()),
                None => no_data(),
            },
            Q::BestLap => match me.map(|m| m.best_lap).filter(|t| *t > 0.0) {
                Some(t) => reply(std::iter::once("lap_times/time_intro".to_string()).chain(numbers::lap_time(t)).collect()),
                None => no_data(),
            },
            Q::TimeLeft => {
                let ses = &s.session;
                // a timed session has a sensible end time; lap races have none (or a huge one)
                if ses.end_et > ses.et && ses.end_et < 360000.0 {
                    let mins = ((ses.end_et - ses.et) / 60.0).floor() as u32;
                    if mins == 0 {
                        return reply(vec!["race_time/less_than_one_minute".into()]);
                    }
                    let mut parts = Vec::new();
                    let (h, m) = (mins / 60, mins % 60);
                    if h > 0 {
                        parts.extend(numbers::int(h));
                        parts.push(if h == 1 { "numbers/hour".into() } else { "numbers/hours".into() });
                    }
                    if m > 0 {
                        parts.extend(numbers::int(m));
                        parts.push(if m == 1 { "numbers/minute".into() } else { "numbers/minutes".into() });
                    }
                    parts.push("race_time/remaining".into());
                    reply(parts)
                } else if let (Some(me), true) = (me, ses.max_laps > 0) {
                    let left = (ses.max_laps - me.laps).max(0) as u32;
                    if left <= 1 {
                        return reply(vec!["race_time/this_is_the_last_lap|race_time/last_lap".into()]);
                    }
                    let mut parts = numbers::int(left);
                    parts.push("race_time/laps_remaining".into());
                    reply(parts)
                } else {
                    no_data()
                }
            }
            Q::Tyres | Q::TyreTemps => {
                let Some(t) = s.telem.as_ref() else { return no_data() };
                let w = &t.wheels;
                if q == Q::TyreTemps || w.iter().all(|x| x.wear <= 0.0) {
                    let band = |c: f64| -> i8 {
                        if c <= 1.0 { 0 } else if c < 55.0 { -1 } else if c > 122.0 { 2 } else if c > 108.0 { 1 } else { 0 }
                    };
                    let now = (band((w[0].temp + w[1].temp) / 2.0), band((w[2].temp + w[3].temp) / 2.0));
                    let k = match now {
                        (2, 2) => "cooking_tyres_all_round",
                        (2, _) => "cooking_front_tyres",
                        (_, 2) => "cooking_rear_tyres",
                        (1, 1) => "hot_tyres_all_round",
                        (1, _) => "hot_front_tyres",
                        (_, 1) => "hot_rear_tyres",
                        (-1, -1) => "cold_tyres_all_round",
                        (-1, _) => "cold_front_tyres",
                        (_, -1) => "cold_rear_tyres",
                        _ => "good_tyre_temps",
                    };
                    return reply(vec![format!("tyre_monitor/{k}")]);
                }
                let level = |a: f64, b: f64| -> u8 {
                    let m = a.min(b);
                    if m <= 0.0 { 0 } else if m < 0.25 { 3 } else if m < 0.5 { 2 } else if m < 0.8 { 1 } else { 0 }
                };
                let now = (level(w[0].wear, w[1].wear), level(w[2].wear, w[3].wear));
                let worst = now.0.max(now.1);
                if worst == 0 {
                    return reply(vec!["tyre_monitor/good_wear_general|tyre_monitor/good_wear".into()]);
                }
                let word = ["", "minor_wear", "worn", "knackered"][worst as usize];
                let key = if now.0 == now.1 { format!("{word}_all_round") } else if now.0 > now.1 { format!("{word}_fronts") } else { format!("{word}_rears") };
                reply(vec![format!("tyre_monitor/{key}")])
            }
            Q::Damage => {
                let Some(t) = s.telem.as_ref() else { return no_data() };
                let mut parts: Vec<String> = Vec::new();
                let dent = t.dent.iter().copied().max().unwrap_or(0);
                if t.wheels.iter().any(|w| w.detached) {
                    parts.push("damage_reporting/missing_wheel".into());
                }
                for (i, key) in ["left_front_puncture", "right_front_puncture", "left_rear_puncture", "right_rear_puncture"].into_iter().enumerate() {
                    if t.wheels[i].flat {
                        parts.push(format!("damage_reporting/{key}"));
                    }
                }
                match dent {
                    0 => {}
                    1 => parts.push("damage_reporting/minor_aero_damage".into()),
                    _ => parts.push("damage_reporting/severe_aero_damage".into()),
                }
                if t.overheating {
                    parts.push("damage_reporting/minor_engine_damage".into());
                }
                if parts.is_empty() {
                    parts.push("damage_reporting/no_damage".into());
                }
                reply(parts)
            }
        }
    }

    pub fn tick(&mut self, s: &Snapshot, wall: f64) -> Vec<Message> {
        let mut out = Vec::new();
        let ses = &s.session;
        // a new session, or the clock jumped back: start afresh
        let key = (ses.track.clone(), ses.session);
        if self.session_key.as_ref() != Some(&key) || ses.et + 5.0 < self.last_et {
            self.reset();
            self.session_key = Some(key);
            self.phase = ses.phase;
        }
        self.last_et = ses.et;
        let Some(me) = s.me() else { return out };
        // only while you're in the car yourself (not replays, not the AI driving)
        if !ses.in_realtime || me.control != 0 {
            self.spotter.reset();
            self.phase = ses.phase;
            self.in_pits = None;
            return out;
        }

        if self.opt.spotter {
            out.extend(self.spotter.tick(s, wall, self.opt.swap_spotter_sides));
        }
        self.session_phase(s, me, &mut out);
        self.clock(s, me, &mut out);
        self.flags(s, me, wall, &mut out);
        self.penalties(s, me, wall, &mut out);
        self.car_health(s, wall, &mut out);
        self.fuel_watch(s, me, &mut out);
        self.pits(s, me, &mut out);
        self.traffic(s, me, wall, &mut out);
        self.weather(s, &mut out);

        match self.laps {
            Some(l) if me.laps > l => self.lap_done(s, me, &mut out),
            _ => {}
        }
        self.laps = Some(me.laps);
        self.phase = ses.phase;
        out
    }

    fn session_phase(&mut self, s: &Snapshot, me: &Car, out: &mut Vec<Message>) {
        let ses = &s.session;
        let was = self.phase;
        if ses.is_race() {
            if ses.phase == 4 && was < 4 {
                out.push(Message::new(&["lap_counter/get_ready"]).prio(9).ttl(4.0));
            }
            if ses.phase == 5 && (was == 3 || was == 4 || was == 6) {
                out.push(Message::new(&["lap_counter/green_green_green"]).prio(9).ttl(4.0));
                if was != 6 {
                    self.start_place = Some(class_place(s, me));
                }
            }
            if self.opt.flags && ses.phase == 6 && was == 5 {
                out.push(Message::new(&["flags/fc_yellow_start_eu_no_safetycar|flags/fc_yellow_in_progress_eu|flags/yellow_flag"]).prio(8));
            }
            if me.finish == 1 && !self.finished {
                self.finished = true;
                let place = class_place(s, me);
                let n = class_cars(s, &me.class).len();
                let m = match place {
                    1 => Message::new(&["lap_counter/won_race"]),
                    2 | 3 => Message::new(&["lap_counter/podium_finish"]),
                    p if p == n && n >= 4 => Message::new(&["lap_counter/finished_race_last"]),
                    p => Message::new(&["lap_counter/finished_race"]).then(&format!("position/p{p}")),
                };
                out.push(m.prio(8).ttl(30.0));
            }
        } else if ses.phase == 8 && was != 8 && !self.session_over {
            self.session_over = true;
            let pole = ses.is_qualifying() && class_place(s, me) == 1 && me.best_lap > 0.0;
            out.push(Message::new(&[if pole { "lap_counter/end_of_session_pole|lap_counter/end_of_session" } else { "lap_counter/end_of_session" }]).ttl(30.0));
        }
    }

    fn clock(&mut self, s: &Snapshot, me: &Car, out: &mut Vec<Message>) {
        let ses = &s.session;
        let timed = ses.end_et > 0.0 && (ses.max_laps <= 0 || ses.max_laps > 100_000);
        if !timed || !(ses.phase == 5 || ses.phase == 6) {
            self.remaining = None;
            return;
        }
        let rem = ses.end_et - ses.et;
        let prev = self.remaining.replace(rem);
        let Some(prev) = prev else { return };
        if !self.opt.race_time || prev - rem > 5.0 || rem > prev {
            return;
        }
        let place = class_place(s, me);
        for (mark, key) in [(1200.0, "twenty_minutes_left"), (900.0, "fifteen_minutes_left"), (600.0, "ten_minutes_left"), (300.0, "five_minutes_left"), (120.0, "two_minutes_left")] {
            if prev > mark && rem <= mark {
                let key = match (mark as i32, ses.is_race(), place) {
                    (300, true, 1) => "race_time/five_minutes_left_leading|race_time/five_minutes_left".to_string(),
                    (300, true, 2 | 3) => "race_time/five_minutes_left_podium|race_time/five_minutes_left".to_string(),
                    _ => format!("race_time/{key}"),
                };
                out.push(Message { parts: vec![key], spotter: false, ttl: 20.0, prio: 6 });
            }
        }
        let half = ses.end_et / 2.0;
        if ses.is_race() && ses.end_et > 600.0 && ses.et >= half && ses.et - (prev - rem) < half {
            self.half_distance(s, out);
        }
    }

    fn half_distance(&mut self, s: &Snapshot, out: &mut Vec<Message>) {
        if self.half_distance_said {
            return;
        }
        self.half_distance_said = true;
        if self.opt.race_time {
            out.push(Message::new(&["race_time/half_way"]).ttl(25.0));
        }
        if !self.opt.fuel {
            return;
        }
        // will what's in the tank reach the end?
        let ses = &s.session;
        let (Some(have), Some(lap)) = (self.laps_of_fuel(s), avg(&self.lap_times)) else { return };
        let need = if ses.max_laps > 0 && ses.max_laps < 100_000 {
            (ses.max_laps - s.me().map(|m| m.laps).unwrap_or(0)) as f64
        } else {
            (ses.end_et - ses.et) / lap + 1.0
        };
        out.push(Message::new(&[if have >= need { "fuel/half_distance_good_fuel" } else { "fuel/half_distance_low_fuel" }]).ttl(25.0));
    }

    fn flags(&mut self, s: &Snapshot, me: &Car, wall: f64, out: &mut Vec<Message>) {
        if !self.opt.flags {
            return;
        }
        let ses = &s.session;
        let blue = me.flag == 6;
        if blue && !self.blue && self.ready("blue", 25.0, wall) {
            out.push(Message::new(&["flags/blue_flag"]).prio(7).ttl(5.0));
        }
        self.blue = blue;
        // local yellows, by sector. The game's sector index runs 1, 2, 0 for sectors
        // 1, 2, 3 (the same order it uses for each car's current sector).
        if ses.phase != 5 {
            self.yellow = [false; 3];
            self.had_yellow = false;
            return;
        }
        let now = [ses.sector_flags[0] == 1, ses.sector_flags[1] == 1, ses.sector_flags[2] == 1];
        for (i, sector) in [(1usize, 1), (2, 2), (0, 3)] {
            if now[i] && !self.yellow[i] {
                out.push(Message::new(&[&format!("flags/yellow_flag_sector_{sector}|flags/yellow_flag")]).prio(8).ttl(8.0));
                self.had_yellow = true;
            }
        }
        if self.had_yellow && now == [false; 3] && self.yellow != [false; 3] {
            out.push(Message::new(&["flags/local_yellow_clear"]).prio(7).ttl(8.0));
            self.had_yellow = false;
        }
        self.yellow = now;
    }

    fn penalties(&mut self, s: &Snapshot, me: &Car, wall: f64, out: &mut Vec<Message>) {
        let prev = self.penalties.replace(me.penalties);
        let Some(t) = s.telem.as_ref() else { return };
        let prev_steps = self.limit_steps.replace(t.track_limits_steps);
        let was_invalid = std::mem::replace(&mut self.lap_invalid, t.lap_invalidated);
        if !self.opt.penalties {
            return;
        }
        if matches!(prev, Some(p) if me.penalties > p) {
            out.push(Message::new(&["penalties/you_have_a_penalty"]).prio(8).ttl(20.0));
        }
        let race = s.session.is_race();
        if !race && t.lap_invalidated && !was_invalid && !me.in_pits {
            if self.ready("cut", 15.0, wall) {
                out.push(Message::new(&["penalties/lap_deleted|penalties/cut_track_in_prac_or_qual"]).ttl(8.0));
            }
        } else if matches!(prev_steps, Some(p) if t.track_limits_steps > p) && self.ready("cut", 15.0, wall) {
            out.push(Message::new(&[if race { "penalties/cut_track_in_race" } else { "penalties/cut_track_in_prac_or_qual" }]).ttl(8.0));
        }
    }

    fn car_health(&mut self, s: &Snapshot, wall: f64, out: &mut Vec<Message>) {
        let Some(t) = s.telem.as_ref() else { return };
        let dent = t.dent.iter().copied().max().unwrap_or(0);
        let flats = [t.wheels[0].flat, t.wheels[1].flat, t.wheels[2].flat, t.wheels[3].flat];
        let detached = t.wheels.iter().any(|w| w.detached);
        if self.opt.damage {
            if dent > self.dent {
                out.push(Message::new(&[if dent >= 2 { "damage_reporting/severe_aero_damage" } else { "damage_reporting/minor_aero_damage" }]).prio(7).ttl(15.0));
            }
            for (i, key) in ["left_front_puncture", "right_front_puncture", "left_rear_puncture", "right_rear_puncture"].into_iter().enumerate() {
                if flats[i] && !self.flats[i] {
                    out.push(Message::new(&[&format!("damage_reporting/{key}")]).prio(8).ttl(15.0));
                }
            }
            if detached && !self.detached {
                out.push(Message::new(&["damage_reporting/missing_wheel"]).prio(8).ttl(15.0));
            }
            let (hot_water, hot_oil) = (t.overheating || t.water_temp > 125.0, t.oil_temp > 145.0);
            if (hot_water || hot_oil) && self.ready("engine", 120.0, wall) {
                out.push(Message::new(&[match (hot_water, hot_oil) {
                    (true, true) => "engine_monitor/hot_oil_and_water",
                    (true, false) => "engine_monitor/hot_water",
                    _ => "engine_monitor/hot_oil",
                }])
                .prio(7)
                .ttl(20.0));
            }
        }
        self.dent = dent;
        self.flats = flats;
        self.detached = detached;
    }

    fn fuel_watch(&mut self, s: &Snapshot, me: &Car, out: &mut Vec<Message>) {
        let Some(t) = s.telem.as_ref() else { return };
        if me.in_pits {
            self.pitted_this_lap = true;
        }
        // refuelled: the warnings start over
        if matches!(self.last_fuel, Some(f) if t.fuel > f + 1.0) {
            self.fuel_warned = i32::MAX;
            self.half_tank_said = false;
        }
        self.last_fuel = Some(t.fuel);
        if !self.opt.fuel || me.in_pits {
            return;
        }
        if s.session.is_race() && s.session.phase >= 5 && !self.half_tank_said && t.fuel_capacity > 0.0 && t.fuel < t.fuel_capacity / 2.0 && t.fuel > t.fuel_capacity * 0.4 {
            self.half_tank_said = true;
            out.push(Message::new(&["fuel/half_tank_warning"]));
        }
        let Some(laps) = self.laps_of_fuel(s) else { return };
        // "four laps of fuel" down to "about to run out", each said once per fill
        let whole = if laps < 0.6 { 0 } else { laps.floor() as i32 };
        if whole <= 4 && whole < self.fuel_warned {
            self.fuel_warned = whole;
            let key = ["fuel/about_to_run_out", "fuel/one_lap_fuel", "fuel/two_laps_fuel", "fuel/three_laps_fuel", "fuel/four_laps_fuel"][whole as usize];
            out.push(Message::new(&[key]).prio(if whole <= 1 { 8 } else { 6 }).ttl(20.0));
        }
    }

    fn pits(&mut self, s: &Snapshot, me: &Car, out: &mut Vec<Message>) {
        let was = self.in_pits.replace(me.in_pits);
        if !self.opt.pit_exit || was != Some(true) || me.in_pits || me.in_garage {
            return;
        }
        // leaving the pit lane: is anyone coming up the road behind?
        let lap = s.session.lap_dist;
        let traffic = s.cars.iter().any(|c| {
            if c.id == me.id || c.in_pits || c.in_garage {
                return false;
            }
            let d = behind_by(me, c, lap);
            d > 0.0 && d < 220.0 && c.speed() > me.speed() + 5.0
        });
        out.push(Message::new(&[if traffic { "push_now/pits_exit_traffic_behind" } else { "push_now/pits_exit_clear" }]).prio(8).ttl(5.0));
    }

    fn traffic(&mut self, s: &Snapshot, me: &Car, wall: f64, out: &mut Vec<Message>) {
        if !self.opt.multiclass || me.in_pits || me.speed() < 20.0 || !(s.session.phase == 5 || !s.session.is_race()) {
            return;
        }
        if classes(s) < 2 {
            return;
        }
        // a class is faster if its best lap beats ours by 3 % or more
        let pace = |class: &str| s.cars.iter().filter(|c| c.class == class && c.best_lap > 0.0).map(|c| c.best_lap).fold(f64::MAX, f64::min);
        let mine = pace(&me.class);
        if mine == f64::MAX {
            return;
        }
        let lap = s.session.lap_dist;
        let n = s
            .cars
            .iter()
            .filter(|c| c.class != me.class && !c.in_pits && !c.in_garage && pace(&c.class) < mine * 0.97)
            .filter(|c| {
                let d = behind_by(me, c, lap);
                d > 15.0 && d < 160.0 && c.speed() > me.speed() + 3.0
            })
            .count();
        if n > 0 && self.ready("multiclass", 30.0, wall) {
            out.push(Message::new(&[if n > 1 { "multiclass/faster_cars_behind|multiclass/faster_car_behind" } else { "multiclass/faster_car_behind" }]).prio(7).ttl(4.0));
        }
    }

    fn weather(&mut self, s: &Snapshot, out: &mut Vec<Message>) {
        let wet = match self.raining {
            Some(true) => s.session.raining > 0.02,
            _ => s.session.raining > 0.1,
        };
        let was = self.raining.replace(wet);
        if !self.opt.weather {
            return;
        }
        match (was, wet) {
            (Some(false), true) => out.push(Message::new(&["conditions/seeing_some_rain"]).ttl(30.0)),
            (Some(true), false) => out.push(Message::new(&["conditions/stopped_raining"]).ttl(30.0)),
            _ => {}
        }
    }

    /// You just crossed the line.
    fn lap_done(&mut self, s: &Snapshot, me: &Car, out: &mut Vec<Message>) {
        let ses = &s.session;
        let race = ses.is_race();
        let t = me.last_lap;
        let valid = t > 0.0;
        let prev_best = self.lap_times.iter().copied().fold(f64::MAX, f64::min);
        let clean = valid && !self.pitted_this_lap;
        if clean {
            self.lap_times.push_back(t);
            if self.lap_times.len() > 5 {
                self.lap_times.pop_front();
            }
        }

        // fuel and energy used on that lap
        if let Some(tel) = s.telem.as_ref() {
            if !self.pitted_this_lap {
                if let Some(start) = self.fuel_lap_start {
                    let used = start - tel.fuel;
                    if used > 0.05 && (tel.fuel_capacity <= 0.0 || used < tel.fuel_capacity * 0.5) {
                        self.fuel_use.push_back(used);
                        if self.fuel_use.len() > 3 {
                            self.fuel_use.pop_front();
                        }
                    }
                }
                if let Some(start) = self.energy_lap_start {
                    let used = start - tel.virtual_energy as f64;
                    if used > 0.0 && tel.virtual_energy > 0.0 {
                        self.energy_use.push_back(used);
                        if self.energy_use.len() > 3 {
                            self.energy_use.pop_front();
                        }
                    }
                }
            }
            self.fuel_lap_start = Some(tel.fuel);
            self.energy_lap_start = Some(tel.virtual_energy as f64);
        }
        self.pitted_this_lap = me.in_pits;

        let place = class_place(s, me);
        let in_class = class_cars(s, &me.class);

        // lap time
        if self.opt.lap_times && valid {
            let class_best = in_class.iter().filter(|c| c.best_lap > 0.0).map(|c| c.best_lap).fold(f64::MAX, f64::min);
            // "fastest" only means something once somebody else has set a time
            let rivals = in_class.iter().any(|c| c.id != me.id && c.best_lap > 0.0);
            let fastest = rivals && t <= class_best + 1e-4;
            let personal = prev_best < f64::MAX && t < prev_best - 1e-4;
            let multi = classes(s) > 1;
            if !race {
                let praise = if fastest {
                    Some(if multi { "lap_times/quickest_in_class|lap_times/quickest_overall" } else { "lap_times/quickest_overall" })
                } else if personal {
                    Some("lap_times/personal_best")
                } else {
                    None
                };
                let mut m = Message::new(&[]);
                if let Some(p) = praise {
                    m = m.then(p);
                }
                out.push(m.then("lap_times/time_intro").with(numbers::lap_time(t)));
            } else if me.laps >= 2 {
                if fastest && personal {
                    out.push(Message::new(&[if multi { "lap_times/best_lap_in_race_for_class|lap_times/best_lap_in_race" } else { "lap_times/best_lap_in_race" }]).with(numbers::lap_time(t)));
                } else if personal && me.laps >= 3 {
                    out.push(Message::new(&["lap_times/personal_best"]).with(numbers::lap_time(t)));
                } else if self.opt.every_lap_time {
                    out.push(Message::new(&["lap_times/time_intro"]).with(numbers::lap_time(t)));
                }
            }
        }

        if race && me.finish == 0 && ses.phase >= 5 {
            // how the start went
            if me.laps == 1 {
                if let (true, Some(start)) = (self.opt.position, self.start_place) {
                    let gained = start as i32 - place as i32;
                    out.push(Message::new(&[match gained {
                        3.. => "position/good_start",
                        ..=-5 => "position/terrible_start|position/bad_start",
                        -4..=-2 => "position/bad_start",
                        _ => "position/ok_start",
                    }]));
                }
            }
            // position: when it changed, and every fifth lap regardless
            if self.opt.position && place <= 56 && (self.said_place != Some(place) || me.laps - self.said_place_lap >= 5) {
                self.said_place = Some(place);
                self.said_place_lap = me.laps;
                out.push(Message::new(&[&format!("position/p{place}")]));
            }
            // gaps: ahead on odd laps, behind on even ones
            let ahead = in_class.iter().rev().find(|c| c.place < me.place).and_then(|c| gap(c, me));
            let behind = in_class.iter().find(|c| c.place > me.place).and_then(|c| gap(me, c));
            if self.opt.gaps && me.laps >= 2 {
                let (now, prev, front) = if me.laps % 2 == 1 { (ahead, self.gap_ahead, true) } else { (behind, self.gap_behind, false) };
                if let Some((g, parts)) = now.filter(|g| *g < 60.0).and_then(|g| numbers::gap(g).map(|p| (g, p))) {
                    let trend = match prev {
                        Some(p) if g < p - 0.2 => "decreasing",
                        Some(p) if g > p + 0.2 => "increasing",
                        _ => "is_now",
                    };
                    let side = if front { "in_front" } else { "behind" };
                    out.push(Message::new(&[&format!("timings/gap_{side}_{trend}|timings/gap_{side}_is_now")]).with(parts));
                }
            }
            self.gap_ahead = ahead;
            self.gap_behind = behind;

            // laps to go, in a race run to a lap count
            if self.opt.race_time && ses.max_laps > 0 && ses.max_laps < 100_000 {
                let leader_laps = s.cars.iter().map(|c| c.laps).max().unwrap_or(me.laps);
                match ses.max_laps - leader_laps {
                    1 => out.push(Message::new(&[match place {
                        1 => "race_time/last_lap_leading|race_time/last_lap",
                        2 | 3 => "race_time/last_lap_top_three|race_time/last_lap",
                        _ => "race_time/last_lap",
                    }])
                    .prio(7)),
                    2 => out.push(Message::new(&[match place {
                        1 => "lap_counter/two_to_go_leading|lap_counter/two_to_go",
                        2 | 3 => "lap_counter/two_to_go_top_three|lap_counter/two_to_go",
                        _ => "lap_counter/two_to_go",
                    }])),
                    _ => {}
                }
                if !self.half_distance_said && me.laps * 2 >= ses.max_laps && ses.max_laps >= 6 {
                    self.half_distance(s, out);
                }
            } else if self.opt.race_time && ses.end_et > 0.0 && ses.et >= ses.end_et {
                // time is up but the leader hasn't taken the flag yet: one more lap
                out.push(Message::new(&["race_time/last_lap"]).prio(7));
            }
        }

        if self.opt.tyres && !me.in_pits && me.laps >= 2 && me.laps % 2 == 0 {
            self.tyres(s, out);
        }
    }

    fn tyres(&mut self, s: &Snapshot, out: &mut Vec<Message>) {
        let Some(t) = s.telem.as_ref() else { return };
        let w = &t.wheels;
        // temperatures: cold / fine / hot / cooking, per axle
        let band = |c: f64| -> i8 {
            if c <= 1.0 {
                0 // no data
            } else if c < 55.0 {
                -1
            } else if c > 122.0 {
                2
            } else if c > 108.0 {
                1
            } else {
                0
            }
        };
        let now = (band((w[0].temp + w[1].temp) / 2.0), band((w[2].temp + w[3].temp) / 2.0));
        if now != self.tyre_temps {
            let key = match now {
                (2, 2) => Some("cooking_tyres_all_round"),
                (2, _) => Some("cooking_front_tyres"),
                (_, 2) => Some("cooking_rear_tyres"),
                (1, 1) => Some("hot_tyres_all_round"),
                (1, _) => Some("hot_front_tyres"),
                (_, 1) => Some("hot_rear_tyres"),
                (-1, -1) => Some("cold_tyres_all_round"),
                (-1, _) => Some("cold_front_tyres"),
                (_, -1) => Some("cold_rear_tyres"),
                _ => (self.tyre_temps != (0, 0)).then_some("good_tyre_temps"),
            };
            if let Some(k) = key {
                out.push(Message::new(&[&format!("tyre_monitor/{k}")]));
            }
            self.tyre_temps = now;
        }
        // wear: minor / worn / knackered, per axle, each said once per set
        let total: f64 = w.iter().map(|x| x.wear).sum();
        if total > self.last_wear + 0.2 {
            self.wear_level = (0, 0); // fresh tyres
        }
        self.last_wear = total;
        let level = |a: f64, b: f64| -> u8 {
            let m = a.min(b);
            if m <= 0.0 {
                0 // no data
            } else if m < 0.25 {
                3
            } else if m < 0.5 {
                2
            } else if m < 0.8 {
                1
            } else {
                0
            }
        };
        let now = (level(w[0].wear, w[1].wear), level(w[2].wear, w[3].wear));
        if now.0 > self.wear_level.0 || now.1 > self.wear_level.1 {
            let worst = now.0.max(now.1);
            let word = ["", "minor_wear", "worn", "knackered"][worst as usize];
            let key = if now.0 == now.1 {
                format!("{word}_all_round")
            } else if now.0 > now.1 {
                format!("{word}_fronts")
            } else {
                format!("{word}_rears")
            };
            out.push(Message::new(&[&format!("tyre_monitor/{key}")]));
            self.wear_level = (self.wear_level.0.max(now.0), self.wear_level.1.max(now.1));
        }
    }
}
