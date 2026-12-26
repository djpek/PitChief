//! A pretend Le Mans Ultimate: writes snapshots in the game's own byte layout, and runs
//! a short scripted race. Used by the tests and by `--demo`.

use crate::lmu::*;

fn put(buf: &mut [u8], o: usize, b: &[u8]) {
    buf[o..o + b.len()].copy_from_slice(b);
}
fn pf64(buf: &mut [u8], o: usize, v: f64) {
    put(buf, o, &v.to_le_bytes())
}
fn pv3(buf: &mut [u8], o: usize, v: &V3) {
    for (i, x) in v.iter().enumerate() {
        pf64(buf, o + 8 * i, *x);
    }
}
fn pstr(buf: &mut [u8], o: usize, n: usize, s: &str) {
    let b: Vec<u8> = s.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).take(n - 1).collect();
    put(buf, o, &b);
}

/// The bytes LMU would publish for this snapshot.
pub fn encode(s: &Snapshot) -> Vec<u8> {
    let mut b = vec![0u8; LAYOUT_SIZE];
    let si = OFF_SCORING_INFO;
    let ses = &s.session;
    pstr(&mut b, si, 64, &ses.track);
    put(&mut b, si + 64, &ses.session.to_le_bytes());
    pf64(&mut b, si + 68, ses.et);
    pf64(&mut b, si + 76, ses.end_et);
    put(&mut b, si + 84, &ses.max_laps.to_le_bytes());
    pf64(&mut b, si + 88, ses.lap_dist);
    put(&mut b, si + 104, &(s.cars.len() as i32).to_le_bytes());
    b[si + 108] = ses.phase;
    b[si + 109] = ses.yellow_state as u8;
    put(&mut b, si + 110, &ses.sector_flags);
    b[si + 115] = ses.in_realtime as u8;
    pstr(&mut b, si + 116, 32, &ses.player_name);
    pf64(&mut b, si + 220, ses.raining);
    pf64(&mut b, si + 228, ses.ambient_temp);
    pf64(&mut b, si + 236, ses.track_temp);
    pf64(&mut b, si + 332, ses.wetness);
    for (i, c) in s.cars.iter().take(MAX_VEHICLES).enumerate() {
        let o = OFF_VEH_SCORING + i * VEH_SCORING_SIZE;
        put(&mut b, o, &c.id.to_le_bytes());
        pstr(&mut b, o + 4, 32, &c.driver);
        pstr(&mut b, o + 36, 64, &c.vehicle);
        put(&mut b, o + 100, &(c.laps as i16).to_le_bytes());
        b[o + 102] = if c.sector == 3 { 0 } else { c.sector };
        b[o + 103] = c.finish as u8;
        pf64(&mut b, o + 104, c.lap_dist);
        pf64(&mut b, o + 144, c.best_lap);
        pf64(&mut b, o + 168, c.last_lap);
        put(&mut b, o + 192, &(c.pitstops as i16).to_le_bytes());
        put(&mut b, o + 194, &(c.penalties as i16).to_le_bytes());
        b[o + 196] = c.is_player as u8;
        b[o + 197] = c.control as u8;
        b[o + 198] = c.in_pits as u8;
        b[o + 199] = c.place;
        pstr(&mut b, o + 200, 32, &c.class);
        pf64(&mut b, o + 244, c.time_behind_leader);
        put(&mut b, o + 252, &c.laps_behind_leader.to_le_bytes());
        pv3(&mut b, o + 264, &c.pos);
        pv3(&mut b, o + 288, &c.local_vel);
        for k in 0..3 {
            pv3(&mut b, o + 336 + 24 * k, &c.ori[k]);
        }
        b[o + 457] = c.pit_state;
        b[o + 504] = c.flag;
        b[o + 507] = c.in_garage as u8;
        pf64(&mut b, o + 472, c.est_lap_time);
    }
    b[OFF_TELEMETRY] = s.fast_pos.len().min(MAX_VEHICLES) as u8;
    let my_id = s.telem.as_ref().map(|t| t.id);
    for (i, (id, pos)) in s.fast_pos.iter().take(MAX_VEHICLES).enumerate() {
        let o = OFF_TELEM_INFO + i * TELEM_SIZE;
        put(&mut b, o, &id.to_le_bytes());
        pv3(&mut b, o + 160, pos);
        if Some(*id) == my_id {
            b[OFF_TELEMETRY + 1] = i as u8;
            b[OFF_TELEMETRY + 2] = 1;
            let t = s.telem.as_ref().unwrap();
            put(&mut b, o + 20, &t.lap_number.to_le_bytes());
            pv3(&mut b, o + 184, &t.local_vel);
            for k in 0..3 {
                pv3(&mut b, o + 232 + 24 * k, &t.ori[k]);
            }
            pf64(&mut b, o + 364, t.water_temp);
            pf64(&mut b, o + 372, t.oil_temp);
            pf64(&mut b, o + 524, t.fuel);
            b[o + 541] = t.overheating as u8;
            put(&mut b, o + 544, &t.dent);
            pf64(&mut b, o + 552, t.last_impact_et);
            pf64(&mut b, o + 560, t.last_impact_mag);
            pf64(&mut b, o + 608, t.fuel_capacity);
            pf64(&mut b, o + 704, t.battery);
            b[o + 745] = t.lap_invalidated as u8;
            b[o + 748] = t.limiter as u8;
            b[o + 767] = t.track_limits_steps;
            put(&mut b, o + 776, &t.virtual_energy.to_le_bytes());
            for (k, w) in t.wheels.iter().enumerate() {
                let wo = o + OFF_WHEELS + k * WHEEL_SIZE;
                pf64(&mut b, wo + 24, w.brake_temp);
                pf64(&mut b, wo + 120, w.pressure);
                pf64(&mut b, wo + 152, w.wear);
                b[wo + 177] = w.flat as u8;
                b[wo + 178] = w.detached as u8;
                pf64(&mut b, wo + 204, w.temp + 273.15);
            }
        }
    }
    b
}

/// A short scripted race on a 2.4 km oval: 4 GT3 cars (you among them) and 2 Hypercars
/// that come through to lap you. Laps take about 40 s; you start on 14 litres using
/// 2.9 a lap, so the fuel calls come up within a few minutes.
pub struct DemoRace {
    pub t: f64,
    laps: Vec<i32>,
    last: Vec<f64>,
    best: Vec<f64>,
    lap_start: Vec<f64>,
}

const LAP: f64 = 2400.0;
const GREEN_AT: f64 = 8.0;
/// (driver, class, metres per second, start offset in metres)
const FIELD: [(&str, &str, f64, f64); 6] = [
    ("You", "GT3", 60.0, 0.0),
    ("M. Keller", "GT3", 60.6, 14.0),
    ("A. Rossi", "GT3", 59.5, -14.0),
    ("J. Tanaka", "GT3", 58.8, -30.0),
    ("L. Dubois", "Hyper", 72.0, -700.0),
    ("S. Okafor", "Hyper", 71.2, -760.0),
];

impl Default for DemoRace {
    fn default() -> Self {
        let n = FIELD.len();
        DemoRace { t: 0.0, laps: vec![0; n], last: vec![0.0; n], best: vec![0.0; n], lap_start: vec![GREEN_AT; n] }
    }
}

impl DemoRace {
    fn dist(&self, i: usize) -> f64 {
        let (_, _, v, off) = FIELD[i];
        // M. Keller hangs alongside you for a few seconds every lap
        let wobble = if i == 1 { -14.0 + 14.0 * ((self.t / 23.0).sin()) } else { 0.0 };
        off + v * (self.t - GREEN_AT).max(0.0) + wobble
    }

    /// Moves the race on by `dt` seconds and returns what the game would show.
    pub fn step(&mut self, dt: f64) -> Snapshot {
        self.t += dt;
        let n = FIELD.len();
        let dists: Vec<f64> = (0..n).map(|i| self.dist(i)).collect();
        for i in 0..n {
            let laps = (dists[i] / LAP).floor().max(0.0) as i32;
            if laps > self.laps[i] {
                self.last[i] = self.t - self.lap_start[i];
                if self.laps[i] >= 1 && (self.best[i] == 0.0 || self.last[i] < self.best[i]) {
                    self.best[i] = self.last[i];
                }
                self.lap_start[i] = self.t;
                self.laps[i] = laps;
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| dists[*b].partial_cmp(&dists[*a]).unwrap());
        let lead = dists[order[0]];
        let green = self.t >= GREEN_AT;
        let point = |d: f64, lane: f64| -> (V3, [V3; 3]) {
            let a = d.rem_euclid(LAP) / LAP * std::f64::consts::TAU;
            let (rx, rz) = (460.0 + lane, 300.0 + lane);
            // travelling anticlockwise; forward is -z in the car's frame, left is +x
            let (fx, fz) = (-a.sin() * rx, a.cos() * rz);
            let fl = (fx * fx + fz * fz).sqrt();
            let (fx, fz) = (fx / fl, fz / fl);
            let fwd = [fx, 0.0, fz];
            let left = [fz, 0.0, -fx];
            // rows turn local (x left, y up, z back) into world
            let ori = [[left[0], 0.0, -fwd[0]], [0.0, 1.0, 0.0], [left[2], 0.0, -fwd[2]]];
            ([a.cos() * rx, 0.0, a.sin() * rz], ori)
        };
        let mut cars = Vec::new();
        let mut fast = Vec::new();
        for (i, (name, class, v, _)) in FIELD.iter().enumerate() {
            let lane = if i == 1 { -2.4 } else if *class == "Hyper" { 2.6 } else { 0.0 };
            let (pos, ori) = point(dists[i], lane);
            let place = order.iter().position(|x| *x == i).unwrap() as u8 + 1;
            let speed = if green { *v } else { 0.0 };
            cars.push(Car {
                id: 100 + i as i32,
                driver: name.to_string(),
                vehicle: if *class == "Hyper" { "Hypercar #7".into() } else { "GT3 #55".into() },
                class: class.to_string(),
                laps: self.laps[i],
                sector: 1 + (dists[i].rem_euclid(LAP) / LAP * 3.0) as u8,
                lap_dist: dists[i].rem_euclid(LAP),
                best_lap: self.best[i],
                last_lap: self.last[i],
                is_player: i == 0,
                control: if i == 0 { 0 } else { 1 },
                place,
                time_behind_leader: (lead - dists[i]) / v,
                // a Hypercar a lap up shows as a blue flag for you while it's close behind
                flag: if i == 0 && (4..6).any(|h| (0.0..120.0).contains(&(dists[0] - dists[h]).rem_euclid(LAP))) && green { 6 } else { 0 },
                pos,
                ori,
                local_vel: [0.0, 0.0, -speed],
                est_lap_time: LAP / v,
                ..Default::default()
            });
            fast.push((100 + i as i32, pos));
        }
        let my_laps_f = (dists[0] / LAP).max(0.0);
        let fuel = (14.0 - 2.9 * my_laps_f).max(0.0);
        let wear = (1.0 - 0.06 * my_laps_f).max(0.05);
        let temp = if green { 96.0 + 3.5 * my_laps_f.min(6.0) } else { 70.0 };
        let wheel = Wheel { brake_temp: 420.0, pressure: 172.0, temp, wear, flat: false, detached: false };
        let me = &cars[0];
        let telem = Telem {
            id: me.id,
            pos: me.pos,
            ori: me.ori,
            local_vel: me.local_vel,
            lap_number: me.laps,
            fuel,
            fuel_capacity: 20.0,
            water_temp: 92.0,
            oil_temp: 108.0,
            virtual_energy: 0.0,
            wheels: [wheel; 4],
            ..Default::default()
        };
        Snapshot {
            session: Session {
                track: "Demo Speedway".into(),
                session: 10,
                et: self.t,
                end_et: GREEN_AT + 12.0 * 60.0,
                max_laps: i32::MAX,
                lap_dist: LAP,
                phase: if self.t < 3.0 { 3 } else if green { 5 } else { 4 },
                sector_flags: [11; 3],
                in_realtime: true,
                player_name: "You".into(),
                ambient_temp: 21.0,
                track_temp: 29.0,
                ..Default::default()
            },
            cars,
            player: Some(0),
            telem: Some(telem),
            fast_pos: fast,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_we_write_is_what_we_read() {
        let mut race = DemoRace::default();
        let mut s = race.step(0.0);
        for _ in 0..3000 {
            s = race.step(0.05);
        }
        s.session.sector_flags = [11, 1, 11];
        s.session.raining = 0.4;
        s.cars[2].in_pits = true;
        s.cars[2].penalties = 2;
        s.cars[3].driver = "Zoë Müller".into();
        let t = s.telem.as_mut().unwrap();
        t.dent[3] = 2;
        t.track_limits_steps = 3;
        t.wheels[1].flat = true;
        t.virtual_energy = 0.42;
        let back = parse(&encode(&s)).unwrap();
        assert_eq!(back.session, s.session);
        assert_eq!(back.cars, s.cars);
        assert_eq!(back.player, Some(0));
        let (a, b) = (back.telem.unwrap(), s.telem.unwrap());
        assert!((a.wheels[0].temp - b.wheels[0].temp).abs() < 1e-6);
        assert_eq!((a.fuel, a.dent, a.track_limits_steps, a.wheels[1].flat, a.virtual_energy, a.ori), (b.fuel, b.dent, b.track_limits_steps, true, 0.42, b.ori));
        assert_eq!(back.fast_pos, s.fast_pos);
        assert!(parse(&[0u8; 100]).is_none());
        // an empty buffer of the right size is "no session": no cars, no player
        let empty = parse(&vec![0u8; LAYOUT_SIZE]).unwrap();
        assert!(empty.cars.is_empty() && empty.player.is_none() && empty.telem.is_none());
    }

    /// The same offsets the scripts in linux-simracing-utils already use on this file.
    #[test]
    fn offsets_match_the_existing_scripts() {
        let mut race = DemoRace::default();
        let mut s = race.step(0.0);
        for _ in 0..2000 {
            s = race.step(0.05);
        }
        let b = encode(&s);
        let (si, veh) = (1632, 2192);
        assert_eq!(&b[si..si + 13], b"Demo Speedway");
        assert_eq!(i32::from_le_bytes(b[si + 64..si + 68].try_into().unwrap()), 10);
        assert_eq!(f64::from_le_bytes(b[si + 68..si + 76].try_into().unwrap()), s.session.et);
        assert_eq!(i32::from_le_bytes(b[si + 104..si + 108].try_into().unwrap()), 6);
        let o = veh + 584; // second car
        assert_eq!(&b[o + 4..o + 13], b"M. Keller");
        assert_eq!(i16::from_le_bytes(b[o + 100..o + 102].try_into().unwrap()) as i32, s.cars[1].laps);
        assert_eq!(f64::from_le_bytes(b[o + 144..o + 152].try_into().unwrap()), s.cars[1].best_lap);
        assert_eq!(b[o + 199], s.cars[1].place);
        assert_eq!(&b[o + 200..o + 203], b"GT3");
        assert_eq!(b[veh + 196], 1, "the first car is the player");
    }
}
