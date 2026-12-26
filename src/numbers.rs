//! Turns numbers into the voice pack's number phrases ("numbers/1_43", "numbers/point52").

fn n(s: impl std::fmt::Display) -> String {
    format!("numbers/{s}")
}

/// A whole number, 0 to 99 999.
pub fn int(v: u32) -> Vec<String> {
    let v = v.min(99_999);
    let mut out = Vec::new();
    let (th, rest) = (v / 1000, v % 1000);
    if th > 0 {
        out.push(n(th));
        out.push(n(if rest > 0 && rest < 100 { "thousand_and" } else { "thousand" }));
    }
    let (h, r) = (rest / 100, rest % 100);
    if h > 0 {
        out.push(n(h));
        out.push(n(if r > 0 { "hundred_and" } else { "hundred" }));
    }
    if r > 0 || out.is_empty() {
        out.push(n(r));
    }
    out
}

/// A lap time: 103.52 s -> "one forty-three", "point five two".
pub fn lap_time(secs: f64) -> Vec<String> {
    if !(secs > 0.0 && secs < 3600.0) {
        return vec![];
    }
    let hundredths = (secs * 100.0).round() as u64;
    let (whole, frac) = (hundredths / 100, hundredths % 100);
    let (m, s) = (whole / 60, whole % 60);
    let mut out = Vec::new();
    match m {
        0 => out.push(n(s)),
        // the pack has ready-made "1_43" style recordings for one- and two-minute laps
        1 | 2 if s > 0 => out.push(n(format!("{m}_{s:02}"))),
        _ => {
            out.push(n(m));
            out.push(n(match s {
                0 => "zerozero".to_string(),
                1..=9 => format!("0{s}"),
                _ => s.to_string(),
            }));
        }
    }
    out.push(n(format!("point{frac:02}")));
    out
}

/// A gap in seconds, to a tenth: 0.4 -> "point four seconds", 2.3 -> "two point three seconds".
/// None when it rounds to zero.
pub fn gap(secs: f64) -> Option<Vec<String>> {
    if !(secs.is_finite() && secs >= 0.0) {
        return None;
    }
    let tenths = (secs * 10.0).round() as u64;
    let (w, d) = (tenths / 10, tenths % 10);
    match w {
        0 if d == 0 => None,
        0 => Some(vec![n(format!("point{d}seconds"))]),
        1..=9 => Some(vec![n(format!("{w}point{d}seconds"))]),
        _ => {
            let mut v = int(secs.round() as u32);
            v.push(n("seconds"));
            Some(v)
        }
    }
}

/// An amount with one decimal (litres per lap and the like).
pub fn decimal(v: f64) -> Vec<String> {
    if !(v.is_finite() && v >= 0.0) {
        return vec![];
    }
    let tenths = (v * 10.0).round() as u64;
    let (w, d) = (tenths / 10, tenths % 10);
    match w {
        0 => vec![n(format!("0point{d}"))],
        1..=59 => vec![n(format!("{w}point{d}"))],
        _ => int(v.round() as u32),
    }
}

/// Readable text for a phrase key, for the on-screen log.
pub fn readable(key: &str) -> String {
    let Some(k) = key.strip_prefix("numbers/") else {
        return key.rsplit('/').next().unwrap_or(key).replace('_', " ");
    };
    let k = k.strip_suffix("seconds").map(|x| format!("{x} seconds")).unwrap_or_else(|| k.to_string());
    if let Some((m, s)) = k.split_once('_') {
        if m.chars().all(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit()) {
            return format!("{m}:{s}");
        }
    }
    match k.as_str() {
        "zerozero" => ":00".into(),
        _ => k.replace("point", ".").replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(v: Vec<String>) -> String {
        v.iter().map(|s| s.trim_start_matches("numbers/")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn whole_numbers() {
        assert_eq!(j(int(0)), "0");
        assert_eq!(j(int(42)), "42");
        assert_eq!(j(int(100)), "1 hundred");
        assert_eq!(j(int(256)), "2 hundred_and 56");
        assert_eq!(j(int(3004)), "3 thousand_and 4");
        assert_eq!(j(int(12_300)), "12 thousand 3 hundred");
    }

    #[test]
    fn lap_times() {
        assert_eq!(j(lap_time(103.52)), "1_43 point52");
        assert_eq!(j(lap_time(43.058)), "43 point06");
        assert_eq!(j(lap_time(120.0)), "2 zerozero point00");
        assert_eq!(j(lap_time(205.3)), "3 25 point30"); // Le Mans
        assert_eq!(j(lap_time(245.07)), "4 05 point07");
        assert_eq!(j(lap_time(59.999)), "1 zerozero point00");
        assert!(lap_time(0.0).is_empty() && lap_time(-1.0).is_empty() && lap_time(f64::NAN).is_empty());
    }

    #[test]
    fn gaps_and_amounts() {
        assert_eq!(j(gap(0.44).unwrap()), "point4seconds");
        assert_eq!(j(gap(2.34).unwrap()), "2point3seconds");
        assert_eq!(j(gap(9.96).unwrap()), "10 seconds");
        assert_eq!(j(gap(23.2).unwrap()), "23 seconds");
        assert!(gap(0.04).is_none() && gap(-2.0).is_none());
        assert_eq!(j(decimal(2.84)), "2point8");
        assert_eq!(j(decimal(0.3)), "0point3");
        assert_eq!(j(decimal(75.2)), "75");
    }

    #[test]
    fn log_text() {
        assert_eq!(readable("numbers/1_43"), "1:43");
        assert_eq!(readable("numbers/point52"), ".52");
        assert_eq!(readable("numbers/2point3seconds"), "2.3 seconds");
        assert_eq!(readable("fuel/four_laps_fuel"), "four laps fuel");
    }
}
