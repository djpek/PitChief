//! Reads Le Mans Ultimate's built-in shared memory ("LMU_Data").
//!
//! On Windows it's a named file mapping. On Linux the game runs under Proton and
//! linux-simracing-utils (winecarte) mirrors it to /dev/shm/LMU_Data.
//!
//! The layout is LMU's SharedMemoryInterface (pack 4). Offsets below were computed
//! from the field lists and cross-checked against the scripts that already read this
//! file (scoring info at 1632, cars at 2192, 584 bytes each).

pub const SHM_NAME: &str = "LMU_Data";
pub const LAYOUT_SIZE: usize = 324_820;
pub const MAX_VEHICLES: usize = 104;

pub const OFF_SCORING_INFO: usize = 1632;
pub const OFF_VEH_SCORING: usize = OFF_SCORING_INFO + 560;
pub const VEH_SCORING_SIZE: usize = 584;
pub const OFF_TELEMETRY: usize = 128_464;
pub const OFF_TELEM_INFO: usize = OFF_TELEMETRY + 4;
pub const TELEM_SIZE: usize = 1888;
pub const OFF_WHEELS: usize = 848;
pub const WHEEL_SIZE: usize = 260;

pub type V3 = [f64; 3];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub track: String,
    /// 0 test day, 1-4 practice, 5-8 qualifying, 9 warmup, 10-13 race
    pub session: i32,
    pub et: f64,
    pub end_et: f64,
    pub max_laps: i32,
    pub lap_dist: f64,
    /// 0 before session, 1 recon, 2 grid, 3 formation, 4 countdown, 5 green,
    /// 6 full course yellow, 7 stopped, 8 over, 9 paused
    pub phase: u8,
    pub yellow_state: i8,
    pub sector_flags: [u8; 3],
    pub in_realtime: bool,
    pub player_name: String,
    pub raining: f64,
    pub ambient_temp: f64,
    pub track_temp: f64,
    pub wetness: f64,
}

impl Session {
    pub fn is_race(&self) -> bool {
        self.session >= 10
    }
    pub fn is_qualifying(&self) -> bool {
        (5..=8).contains(&self.session)
    }
    pub fn kind(&self) -> &'static str {
        match self.session {
            0 => "Test day",
            1..=4 => "Practice",
            5..=8 => "Qualifying",
            9 => "Warm-up",
            _ => "Race",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Car {
    pub id: i32,
    pub driver: String,
    pub vehicle: String,
    pub class: String,
    pub laps: i32,
    /// 1, 2 or 3
    pub sector: u8,
    /// 0 none, 1 finished, 2 dnf, 3 dq
    pub finish: i8,
    pub lap_dist: f64,
    pub best_lap: f64,
    pub last_lap: f64,
    pub pitstops: i32,
    pub penalties: i32,
    pub is_player: bool,
    /// -1 nobody, 0 local player, 1 local AI, 2 remote, 3 replay
    pub control: i8,
    pub in_pits: bool,
    pub place: u8,
    pub time_behind_leader: f64,
    pub laps_behind_leader: i32,
    pub pos: V3,
    /// m/s in the car's own frame
    pub local_vel: V3,
    pub ori: [V3; 3],
    /// 0 none, 1 request, 2 entering, 3 stopped, 4 exiting
    pub pit_state: u8,
    /// 0 green, 6 blue
    pub flag: u8,
    pub in_garage: bool,
    pub est_lap_time: f64,
}

impl Car {
    pub fn speed(&self) -> f64 {
        (self.local_vel[0].powi(2) + self.local_vel[1].powi(2) + self.local_vel[2].powi(2)).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    /// Celsius
    pub brake_temp: f64,
    /// kPa
    pub pressure: f64,
    /// Celsius, carcass
    pub temp: f64,
    /// 1.0 = new, 0.0 = gone
    pub wear: f64,
    pub flat: bool,
    pub detached: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Telem {
    pub id: i32,
    pub pos: V3,
    pub ori: [V3; 3],
    pub local_vel: V3,
    pub lap_number: i32,
    /// litres
    pub fuel: f64,
    pub fuel_capacity: f64,
    pub water_temp: f64,
    pub oil_temp: f64,
    pub overheating: bool,
    pub dent: [u8; 8],
    pub last_impact_et: f64,
    pub last_impact_mag: f64,
    pub lap_invalidated: bool,
    pub limiter: bool,
    pub track_limits_steps: u8,
    pub virtual_energy: f32,
    pub battery: f64,
    /// front-left, front-right, rear-left, rear-right
    pub wheels: [Wheel; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub session: Session,
    pub cars: Vec<Car>,
    /// index into `cars`
    pub player: Option<usize>,
    /// the player's own car telemetry
    pub telem: Option<Telem>,
    /// every car's position from telemetry (updates faster than scoring)
    pub fast_pos: Vec<(i32, V3)>,
}

impl Snapshot {
    pub fn me(&self) -> Option<&Car> {
        self.player.and_then(|i| self.cars.get(i))
    }
}

pub(crate) struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    pub fn f64(&self, o: usize) -> f64 {
        let v = f64::from_le_bytes(self.0[o..o + 8].try_into().unwrap());
        if v.is_finite() {
            v
        } else {
            0.0
        }
    }
    pub fn f32(&self, o: usize) -> f32 {
        let v = f32::from_le_bytes(self.0[o..o + 4].try_into().unwrap());
        if v.is_finite() {
            v
        } else {
            0.0
        }
    }
    pub fn i32(&self, o: usize) -> i32 {
        i32::from_le_bytes(self.0[o..o + 4].try_into().unwrap())
    }
    pub fn i16(&self, o: usize) -> i16 {
        i16::from_le_bytes(self.0[o..o + 2].try_into().unwrap())
    }
    pub fn u8(&self, o: usize) -> u8 {
        self.0[o]
    }
    pub fn v3(&self, o: usize) -> V3 {
        [self.f64(o), self.f64(o + 8), self.f64(o + 16)]
    }
    pub fn str(&self, o: usize, n: usize) -> String {
        let b = &self.0[o..o + n];
        let end = b.iter().position(|c| *c == 0).unwrap_or(n);
        // names are Windows-1252 / Latin-1
        b[..end].iter().map(|c| *c as char).collect::<String>().trim().to_string()
    }
}

/// Turns the raw bytes of LMU_Data into a snapshot. None if it's too short.
pub fn parse(buf: &[u8]) -> Option<Snapshot> {
    if buf.len() < OFF_TELEM_INFO {
        return None;
    }
    let r = Rd(buf);
    let si = OFF_SCORING_INFO;
    let session = Session {
        track: r.str(si, 64),
        session: r.i32(si + 64),
        et: r.f64(si + 68),
        end_et: r.f64(si + 76),
        max_laps: r.i32(si + 84),
        lap_dist: r.f64(si + 88),
        phase: r.u8(si + 108),
        yellow_state: r.u8(si + 109) as i8,
        sector_flags: [r.u8(si + 110), r.u8(si + 111), r.u8(si + 112)],
        in_realtime: r.u8(si + 115) != 0,
        player_name: r.str(si + 116, 32),
        raining: r.f64(si + 220),
        ambient_temp: r.f64(si + 228),
        track_temp: r.f64(si + 236),
        wetness: r.f64(si + 332),
    };
    let n = (r.i32(si + 104).max(0) as usize).min(MAX_VEHICLES);
    let mut cars = Vec::with_capacity(n);
    let mut player = None;
    for i in 0..n {
        let o = OFF_VEH_SCORING + i * VEH_SCORING_SIZE;
        if o + VEH_SCORING_SIZE > buf.len() {
            break;
        }
        let c = Car {
            id: r.i32(o),
            driver: r.str(o + 4, 32),
            vehicle: r.str(o + 36, 64),
            laps: r.i16(o + 100) as i32,
            // the game counts sectors 1, 2, 0: make that 1, 2, 3
            sector: match r.u8(o + 102) as i8 {
                1 => 1,
                2 => 2,
                _ => 3,
            },
            finish: r.u8(o + 103) as i8,
            lap_dist: r.f64(o + 104),
            best_lap: r.f64(o + 144),
            last_lap: r.f64(o + 168),
            pitstops: r.i16(o + 192) as i32,
            penalties: r.i16(o + 194) as i32,
            is_player: r.u8(o + 196) != 0,
            control: r.u8(o + 197) as i8,
            in_pits: r.u8(o + 198) != 0,
            place: r.u8(o + 199),
            class: r.str(o + 200, 32),
            time_behind_leader: r.f64(o + 244),
            laps_behind_leader: r.i32(o + 252),
            pos: r.v3(o + 264),
            local_vel: r.v3(o + 288),
            ori: [r.v3(o + 336), r.v3(o + 360), r.v3(o + 384)],
            pit_state: r.u8(o + 457),
            flag: r.u8(o + 504),
            in_garage: r.u8(o + 507) != 0,
            est_lap_time: r.f64(o + 472),
        };
        if c.is_player && player.is_none() {
            player = Some(cars.len());
        }
        cars.push(c);
    }
    let mut telem = None;
    let mut fast_pos = Vec::new();
    let active = (r.u8(OFF_TELEMETRY) as usize).min(MAX_VEHICLES);
    let my_id = player.map(|i| cars[i].id);
    for i in 0..active {
        let o = OFF_TELEM_INFO + i * TELEM_SIZE;
        if o + TELEM_SIZE > buf.len() {
            break;
        }
        let id = r.i32(o);
        let pos = r.v3(o + 160);
        fast_pos.push((id, pos));
        if Some(id) == my_id && telem.is_none() {
            let wheel = |k: usize| {
                let w = o + OFF_WHEELS + k * WHEEL_SIZE;
                let kelvin = r.f64(w + 204);
                Wheel {
                    brake_temp: r.f64(w + 24),
                    pressure: r.f64(w + 120),
                    temp: if kelvin > 150.0 { kelvin - 273.15 } else { kelvin },
                    wear: r.f64(w + 152),
                    flat: r.u8(w + 177) != 0,
                    detached: r.u8(w + 178) != 0,
                }
            };
            let mut dent = [0u8; 8];
            dent.copy_from_slice(&buf[o + 544..o + 552]);
            telem = Some(Telem {
                id,
                pos,
                local_vel: r.v3(o + 184),
                ori: [r.v3(o + 232), r.v3(o + 256), r.v3(o + 280)],
                lap_number: r.i32(o + 20),
                fuel: r.f64(o + 524),
                fuel_capacity: r.f64(o + 608),
                water_temp: r.f64(o + 364),
                oil_temp: r.f64(o + 372),
                overheating: r.u8(o + 541) != 0,
                dent,
                last_impact_et: r.f64(o + 552),
                last_impact_mag: r.f64(o + 560),
                lap_invalidated: r.u8(o + 745) != 0,
                limiter: r.u8(o + 748) != 0,
                track_limits_steps: r.u8(o + 767),
                virtual_energy: r.f32(o + 776),
                battery: r.f64(o + 704),
                wheels: [wheel(0), wheel(1), wheel(2), wheel(3)],
            });
        }
    }
    Some(Snapshot { session, cars, player, telem, fast_pos })
}

/// Where the game's data comes from.
pub struct Source {
    path: Option<std::path::PathBuf>,
    buf: Vec<u8>,
    #[cfg(windows)]
    view: Option<win::View>,
}

impl Source {
    /// `path`: read this file instead of the default place (tests, or an unusual setup).
    pub fn new(path: Option<std::path::PathBuf>) -> Self {
        Source {
            path,
            buf: Vec::new(),
            #[cfg(windows)]
            view: None,
        }
    }

    pub fn default_path() -> Option<std::path::PathBuf> {
        if cfg!(target_os = "linux") {
            Some(std::path::PathBuf::from("/dev/shm").join(SHM_NAME))
        } else {
            None
        }
    }

    /// The latest data, or None when the game (or the bridge) isn't running.
    pub fn read(&mut self) -> Option<Snapshot> {
        let path = self.path.clone().or_else(Self::default_path);
        if let Some(p) = path {
            use std::io::Read;
            let mut f = std::fs::File::open(p).ok()?;
            self.buf.clear();
            f.read_to_end(&mut self.buf).ok()?;
            return parse(&self.buf);
        }
        #[cfg(windows)]
        {
            if self.view.is_none() {
                self.view = win::View::open();
            }
            let v = self.view.as_ref()?;
            self.buf.resize(LAYOUT_SIZE, 0);
            v.copy_to(&mut self.buf);
            return parse(&self.buf);
        }
        #[allow(unreachable_code)]
        None
    }
}

#[cfg(windows)]
mod win {
    use super::{LAYOUT_SIZE, SHM_NAME};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Memory::{MapViewOfFile, OpenFileMappingA, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS};

    pub struct View {
        h: HANDLE,
        p: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    // the view is only ever read
    unsafe impl Send for View {}

    impl View {
        pub fn open() -> Option<View> {
            let name = format!("{SHM_NAME}\0");
            unsafe {
                let h = OpenFileMappingA(FILE_MAP_READ, 0, name.as_ptr());
                if h.is_null() {
                    return None;
                }
                let p = MapViewOfFile(h, FILE_MAP_READ, 0, 0, LAYOUT_SIZE);
                if p.Value.is_null() {
                    CloseHandle(h);
                    return None;
                }
                Some(View { h, p })
            }
        }

        pub fn copy_to(&self, out: &mut [u8]) {
            unsafe { std::ptr::copy_nonoverlapping(self.p.Value as *const u8, out.as_mut_ptr(), out.len().min(LAYOUT_SIZE)) }
        }
    }

    impl Drop for View {
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(self.p);
                CloseHandle(self.h);
            }
        }
    }
}
