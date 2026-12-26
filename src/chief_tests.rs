//! The chief's calls, checked against made-up sessions.

use crate::chief::*;
use crate::lmu::*;
use crate::sim::DemoRace;

fn keys(m: &[Message]) -> Vec<String> {
    m.iter().map(|m| m.parts.join(" ")).collect()
}

fn has(log: &[String], needle: &str) -> bool {
    log.iter().any(|l| l.contains(needle))
}

/// Runs the whole demo race (about 12 minutes of game time) through the chief.
#[test]
fn demo_race_from_green_to_empty_tank() {
    let mut chief = Chief::new(Options::default());
    let mut race = DemoRace::default();
    let mut log: Vec<(f64, String)> = Vec::new();
    let mut t = 0.0;
    while t < 330.0 {
        let s = race.step(0.05);
        t += 0.05;
        // through the game's own byte layout, as the real thing would arrive
        let s = parse(&crate::sim::encode(&s)).unwrap();
        for m in chief.tick(&s, t) {
            log.push((t, m.parts.join(" ")));
        }
    }
    let all: Vec<String> = log.iter().map(|(_, k)| k.clone()).collect();
    let at = |needle: &str| log.iter().find(|(_, k)| k.contains(needle)).map(|(t, _)| *t);
    assert!(at("lap_counter/get_ready").unwrap() < 4.0);
    let green = at("lap_counter/green_green_green").unwrap();
    assert!((green - 8.0).abs() < 0.2, "green at {green}");
    // the spotter calls the car that comes alongside and clears it again
    let left = at("spotter/car_left").or(at("spotter/car_right")).expect("spotter call");
    assert!(log.iter().any(|(t, k)| k.starts_with("spotter/clear") && *t > left));
    // lap one: how the start went and where we are
    assert!(has(&all, "position/ok_start") || has(&all, "position/good_start") || has(&all, "position/bad_start"));
    assert!(has(&all, "position/p"));
    // gaps come with a number
    assert!(all.iter().any(|k| k.starts_with("timings/gap_") && k.contains("numbers/")), "{all:#?}");
    // the Hypercars lapping us: multiclass warning and a blue flag
    assert!(has(&all, "multiclass/faster_car"));
    assert!(has(&all, "flags/blue_flag"));
    // 14 litres at 2.9 a lap: the fuel countdown, in order, each once
    let fuel: Vec<&String> = all.iter().filter(|k| k.starts_with("fuel/") && k.contains("lap")).collect();
    assert_eq!(fuel, ["fuel/two_laps_fuel", "fuel/one_lap_fuel"].iter().collect::<Vec<_>>().into_iter().map(|s| *s).map(String::from).collect::<Vec<_>>().iter().collect::<Vec<_>>(), "{all:#?}");
    assert!(has(&all, "fuel/about_to_run_out"));
    assert!(has(&all, "fuel/half_tank_warning"));
    // nothing is repeated back to back, and it isn't a wall of chatter
    for w in all.windows(2) {
        assert!(w[0] != w[1] || w[0].starts_with("spotter/"), "said twice in a row: {}", w[0]);
    }
    let chatter = all.iter().filter(|k| !k.starts_with("spotter/")).count();
    assert!(chatter < 60, "{chatter} calls in 5.5 minutes is too many:\n{all:#?}");
}

fn base(session: i32) -> Snapshot {
    let mk = |id: i32, place: u8, class: &str| Car {
        id,
        driver: format!("Driver {id}"),
        class: class.into(),
        place,
        control: if id == 1 { 0 } else { 2 },
        is_player: id == 1,
        lap_dist: 1000.0 - 40.0 * place as f64,
        local_vel: [0.0, 0.0, -55.0],
        time_behind_leader: 1.5 * (place as f64 - 1.0),
        ..Default::default()
    };
    let cars = vec![mk(1, 2, "GT3"), mk(2, 1, "GT3"), mk(3, 3, "GT3"), mk(4, 4, "GT3")];
    let telem = Telem {
        id: 1,
        fuel: 60.0,
        fuel_capacity: 100.0,
        water_temp: 90.0,
        oil_temp: 100.0,
        ori: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        local_vel: [0.0, 0.0, -55.0],
        wheels: [Wheel { temp: 90.0, wear: 0.95, ..Default::default() }; 4],
        ..Default::default()
    };
    Snapshot {
        session: Session { track: "Test".into(), session, phase: 5, in_realtime: true, lap_dist: 5000.0, sector_flags: [11; 3], ..Default::default() },
        fast_pos: cars.iter().map(|c| (c.id, [c.id as f64 * 500.0, 0.0, 0.0])).collect(),
        cars,
        player: Some(0),
        telem: Some(telem),
    }
}

#[test]
fn qualifying_lap_times() {
    let mut c = Chief::new(Options::default());
    let mut s = base(5);
    assert!(c.tick(&s, 0.0).is_empty());
    // first timed lap: 1:43.52, nobody else has a time
    s.cars[0].laps = 1;
    s.cars[0].last_lap = 103.52;
    s.cars[0].best_lap = 103.52;
    assert_eq!(keys(&c.tick(&s, 1.0)), ["lap_times/time_intro numbers/1_43 numbers/point52"]);
    // an invalid lap says nothing
    s.cars[0].laps = 2;
    s.cars[0].last_lap = -1.0;
    assert!(c.tick(&s, 2.0).is_empty());
    // a personal best that isn't the fastest in class
    s.cars[1].best_lap = 101.0;
    s.cars[0].laps = 3;
    s.cars[0].last_lap = 102.9;
    s.cars[0].best_lap = 102.9;
    assert_eq!(keys(&c.tick(&s, 3.0)), ["lap_times/personal_best lap_times/time_intro numbers/1_42 numbers/point90"]);
    // fastest of all
    s.cars[0].laps = 4;
    s.cars[0].last_lap = 100.4;
    s.cars[0].best_lap = 100.4;
    assert_eq!(keys(&c.tick(&s, 4.0)), ["lap_times/quickest_overall lap_times/time_intro numbers/1_40 numbers/point40"]);
    // session over: on pole
    s.session.phase = 8;
    s.cars[0].place = 1;
    s.cars[1].place = 2;
    assert_eq!(keys(&c.tick(&s, 5.0)), ["lap_counter/end_of_session_pole|lap_counter/end_of_session"]);
    assert!(c.tick(&s, 6.0).is_empty());
    assert_eq!(c.tick(&s, 6.0).len(), 0);
    let m = Message { parts: vec!["lap_times/time_intro".into(), "numbers/1_43".into(), "numbers/point52".into()], spotter: false, ttl: 1.0, prio: 1 };
    assert_eq!(m.text(), "time intro 1:43.52");
}

#[test]
fn flags_penalties_and_damage() {
    let mut c = Chief::new(Options::default());
    let mut s = base(10);
    c.tick(&s, 0.0);
    // yellow in sector 2, then clear
    s.session.sector_flags = [11, 11, 1];
    assert_eq!(keys(&c.tick(&s, 1.0)), ["flags/yellow_flag_sector_2|flags/yellow_flag"]);
    assert!(c.tick(&s, 2.0).is_empty());
    s.session.sector_flags = [11; 3];
    assert_eq!(keys(&c.tick(&s, 3.0)), ["flags/local_yellow_clear"]);
    // full course yellow and back to green
    s.session.phase = 6;
    assert!(keys(&c.tick(&s, 4.0))[0].starts_with("flags/fc_yellow"));
    s.session.phase = 5;
    assert_eq!(keys(&c.tick(&s, 5.0)), ["lap_counter/green_green_green"]);
    // blue flag: once, not every tick, and again only after a while
    s.cars[0].flag = 6;
    assert_eq!(keys(&c.tick(&s, 6.0)), ["flags/blue_flag"]);
    s.cars[0].flag = 0;
    c.tick(&s, 7.0);
    s.cars[0].flag = 6;
    assert!(c.tick(&s, 8.0).is_empty());
    s.cars[0].flag = 0;
    // track limits, then a penalty
    s.telem.as_mut().unwrap().track_limits_steps = 1;
    assert_eq!(keys(&c.tick(&s, 40.0)), ["penalties/cut_track_in_race"]);
    s.cars[0].penalties = 1;
    assert_eq!(keys(&c.tick(&s, 41.0)), ["penalties/you_have_a_penalty"]);
    // contact, a puncture, an overheating engine
    s.telem.as_mut().unwrap().dent[0] = 1;
    assert_eq!(keys(&c.tick(&s, 42.0)), ["damage_reporting/minor_aero_damage"]);
    s.telem.as_mut().unwrap().dent[5] = 2;
    s.telem.as_mut().unwrap().wheels[3].flat = true;
    assert_eq!(keys(&c.tick(&s, 43.0)), ["damage_reporting/severe_aero_damage", "damage_reporting/right_rear_puncture"]);
    s.telem.as_mut().unwrap().overheating = true;
    assert_eq!(keys(&c.tick(&s, 44.0)), ["engine_monitor/hot_water"]);
    assert!(c.tick(&s, 45.0).is_empty(), "not nagged every tick");
    // rain
    s.session.raining = 0.5;
    assert_eq!(keys(&c.tick(&s, 46.0)), ["conditions/seeing_some_rain"]);
    s.session.raining = 0.0;
    assert_eq!(keys(&c.tick(&s, 47.0)), ["conditions/stopped_raining"]);
    // everything can be switched off
    let mut quiet = Chief::new(Options { flags: false, penalties: false, damage: false, weather: false, spotter: false, ..Default::default() });
    let mut s = base(10);
    quiet.tick(&s, 0.0);
    s.session.sector_flags = [1; 3];
    s.cars[0].flag = 6;
    s.cars[0].penalties = 3;
    s.session.raining = 1.0;
    s.telem.as_mut().unwrap().dent = [2; 8];
    assert!(quiet.tick(&s, 1.0).is_empty());
}

#[test]
fn race_clock_finish_and_pit_exit() {
    let mut c = Chief::new(Options::default());
    let mut s = base(10);
    s.session.end_et = 3600.0;
    s.session.max_laps = i32::MAX;
    s.session.et = 3600.0 - 301.0;
    c.tick(&s, 0.0);
    s.session.et += 2.0;
    assert_eq!(keys(&c.tick(&s, 2.0)), ["race_time/five_minutes_left_podium|race_time/five_minutes_left"]);
    s.session.et += 2.0;
    assert!(c.tick(&s, 4.0).is_empty());
    // joining a session late doesn't replay old marks
    let mut late = Chief::new(Options::default());
    let mut s2 = base(10);
    s2.session.end_et = 3600.0;
    s2.session.max_laps = i32::MAX;
    s2.session.et = 3500.0;
    assert!(late.tick(&s2, 0.0).is_empty());
    // leaving the pits with a car bearing down
    s.cars[0].in_pits = true;
    s.cars[0].local_vel = [0.0, 0.0, -20.0];
    s.telem.as_mut().unwrap().local_vel = [0.0, 0.0, -20.0];
    c.tick(&s, 5.0);
    s.cars[0].in_pits = false;
    s.cars[2].lap_dist = s.cars[0].lap_dist - 100.0;
    assert_eq!(keys(&c.tick(&s, 6.0)), ["push_now/pits_exit_traffic_behind"]);
    s.cars[0].in_pits = true;
    c.tick(&s, 7.0);
    s.cars[0].in_pits = false;
    s.cars[2].lap_dist = s.cars[0].lap_dist + 300.0;
    s.cars[3].lap_dist = s.cars[0].lap_dist + 300.0;
    s.cars[1].lap_dist = s.cars[0].lap_dist + 300.0;
    assert_eq!(keys(&c.tick(&s, 8.0)), ["push_now/pits_exit_clear"]);
    // the flag: second in class is a podium
    s.cars[0].finish = 1;
    assert_eq!(keys(&c.tick(&s, 9.0)), ["lap_counter/podium_finish"]);
    assert!(c.tick(&s, 10.0).is_empty());
    // nothing at all while watching a replay or with the AI driving
    let mut r = Chief::new(Options::default());
    let mut s3 = base(10);
    s3.session.in_realtime = false;
    s3.cars[0].flag = 6;
    assert!(r.tick(&s3, 0.0).is_empty());
    s3.session.in_realtime = true;
    s3.cars[0].control = 1;
    assert!(r.tick(&s3, 1.0).is_empty());
}

#[test]
fn tyres_and_lap_count_races() {
    let mut c = Chief::new(Options { gaps: false, position: false, lap_times: false, ..Default::default() });
    let mut s = base(10);
    s.session.max_laps = 10;
    c.tick(&s, 0.0);
    let mut lap = |c: &mut Chief, s: &mut Snapshot, n: i32, wall: f64| {
        s.cars[0].laps = n;
        s.cars[1].laps = n;
        s.cars[0].last_lap = 100.0;
        keys(&c.tick(s, wall))
    };
    assert!(lap(&mut c, &mut s, 1, 1.0).is_empty());
    // fronts overheating, noticed at the end of lap 2
    s.telem.as_mut().unwrap().wheels[0].temp = 115.0;
    s.telem.as_mut().unwrap().wheels[1].temp = 113.0;
    assert_eq!(lap(&mut c, &mut s, 2, 2.0), ["tyre_monitor/hot_front_tyres"]);
    assert!(lap(&mut c, &mut s, 3, 3.0).is_empty());
    // back to normal, and the rears have some wear on them
    for w in s.telem.as_mut().unwrap().wheels.iter_mut() {
        w.temp = 92.0;
    }
    s.telem.as_mut().unwrap().wheels[2].wear = 0.45;
    s.telem.as_mut().unwrap().wheels[3].wear = 0.6;
    assert_eq!(lap(&mut c, &mut s, 4, 4.0), ["tyre_monitor/good_tyre_temps", "tyre_monitor/worn_rears"]);
    // half distance of a 10 lap race
    assert_eq!(lap(&mut c, &mut s, 5, 5.0), ["race_time/half_way"]);
    assert!(lap(&mut c, &mut s, 6, 6.0).is_empty(), "wear isn't repeated");
    assert!(lap(&mut c, &mut s, 7, 7.0).is_empty());
    assert_eq!(lap(&mut c, &mut s, 8, 8.0), ["lap_counter/two_to_go_top_three|lap_counter/two_to_go"]);
    assert_eq!(lap(&mut c, &mut s, 9, 9.0), ["race_time/last_lap_top_three|race_time/last_lap"]);
}

#[test]
fn log_text_reads_naturally() {
    use crate::chief::Message;
    let m = |parts: &[&str]| Message { parts: parts.iter().map(|s| s.to_string()).collect(), spotter: false, ttl: 1.0, prio: 1 }.text();
    assert_eq!(m(&["timings/gap_behind_increasing", "numbers/point9seconds"]), "gap behind increasing 0.9 seconds");
    assert_eq!(m(&["timings/gap_in_front_is_now", "numbers/1point2seconds"]), "gap in front is now 1.2 seconds");
}

/// Questions on the radio, asked part-way through the demo race.
#[test]
fn answers_questions_mid_race() {
    use crate::ask::{parse, Question};
    let mut chief = Chief::new(Options::default());
    let mut race = DemoRace::default();
    let mut s = race.step(0.05);
    let mut t = 0.0;
    while t < 120.0 {
        s = parse_snap(&race.step(0.05));
        t += 0.05;
        chief.tick(&s, t);
    }
    let ask = |q: &str| chief.answer(parse(q), &s).parts.join(" ");
    let fuel = ask("how's my fuel");
    assert!(fuel.starts_with("fuel/we_estimate numbers/") && fuel.contains("fuel/laps_remaining"), "{fuel}");
    assert!(fuel.ends_with("fuel/litres_remaining"), "{fuel}");
    let pos = ask("what position am I");
    assert!(pos.starts_with("position/p") || pos.starts_with("position/leading"), "{pos}");
    let gaps = ask("what are the gaps");
    assert!(gaps.contains("timings/gap_in_front_is_now") || gaps.contains("timings/gap_behind_is_now"), "{gaps}");
    assert!(ask("last lap time").starts_with("lap_times/time_intro numbers/"));
    assert!(ask("best lap").starts_with("lap_times/time_intro numbers/"));
    let left = ask("how long is left");
    assert!(left.ends_with("race_time/remaining") || left.ends_with("race_time/laps_remaining") || left.contains("last_lap") || left.contains("less_than"), "{left}");
    assert!(ask("tyre temps").starts_with("tyre_monitor/"));
    assert!(ask("how are my tyres").starts_with("tyre_monitor/"));
    assert!(ask("any damage").starts_with("damage_reporting/"));
    assert_eq!(ask("radio check"), "radio_check/test|acknowledge/radio_check");
    assert_eq!(ask("purple monkey"), "acknowledge/didnt_understand");
    // straight out of the pits there's no average yet
    let fresh = Chief::new(Options::default());
    assert_eq!(fresh.answer(Question::Fuel, &base(10)).parts[0], "fuel/not_enough_laps_for_average");
    // readable in the window's log
    assert!(chief.answer(Question::Fuel, &s).text().contains("laps remaining"));
}

fn parse_snap(s: &Snapshot) -> Snapshot {
    parse(&crate::sim::encode(s)).unwrap()
}
