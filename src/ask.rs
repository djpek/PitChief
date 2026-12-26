//! Questions you can ask the chief, worked out from what speech-to-text heard.
//! Loose on purpose: whisper mishears, and nobody remembers exact phrasings mid-race.

/// What the window shows about asking.
#[derive(Clone, Debug, Default)]
pub struct ListenState {
    pub button_connected: bool,
    pub listening: bool,
    pub working: String,
    /// the last thing heard, and what it was taken as
    pub heard: String,
    pub understood: String,
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Fuel,
    Gaps,
    GapAhead,
    GapBehind,
    Position,
    LastLap,
    BestLap,
    TimeLeft,
    Tyres,
    TyreTemps,
    Damage,
    RadioCheck,
    Unknown,
}

impl Question {
    pub fn label(&self) -> &'static str {
        match self {
            Question::Fuel => "fuel",
            Question::Gaps => "gaps",
            Question::GapAhead => "gap ahead",
            Question::GapBehind => "gap behind",
            Question::Position => "position",
            Question::LastLap => "last lap",
            Question::BestLap => "best lap",
            Question::TimeLeft => "time left",
            Question::Tyres => "tyres",
            Question::TyreTemps => "tyre temperatures",
            Question::Damage => "damage",
            Question::RadioCheck => "radio check",
            Question::Unknown => "didn't understand",
        }
    }
}

/// What people ask, for the help text in the window.
pub const EXAMPLES: &[&str] = &[
    "how's my fuel?",
    "what are the gaps? / gap ahead / gap behind",
    "what position am I?",
    "what was my last lap? / best lap",
    "how long's left? / how many laps left?",
    "how are my tyres? / tyre temps",
    "any damage?",
    "radio check",
    "what's the fastest lap of Matos? / Matos's last lap",
    "where's Matos? / gap to Matos",
];

/// Words that are part of asking, not a driver's name.
const NOT_NAMES: &[&str] = &[
    "what", "whats", "what's", "was", "is", "are", "the", "a", "an", "of", "for", "by", "to", "from", "on", "in", "at", "did", "does", "do",
    "how", "hows", "how's", "has", "had", "have", "his", "her", "their", "my", "me", "i", "i'm", "im", "am", "you", "your", "can", "tell",
    "give", "please", "who", "whos", "who's", "where", "wheres", "where's", "s", "and", "car", "driver", "guy", "that", "this", "now",
    "lap", "laps", "time", "times", "laptime", "best", "fastest", "quickest", "last", "previous", "personal", "gap", "gaps", "ahead",
    "behind", "front", "back", "position", "place", "p", "pace", "between", "him", "us", "me", "current", "currently", "doing", "running",
    "set", "get", "got", "ok", "okay", "hey", "chief", "um", "uh", "so", "just",
];

/// A question about someone else ("what's the fastest lap of Matos"): the words left
/// over once the asking words are taken out. Empty when it's about you.
pub fn name_words(text: &str) -> Vec<String> {
    let t: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    t.split_whitespace()
        .map(|w| w.trim_end_matches("'s").trim_end_matches('\'').to_string())
        .filter(|w| w.len() >= 3 && !NOT_NAMES.contains(&w.as_str()) && !w.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// How well a heard word matches a driver's name (higher is better, 0 = no match).
fn word_score(heard: &str, name_part: &str) -> u32 {
    if heard == name_part {
        return 100;
    }
    if name_part.len() >= 4 && (name_part.starts_with(heard) || heard.starts_with(name_part)) && heard.len().min(name_part.len()) >= 4 {
        return 80;
    }
    let d = edit_distance(heard, name_part);
    let allowed = if name_part.len() <= 5 { 1 } else { 2 };
    if d <= allowed {
        return 70 - 10 * d as u32;
    }
    0
}

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let c = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + c);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The driver (index into `names`) the heard words best match, if any match well.
pub fn find_driver(words: &[String], names: &[&str]) -> Option<usize> {
    let mut best: Option<(usize, u32)> = None;
    for (i, n) in names.iter().enumerate() {
        let parts: Vec<String> = n.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|p| p.len() >= 2).map(str::to_string).collect();
        let score: u32 = words.iter().map(|w| parts.iter().map(|p| word_score(w, p)).max().unwrap_or(0)).sum();
        if score > 0 && best.map(|(_, b)| score > b).unwrap_or(true) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| i)
}

/// The part of a driver's name the voice pack might have recorded: the surname.
pub fn surname(name: &str) -> String {
    name.split_whitespace().last().unwrap_or(name).to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '\'').collect()
}

pub fn parse(text: &str) -> Question {
    let t: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    let words: Vec<&str> = t.split_whitespace().collect();
    let has = |w: &str| words.iter().any(|x| *x == w);
    let any = |ws: &[&str]| ws.iter().any(|w| has(w));
    let phrase = |p: &str| format!(" {} ", words.join(" ")).contains(&format!(" {p} "));

    if phrase("radio check") || phrase("can you hear me") || phrase("you hear me") {
        return Question::RadioCheck;
    }
    if any(&["fuel", "fuels", "petrol", "gas", "energy", "litres", "liters", "tank"]) {
        return Question::Fuel;
    }
    if any(&["damage", "damaged", "broken", "aero", "suspension"]) {
        return Question::Damage;
    }
    if any(&["tyre", "tyres", "tire", "tires", "rubber", "wear", "temps", "temperatures"]) {
        return if any(&["temp", "temps", "temperature", "temperatures", "hot", "cold"]) { Question::TyreTemps } else { Question::Tyres };
    }
    if any(&["gap", "gaps", "ahead", "front", "behind", "interval", "intervals"]) {
        let front = any(&["ahead", "front", "infront"]);
        let back = any(&["behind", "back"]);
        return match (front, back) {
            (true, false) => Question::GapAhead,
            (false, true) => Question::GapBehind,
            _ => Question::Gaps,
        };
    }
    if any(&["position", "place", "positions", "p"]) || phrase("where am i") || phrase("where are we") {
        return Question::Position;
    }
    if any(&["best", "fastest", "quickest", "pb"]) && any(&["lap", "laps", "time"]) {
        return Question::BestLap;
    }
    if any(&["last", "previous"]) && any(&["lap", "time"]) || phrase("lap time") {
        return Question::LastLap;
    }
    if any(&["left", "remaining", "long", "laps", "time", "minutes", "clock", "finish", "end"]) {
        return Question::TimeLeft;
    }
    Question::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_drivers_by_name() {
        assert_eq!(name_words("what's the fastest lap of Matos"), vec!["matos"]);
        assert_eq!(name_words("what was Matos's last lap?"), vec!["matos"]);
        assert!(name_words("how's my fuel").contains(&"fuel".to_string())); // not a name, but no driver will match it
        assert!(name_words("what's my best lap").is_empty());
        let names = ["Joao Matos", "Kevin Smith", "Ana Matias", "Sam Taylor"];
        assert_eq!(find_driver(&["matos".into()], &names), Some(0));
        assert_eq!(find_driver(&["mattos".into()], &names), Some(0)); // whisper's spelling
        assert_eq!(find_driver(&["smyth".into()], &names), Some(1));
        assert_eq!(find_driver(&["fuel".into()], &names), None);
        assert_eq!(surname("Joao Matos"), "matos");
    }

    #[test]
    fn common_questions() {
        let cases = [
            ("How's my fuel?", Question::Fuel),
            ("how much fuel have I got", Question::Fuel),
            ("Fuel.", Question::Fuel),
            ("what are the gaps", Question::Gaps),
            ("What's the gap ahead?", Question::GapAhead),
            ("gap to the car in front", Question::GapAhead),
            ("who's behind me, what's the gap", Question::GapBehind),
            ("What position am I in?", Question::Position),
            ("where am I", Question::Position),
            ("what was my last lap", Question::LastLap),
            ("lap time?", Question::LastLap),
            ("what's my best lap", Question::BestLap),
            ("How long's left?", Question::TimeLeft),
            ("how many laps left", Question::TimeLeft),
            ("time remaining", Question::TimeLeft),
            ("how are my tyres", Question::Tyres),
            ("How are my tires?", Question::Tyres),
            ("tyre temps", Question::TyreTemps),
            ("any damage?", Question::Damage),
            ("Radio check.", Question::RadioCheck),
            ("can you hear me", Question::RadioCheck),
            ("banana", Question::Unknown),
            ("what's the fastest lap of matos", Question::BestLap),
            ("what was matos's last lap", Question::LastLap),
            ("gap to matos", Question::Gaps),
            ("", Question::Unknown),
        ];
        for (q, want) in cases {
            assert_eq!(parse(q), want, "{q}");
        }
    }
}
