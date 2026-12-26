//! The spotter: "car left", "car right", "three wide", "clear".
//!
//! Works from every car's telemetry position, turned into your car's own frame
//! (the game's convention: +x is your left, +z is behind you).

use crate::chief::Message;
use crate::lmu::{Snapshot, V3};

/// centre-to-centre distances (metres) that count as "alongside"
const OVERLAP_LONG: f64 = 4.6;
const SIDE_MIN: f64 = 1.0;
const SIDE_MAX: f64 = 4.6;
const HEIGHT_MAX: f64 = 2.5;
/// a car must be there this long before it's called, and gone this long before "clear"
const CALL_AFTER: f64 = 0.12;
const CLEAR_AFTER: f64 = 0.45;
const STILL_THERE_EVERY: f64 = 3.5;
const MIN_SPEED: f64 = 14.0;

#[derive(Default)]
struct Side {
    since: Option<f64>,
    gone_since: Option<f64>,
    called: bool,
}

#[derive(Default)]
pub struct Spotter {
    left: Side,
    right: Side,
    last_call: f64,
}

/// Where `other` is in the frame of a car at `pos` with orientation rows `ori`:
/// (metres to the left, metres up, metres behind).
pub fn to_local(pos: &V3, ori: &[V3; 3], other: &V3) -> V3 {
    let d = [other[0] - pos[0], other[1] - pos[1], other[2] - pos[2]];
    // the rows of `ori` turn local vectors into world ones, so its columns do the reverse
    let col = |k: usize| ori[0][k] * d[0] + ori[1][k] * d[1] + ori[2][k] * d[2];
    [col(0), col(1), col(2)]
}

/// Keeps every other car's position fresh for the spotter.
///
/// LMU's telemetry block is meant to have every car at full rate, but if it only carries
/// your car (or stale positions for the others), the spotter would never see anyone. So a
/// car whose telemetry position isn't moving gets its scoring position instead (5 times a
/// second), carried forward along its velocity until the next update.
#[derive(Default)]
pub struct Positions {
    telem_moved: std::collections::HashMap<i32, (V3, f64)>,
    scoring_moved: std::collections::HashMap<i32, (V3, f64)>,
    /// cars the spotter is tracking: (from telemetry, from scoring)
    pub sources: (usize, usize),
}

impl Positions {
    pub fn fill(&mut self, s: &mut Snapshot, wall: f64) {
        let my_id = s.telem.as_ref().map(|t| t.id);
        let mut live: std::collections::HashMap<i32, V3> = std::collections::HashMap::new();
        for (id, pos) in &s.fast_pos {
            let e = self.telem_moved.entry(*id).or_insert((*pos, -1.0));
            if e.0 != *pos {
                *e = (*pos, wall);
            }
            let real = pos.iter().any(|v| v.abs() > 0.001);
            if real && (Some(*id) == my_id || wall - e.1 < 0.3) {
                live.insert(*id, *pos);
            }
        }
        let (mut from_t, mut from_s) = (0, 0);
        let mut out: Vec<(i32, V3)> = Vec::new();
        for c in &s.cars {
            if let Some(p) = live.get(&c.id) {
                out.push((c.id, *p));
                if Some(c.id) != my_id {
                    from_t += 1;
                }
                continue;
            }
            if Some(c.id) == my_id || c.is_player {
                continue;
            }
            let e = self.scoring_moved.entry(c.id).or_insert((c.pos, wall));
            if e.0 != c.pos {
                *e = (c.pos, wall);
            }
            // world velocity: the orientation rows turn the car's own frame into the world's
            let v = c.local_vel;
            let wv = [0, 1, 2].map(|i| c.ori[i][0] * v[0] + c.ori[i][1] * v[1] + c.ori[i][2] * v[2]);
            let dt = (wall - e.1).clamp(0.0, 0.3);
            out.push((c.id, [c.pos[0] + wv[0] * dt, c.pos[1] + wv[1] * dt, c.pos[2] + wv[2] * dt]));
            from_s += 1;
        }
        // keep the player's own telemetry entry even if scoring doesn't list it
        if let Some(id) = my_id {
            if !out.iter().any(|(i, _)| *i == id) {
                if let Some(p) = live.get(&id) {
                    out.push((id, *p));
                }
            }
        }
        self.sources = (from_t, from_s);
        s.fast_pos = out;
    }
}

fn say(key: &str) -> Message {
    Message { parts: vec![format!("spotter/{key}")], spotter: true, ttl: 1.2, prio: 10 }
}

impl Spotter {
    pub fn reset(&mut self) {
        *self = Spotter::default();
    }

    /// (car on the left, car on the right) right now.
    pub fn alongside(s: &Snapshot, swap_sides: bool) -> (bool, bool) {
        let (Some(me), Some(t)) = (s.me(), s.telem.as_ref()) else { return (false, false) };
        let speed = (t.local_vel[0].powi(2) + t.local_vel[1].powi(2) + t.local_vel[2].powi(2)).sqrt();
        if me.in_pits || me.in_garage || speed < MIN_SPEED {
            return (false, false);
        }
        // a race that hasn't gone green yet: the grid is full of cars alongside
        if s.session.is_race() && s.session.phase < 5 {
            return (false, false);
        }
        let (mut left, mut right) = (false, false);
        for (id, pos) in &s.fast_pos {
            if *id == t.id {
                continue;
            }
            if let Some(c) = s.cars.iter().find(|c| c.id == *id) {
                if c.in_pits || c.in_garage {
                    continue;
                }
            }
            let l = to_local(&t.pos, &t.ori, pos);
            if l[2].abs() < OVERLAP_LONG && l[1].abs() < HEIGHT_MAX && (SIDE_MIN..SIDE_MAX).contains(&l[0].abs()) {
                if (l[0] > 0.0) != swap_sides {
                    left = true;
                } else {
                    right = true;
                }
            }
        }
        (left, right)
    }

    pub fn tick(&mut self, s: &Snapshot, wall: f64, swap_sides: bool) -> Vec<Message> {
        let (l, r) = Self::alongside(s, swap_sides);
        let mut out = Vec::new();
        let mut new_call = [false, false];
        let mut cleared = [false, false];
        for (i, (side, seen)) in [(&mut self.left, l), (&mut self.right, r)].into_iter().enumerate() {
            if seen {
                side.gone_since = None;
                let since = *side.since.get_or_insert(wall);
                if !side.called && wall - since >= CALL_AFTER {
                    side.called = true;
                    new_call[i] = true;
                }
            } else {
                side.since = None;
                let gone = *side.gone_since.get_or_insert(wall);
                if side.called && wall - gone >= CLEAR_AFTER {
                    side.called = false;
                    cleared[i] = true;
                }
            }
        }
        if new_call[0] || new_call[1] {
            out.push(say(if self.left.called && self.right.called {
                "in_the_middle"
            } else if new_call[0] {
                "car_left"
            } else {
                "car_right"
            }));
            self.last_call = wall;
        } else if cleared[0] || cleared[1] {
            out.push(say(if cleared[0] && cleared[1] {
                "clear_all_round"
            } else if cleared[0] {
                "clear_left"
            } else {
                "clear_right"
            }));
            self.last_call = wall;
        } else if (self.left.called || self.right.called) && wall - self.last_call >= STILL_THERE_EVERY {
            out.push(say("still_there"));
            self.last_call = wall;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Telemetry only has our car: the car alongside comes from scoring instead.
    #[test]
    fn spots_cars_known_only_from_scoring() {
        let mut s = world(&[[2.5, 0.0, 0.5]], 30.0);
        let me_id = s.telem.as_ref().unwrap().id;
        s.fast_pos.retain(|(id, _)| *id == me_id);
        s.cars[1].pos = [2.5, 0.0, 0.5];
        s.cars[1].ori = ID;
        assert_eq!(Spotter::alongside(&s, false), (false, false));
        let mut p = Positions::default();
        p.fill(&mut s, 1.0);
        assert_eq!(p.sources, (0, 1));
        assert_eq!(Spotter::alongside(&s, false), (true, false));
    }
    use crate::lmu::{Car, Session, Telem};

    const ID: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn world(others: &[V3], speed: f64) -> Snapshot {
        let mut cars = vec![Car { id: 1, is_player: true, ..Default::default() }];
        let mut fast = vec![(1, [0.0; 3])];
        for (i, p) in others.iter().enumerate() {
            cars.push(Car { id: 10 + i as i32, ..Default::default() });
            fast.push((10 + i as i32, *p));
        }
        Snapshot {
            session: Session { session: 10, phase: 5, in_realtime: true, ..Default::default() },
            cars,
            player: Some(0),
            telem: Some(Telem { id: 1, ori: ID, local_vel: [0.0, 0.0, -speed], ..Default::default() }),
            fast_pos: fast,
        }
    }

    fn keys(m: Vec<Message>) -> Vec<String> {
        m.into_iter().map(|m| m.parts[0].clone()).collect()
    }

    #[test]
    fn local_frame() {
        // a car 2 m along +x and 3 m along +z is 2 m to the left and 3 m behind
        assert_eq!(to_local(&[10.0, 0.0, 10.0], &ID, &[12.0, 0.0, 13.0]), [2.0, 0.0, 3.0]);
        // the car turned a quarter turn: its local x axis points along world z
        let quarter = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let l = to_local(&[0.0; 3], &quarter, &[0.0, 0.0, 2.0]);
        assert!((l[0] - 2.0).abs() < 1e-9 && l[2].abs() < 1e-9);
    }

    #[test]
    fn calls_and_clears() {
        let mut sp = Spotter::default();
        let left = world(&[[2.2, 0.0, 1.0]], 50.0);
        let none = world(&[[2.2, 0.0, 30.0]], 50.0);
        let both = world(&[[2.2, 0.0, 1.0], [-2.4, 0.0, -2.0]], 50.0);
        assert!(sp.tick(&left, 0.0, false).is_empty(), "not called on the very first sighting");
        assert_eq!(keys(sp.tick(&left, 0.2, false)), ["spotter/car_left"]);
        assert!(sp.tick(&left, 1.0, false).is_empty());
        assert_eq!(keys(sp.tick(&left, 3.8, false)), ["spotter/still_there"]);
        // a second car arrives on the right
        sp.tick(&both, 4.0, false);
        assert_eq!(keys(sp.tick(&both, 4.2, false)), ["spotter/in_the_middle"]);
        // the right one drops back
        sp.tick(&left, 4.4, false);
        assert_eq!(keys(sp.tick(&left, 4.9, false)), ["spotter/clear_right"]);
        // a blip of "gone" shorter than the clear delay says nothing
        sp.tick(&none, 5.0, false);
        assert!(sp.tick(&left, 5.2, false).is_empty());
        sp.tick(&none, 5.4, false);
        assert_eq!(keys(sp.tick(&none, 5.9, false)), ["spotter/clear_left"]);
        assert!(sp.tick(&none, 9.9, false).is_empty());
    }

    #[test]
    fn quiet_when_it_should_be() {
        let near = [[2.2, 0.0, 1.0]];
        assert_eq!(Spotter::alongside(&world(&near, 50.0), false), (true, false));
        assert_eq!(Spotter::alongside(&world(&near, 50.0), true), (false, true), "swapped sides");
        assert_eq!(Spotter::alongside(&world(&near, 5.0), false), (false, false), "crawling");
        assert_eq!(Spotter::alongside(&world(&[[0.3, 0.0, 6.0]], 50.0), false), (false, false), "directly behind");
        assert_eq!(Spotter::alongside(&world(&[[2.2, 6.0, 1.0]], 50.0), false), (false, false), "on a bridge above");
        assert_eq!(Spotter::alongside(&world(&[[8.0, 0.0, 1.0]], 50.0), false), (false, false), "other side of the track");
        let mut grid = world(&near, 50.0);
        grid.session.phase = 3;
        assert_eq!(Spotter::alongside(&grid, false), (false, false), "formation lap");
        let mut pit = world(&near, 50.0);
        pit.cars[1].in_pits = true;
        assert_eq!(Spotter::alongside(&pit, false), (false, false), "car in the pit lane");
    }
}
