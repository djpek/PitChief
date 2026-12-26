//! The window.

use crate::audio::{self, AudioDevice};
use crate::runtime::{Live, Runtime};
use crate::voice::VoiceStatus;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const BG: Color32 = Color32::from_rgb(0x12, 0x15, 0x1a);
const BG2: Color32 = Color32::from_rgb(0x26, 0x24, 0x2c);
const CARD: Color32 = Color32::from_rgb(0x26, 0x29, 0x31);
const TEXT: Color32 = Color32::from_rgb(0xf4, 0xf5, 0xf8);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0xa9, 0x4d);
const ACCENT_D: Color32 = Color32::from_rgb(0x2a, 0x17, 0x04);
const GOOD: Color32 = Color32::from_rgb(0x5e, 0xe3, 0x9a);
const WARN: Color32 = Color32::from_rgb(0xf5, 0xc4, 0x51);
const BAD: Color32 = Color32::from_rgb(0xff, 0x7b, 0x7b);
const BLUE: Color32 = Color32::from_rgb(0x6c, 0xc4, 0xf5);

fn mix(base: Color32, c: Color32, a: u8) -> Color32 {
    let t = a as f32 / 255.0;
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(base.r(), c.r()), f(base.g(), c.g()), f(base.b(), c.b()))
}
fn muted() -> Color32 {
    mix(CARD, Color32::from_rgb(235, 238, 246), 0xb8)
}
fn faint() -> Color32 {
    mix(CARD, Color32::from_rgb(235, 238, 246), 0x80)
}
fn white(a: u8) -> Color32 {
    mix(CARD, Color32::WHITE, a)
}
fn black(a: u8) -> Color32 {
    mix(CARD, Color32::BLACK, a)
}
fn tint(c: Color32, a: u8) -> Color32 {
    mix(CARD, c, a)
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub struct PitChiefUi {
    rt: Arc<Runtime>,
    outputs: Vec<AudioDevice>,
    outputs_at: Option<Instant>,
    pack_edit: String,
    dirty: bool,
    last_save: Instant,
    applied_top: Option<bool>,
    /// waiting for a wheel button press to become the talk button
    picking: Arc<std::sync::atomic::AtomicBool>,
    mics: Vec<(String, String)>,
    mics_at: Option<Instant>,
}

fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [("sn-regular", &include_bytes!("../assets/SNPro-Regular.ttf")[..]), ("sn-semi", &include_bytes!("../assets/SNPro-SemiBold.ttf")[..]), ("sn-bold", &include_bytes!("../assets/SNPro-Bold.ttf")[..])] {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (fam, first) in [(FontFamily::Proportional, "sn-regular"), (FontFamily::Name("semi".into()), "sn-semi"), (FontFamily::Name("bold".into()), "sn-bold")] {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        f.families.insert(fam, v);
    }
    ctx.set_fonts(f);
}

fn style(ctx: &egui::Context) {
    let mut st = (*ctx.style()).clone();
    st.visuals = egui::Visuals::dark();
    st.visuals.override_text_color = Some(TEXT);
    st.visuals.panel_fill = BG;
    st.visuals.window_fill = Color32::from_rgb(0x1c, 0x1f, 0x26);
    st.visuals.selection.bg_fill = tint(ACCENT, 0x70);
    st.visuals.extreme_bg_color = black(0x40);
    st.visuals.widgets.inactive.bg_fill = white(0x26);
    st.visuals.widgets.inactive.weak_bg_fill = white(0x14);
    st.visuals.widgets.hovered.bg_fill = white(0x3a);
    st.visuals.widgets.hovered.weak_bg_fill = white(0x26);
    st.visuals.widgets.active.weak_bg_fill = white(0x30);
    for w in [&mut st.visuals.widgets.inactive, &mut st.visuals.widgets.hovered, &mut st.visuals.widgets.active, &mut st.visuals.widgets.noninteractive, &mut st.visuals.widgets.open] {
        w.corner_radius = CornerRadius::same(10);
        w.bg_stroke = Stroke::new(1.0_f32, white(0x1c));
        w.fg_stroke = Stroke::new(1.0_f32, TEXT);
    }
    st.spacing.item_spacing = vec2(8.0, 8.0);
    st.spacing.interact_size.y = 26.0;
    st.spacing.scroll.floating = true;
    st.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
    st.text_styles.insert(egui::TextStyle::Button, semi(14.5));
    st.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.5));
    ctx.set_style(st);
}

// ---------- building blocks ----------

fn card(ui: &mut Ui, title: &str, trailing: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, white(0x24)))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::same(18))
        .shadow(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_rgba_unmultiplied(0, 0, 0, 0x50) })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(4.0, 18.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, ACCENT);
                ui.label(RichText::new(title).font(semi(17.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), trailing);
            });
            ui.add_space(4.0);
            body(ui);
        });
    ui.add_space(6.0);
}

fn caption(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(12.5).color(muted()));
}

fn section(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s.to_uppercase()).font(semi(11.5)).color(faint()).extra_letter_spacing(0.6));
}

fn pill(ui: &mut Ui, s: &str, c: Color32) {
    egui::Frame::new().fill(tint(c, 0x30)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, c);
            ui.label(RichText::new(s).size(12.5).color(c));
        });
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Primary,
    Soft,
    Danger,
}

fn button(ui: &mut Ui, label: &str, kind: Btn, full: bool) -> egui::Response {
    let (bg, fg) = match kind {
        Btn::Primary => (ACCENT, ACCENT_D),
        Btn::Soft => (white(0x1c), TEXT),
        Btn::Danger => (tint(BAD, 0x38), BAD),
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), semi(14.5), fg);
    let w = if full { ui.available_width() } else { galley.size().x + 32.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    let fill = mix(bg, Color32::WHITE, (t * if kind == Btn::Primary { 50.0 } else { 26.0 }) as u8);
    let rect = if resp.is_pointer_button_down_on() { rect.shrink(1.0) } else { rect };
    ui.painter().rect_filled(rect, 19.0, fill);
    if kind == Btn::Soft {
        ui.painter().rect_stroke(rect, 19.0, Stroke::new(1.0_f32, white(0x1c)), StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// On / off switch row; returns true when it was flipped.
fn switch_row(ui: &mut Ui, label: &str, help: &str, on: &mut bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(semi(14.5)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
            let t = ui.ctx().animate_bool(resp.id, *on);
            ui.painter().rect_filled(rect, 12.0, mix(white(0x26), ACCENT, (t * 255.0) as u8));
            let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
            ui.painter().circle_filled(pos2(x, rect.center().y), 9.0, Color32::WHITE);
            clicked = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        });
    });
    if !help.is_empty() {
        caption(ui, help);
    }
    if clicked {
        *on = !*on;
    }
    clicked
}

fn slider(ui: &mut Ui, name: &str, value: &str, v: &mut i32, lo: i32, hi: i32) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(semi(14.5)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(value).font(semi(14.0)).color(ACCENT)));
    });
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.left() + 9.0, rect.center().y - 2.0), pos2(rect.right() - 9.0, rect.center().y + 2.0));
    let mut changed = false;
    if let (true, Some(p)) = (resp.dragged() || resp.clicked(), resp.interact_pointer_pos()) {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let nv = (lo as f32 + t * (hi - lo) as f32).round() as i32;
        changed = nv != *v;
        *v = nv;
    }
    let t = ((*v - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0);
    let x = track.left() + t * track.width();
    ui.painter().rect_filled(track, 2.0, white(0x26));
    ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(x, track.bottom())), 2.0, ACCENT);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, ACCENT);
    ui.painter().circle_filled(pos2(x, rect.center().y), 3.0, Color32::WHITE);
    changed
}

fn stat(ui: &mut Ui, label: &str, value: &str, c: Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(RichText::new(label.to_uppercase()).font(semi(10.5)).color(faint()).extra_letter_spacing(0.5));
        ui.label(RichText::new(value).font(bold(20.0)).color(c));
    });
}

fn lap(t: f64) -> String {
    if t > 0.0 {
        format!("{}:{:06.3}", (t / 60.0) as u32, t % 60.0)
    } else {
        "-".into()
    }
}

impl PitChiefUi {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: Arc<Runtime>) -> Self {
        fonts(&cc.egui_ctx);
        style(&cc.egui_ctx);
        let pack_edit = rt.settings.lock().unwrap().sound_pack.clone();
        PitChiefUi { rt, outputs: vec![], outputs_at: None, pack_edit, dirty: false, last_save: Instant::now(), applied_top: None, picking: Arc::new(std::sync::atomic::AtomicBool::new(false)), mics: vec![], mics_at: None }
    }

    fn header(&mut self, ui: &mut Ui, live: &Live) {
        ui.horizontal(|ui| {
            // a little pit board for a logo
            let (r, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
            ui.painter().rect_filled(r, 12.0, ACCENT);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "P1", bold(20.0), ACCENT_D);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("PitChief").font(bold(22.0)));
                ui.label(RichText::new("Crew chief and spotter for Le Mans Ultimate").size(13.0).color(muted()));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if live.demo {
                    pill(ui, "Demo race", BLUE);
                } else if live.driving {
                    pill(ui, "On track", GOOD);
                } else if live.connected {
                    pill(ui, "LMU found", WARN);
                } else {
                    pill(ui, "Waiting for LMU", faint());
                }
            });
        });
        ui.add_space(8.0);
    }

    fn session_card(&mut self, ui: &mut Ui, live: &Live) {
        card(
            ui,
            "Session",
            |ui| {
                if live.driving {
                    pill(ui, &live.session, ACCENT);
                }
            },
            |ui| {
                if !live.connected {
                    caption(ui, if cfg!(target_os = "linux") { "Can't see the game's data yet. Start Le Mans Ultimate; on Linux the data arrives through linux-simracing-utils (it appears as /dev/shm/LMU_Data)." } else { "Can't see the game's data yet. Start Le Mans Ultimate." });
                    return;
                }
                if !live.driving {
                    caption(ui, "Le Mans Ultimate is running. The chief starts talking once you're in the car.");
                    return;
                }
                ui.label(RichText::new(&live.track).font(semi(16.0)));
                ui.add_space(2.0);
                ui.columns(4, |c| {
                    stat(&mut c[0], if live.class.is_empty() { "Position".to_string() } else { format!("{} position", live.class) }.as_str(), &format!("P{} / {}", live.place, live.class_cars.max(1)), TEXT);
                    stat(&mut c[1], "Laps", &live.laps.to_string(), TEXT);
                    stat(&mut c[2], "Last lap", &lap(live.last_lap), TEXT);
                    stat(&mut c[3], "Best lap", &lap(live.best_lap), GOOD);
                });
                ui.add_space(4.0);
                ui.columns(4, |c| {
                    stat(&mut c[0], "Fuel", &format!("{:.1} L", live.fuel), TEXT);
                    stat(&mut c[1], "Per lap", &live.fuel_per_lap.map(|f| format!("{f:.2} L")).unwrap_or_else(|| "-".into()), TEXT);
                    let (txt, col) = match live.fuel_laps {
                        Some(l) => (format!("{l:.1}"), if l < 2.0 { BAD } else if l < 4.0 { WARN } else { TEXT }),
                        None => ("-".into(), TEXT),
                    };
                    stat(&mut c[2], "Laps of fuel", &txt, col);
                    // spotter lights
                    let ui = &mut c[3];
                    ui.label(RichText::new("SPOTTER").font(semi(10.5)).color(faint()).extra_letter_spacing(0.5));
                    ui.horizontal(|ui| {
                        for (on, label) in [(live.car_left, "L"), (live.car_right, "R")] {
                            let (r, _) = ui.allocate_exact_size(vec2(30.0, 24.0), Sense::hover());
                            ui.painter().rect_filled(r, 7.0, if on { BAD } else { white(0x18) });
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, bold(13.0), if on { Color32::WHITE } else { faint() });
                        }
                    });
                });
                // what the spotter can see, so a silent spotter can be told apart from an empty track
                if live.driving {
                    let (t, sc) = live.spotter_cars;
                    let msg = match (t, sc) {
                        (0, 0) => "Spotter sees no other cars".to_string(),
                        (t, 0) => format!("Spotter sees {t} cars (full-rate positions)"),
                        (0, s) => format!("Spotter sees {s} cars (from scoring: the game isn't sending full-rate positions for them)"),
                        (t, s) => format!("Spotter sees {} cars ({t} full-rate, {s} from scoring)", t + s),
                    };
                    ui.label(RichText::new(msg).size(11.5).color(faint()));
                }
            },
        );
    }

    fn ask_card(&mut self, ui: &mut Ui) {
        use crate::ask::{Question, EXAMPLES};
        use std::sync::atomic::Ordering;
        let rt = self.rt.clone();
        let st = rt.listen.lock().unwrap().clone();
        let picking = self.picking.load(Ordering::Relaxed);
        let mut s = rt.settings.lock().unwrap().clone();
        let before = s.clone();
        #[cfg(target_os = "linux")]
        if self.mics_at.map(|t| t.elapsed() > Duration::from_secs(10)).unwrap_or(true) {
            self.mics_at = Some(Instant::now());
            self.mics = crate::listen::mic::list_mics();
        }
        let mics = self.mics.clone();
        let mut pick = false;
        let mut quick: Option<Question> = None;
        let (no_button, have_button) = (s.talk_button.is_none(), s.talk_button.is_some());
        card(
            ui,
            "Ask the chief",
            |ui| {
                if st.listening {
                    pill(ui, "Listening", GOOD);
                } else if !st.working.is_empty() {
                    pill(ui, "Thinking", ACCENT);
                } else if cfg!(target_os = "linux") && no_button {
                    pill(ui, "No talk button", faint());
                } else if have_button && !st.button_connected {
                    pill(ui, "Button not found", WARN);
                }
            },
            |ui| {
                if cfg!(target_os = "linux") {
                    caption(ui, "Hold your talk button, ask, let go. The chief answers in its own voice. Speech is turned into text on this PC.");
                    ui.horizontal(|ui| {
                        let label = if picking {
                            "Press a wheel button...".to_string()
                        } else {
                            match &s.talk_button {
                                Some(b) => format!("Talk button: {} on {}", b.label, b.device),
                                None => "Set talk button".into(),
                            }
                        };
                        pick = button(ui, &label, if s.talk_button.is_none() { Btn::Primary } else { Btn::Soft }, false).clicked() && !picking;
                        if s.talk_button.is_some() && !picking && button(ui, "Clear", Btn::Soft, false).clicked() {
                            s.talk_button = None;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Microphone").size(13.0).color(muted()));
                        let cur = mics.iter().find(|(n, _)| *n == s.mic).map(|(_, d)| d.clone()).unwrap_or_else(|| "Default".into());
                        egui::ComboBox::from_id_salt("mic").selected_text(cur).width(300.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.mic, String::new(), "Default");
                            for (n, d) in &mics {
                                ui.selectable_value(&mut s.mic, n.clone(), d);
                            }
                        });
                    });
                    if !st.working.is_empty() {
                        caption(ui, &st.working);
                    }
                    if !st.heard.is_empty() || !st.understood.is_empty() {
                        ui.label(RichText::new(format!("Heard \"{}\" → {}", st.heard, st.understood)).size(12.5).color(if st.understood == "didn't understand" { WARN } else { GOOD }));
                    }
                    if !st.error.is_empty() {
                        ui.label(RichText::new(&st.error).size(12.5).color(BAD));
                    }
                    section(ui, "Things you can ask");
                    for e in EXAMPLES {
                        caption(ui, &format!("· {e}"));
                    }
                } else {
                    caption(ui, "Asking by voice works on Linux for now. These buttons ask the same questions:");
                }
                section(ui, "Ask without talking");
                ui.horizontal_wrapped(|ui| {
                    for q in [Question::Fuel, Question::Gaps, Question::Position, Question::LastLap, Question::BestLap, Question::TimeLeft, Question::Tyres, Question::Damage] {
                        if button(ui, q.label(), Btn::Soft, false).clicked() {
                            quick = Some(q);
                        }
                    }
                });
            },
        );
        if let Some(q) = quick {
            rt.ask(q);
        }
        #[cfg(target_os = "linux")]
        if pick {
            let flag = self.picking.clone();
            flag.store(true, Ordering::Relaxed);
            let settings = rt.settings.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                if let Some(b) = crate::listen::button::pick(Duration::from_secs(10), cancel) {
                    let mut g = settings.lock().unwrap();
                    g.talk_button = Some(b);
                    g.save();
                }
                flag.store(false, Ordering::Relaxed);
                ctx.request_repaint();
            });
        }
        let _ = pick;
        if s != before {
            *rt.settings.lock().unwrap() = s;
            self.dirty = true;
        }
    }

    fn voice_card(&mut self, ui: &mut Ui, vs: &VoiceStatus) {
        let rt = self.rt.clone();
        if self.outputs_at.map(|t| t.elapsed() > Duration::from_secs(5)).unwrap_or(true) {
            self.outputs_at = Some(Instant::now());
            self.outputs = audio::list_speakers();
        }
        let mut s = rt.settings.lock().unwrap().clone();
        let before = s.clone();
        let mut reload = false;
        let outputs = self.outputs.clone();
        let mut pack_edit = std::mem::take(&mut self.pack_edit);
        card(
            ui,
            "Voice",
            |ui| {
                if !vs.pack_error.is_empty() || vs.pack.is_none() {
                    pill(ui, "No voice pack", BAD);
                } else if !vs.output_error.is_empty() {
                    pill(ui, "No sound output", BAD);
                } else if vs.speaking {
                    pill(ui, "Talking", GOOD);
                } else {
                    pill(ui, &format!("{} phrases", vs.phrases), faint());
                }
            },
            |ui| {
                section(ui, "CrewChief voice pack");
                match (&vs.pack, vs.pack_error.is_empty()) {
                    (Some(p), true) => caption(ui, &format!("Using {}", p.display())),
                    (Some(p), false) => {
                        ui.label(RichText::new(format!("{}: {}", p.display(), vs.pack_error)).size(13.0).color(BAD));
                    }
                    (None, _) => {
                        ui.label(RichText::new("No CrewChief voice pack found. PitChief plays the recordings CrewChief downloads (its Sounds folder). Until one is set, calls are shown below but not spoken.").size(13.0).color(WARN));
                    }
                }
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 96.0;
                    egui::Frame::new().fill(white(0x14)).stroke(Stroke::new(1.0_f32, white(0x1c))).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut pack_edit).hint_text(RichText::new("Sounds folder (empty = find it for me)").color(faint())).frame(false).desired_width(w - 26.0));
                    });
                    if button(ui, "Use", Btn::Soft, true).clicked() {
                        s.sound_pack = pack_edit.trim().to_string();
                        reload = true;
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Output").color(muted()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let shown = if s.output_device.is_empty() { "System default".to_string() } else { outputs.iter().find(|d| d.id == s.output_device).map(|d| d.name.clone()).unwrap_or_else(|| s.output_device.clone()) };
                        egui::ComboBox::from_id_salt("out").selected_text(RichText::new(shown.chars().take(36).collect::<String>()).font(semi(14.0))).width(260.0).show_ui(ui, |ui| {
                            if ui.selectable_label(s.output_device.is_empty(), "System default").clicked() {
                                s.output_device.clear();
                            }
                            for d in &outputs {
                                if ui.selectable_label(d.id == s.output_device, d.name.chars().take(48).collect::<String>()).clicked() {
                                    s.output_device = d.id.clone();
                                }
                            }
                        });
                    });
                });
                if !vs.output_error.is_empty() {
                    ui.label(RichText::new(format!("Sound output: {}", vs.output_error)).size(13.0).color(BAD));
                }
                slider(ui, "Chief volume", &format!("{}%", s.chief_volume), &mut s.chief_volume, 0, 200);
                slider(ui, "Spotter volume", &format!("{}%", s.spotter_volume), &mut s.spotter_volume, 0, 200);
                ui.columns(3, |c| {
                    if button(&mut c[0], if s.muted { "Unmute" } else { "Mute" }, if s.muted { Btn::Danger } else { Btn::Soft }, true).clicked() {
                        s.muted = !s.muted;
                    }
                    if button(&mut c[1], "Radio check", Btn::Primary, true).clicked() {
                        rt.radio_check();
                    }
                    if button(&mut c[2], "Test spotter", Btn::Soft, true).clicked() {
                        rt.spotter_check();
                    }
                });
                switch_row(ui, "Radio bleeps", "The click before and after the chief speaks.", &mut s.radio_bleeps);
                if switch_row(ui, "Sweary recordings", "Some recordings in the pack swear. Off leaves those out.", &mut s.sweary) {
                    reload = true;
                }
            },
        );
        self.pack_edit = pack_edit;
        if s != before {
            *rt.settings.lock().unwrap() = s;
            rt.apply_settings(reload);
            self.dirty = true;
        }
    }

    fn calls_card(&mut self, ui: &mut Ui) {
        let rt = self.rt.clone();
        let mut s = rt.settings.lock().unwrap().clone();
        let before = s.clone();
        card(ui, "What the chief talks about", |_| {}, |ui| {
            let o = &mut s.calls;
            switch_row(ui, "Spotter", "Car left, car right, three wide, clear.", &mut o.spotter);
            if o.spotter {
                switch_row(ui, "Swap spotter sides", "Turn on if \"car left\" comes out when the car is on your right.", &mut o.swap_spotter_sides);
            }
            ui.separator();
            switch_row(ui, "Lap times", "Your time each lap in practice and qualifying; bests in the race.", &mut o.lap_times);
            if o.lap_times {
                switch_row(ui, "Every race lap", "Read every lap time in the race too.", &mut o.every_lap_time);
            }
            switch_row(ui, "Position", "Your class position when it changes, and how the start went.", &mut o.position);
            switch_row(ui, "Gaps", "The gap to the car ahead and behind in your class, each lap.", &mut o.gaps);
            switch_row(ui, "Fuel", "Laps of fuel or virtual energy left, half tank, half distance.", &mut o.fuel);
            switch_row(ui, "Tyres", "Hot, cold and worn tyres.", &mut o.tyres);
            switch_row(ui, "Flags", "Blue flags, yellows by sector, full course yellow.", &mut o.flags);
            switch_row(ui, "Race time", "Minutes and laps remaining, last lap.", &mut o.race_time);
            switch_row(ui, "Faster classes", "Hypercars and prototypes coming up behind you.", &mut o.multiclass);
            switch_row(ui, "Pit exit", "Whether traffic is coming as you leave the pits.", &mut o.pit_exit);
            switch_row(ui, "Damage and engine", "Bodywork damage, punctures, overheating.", &mut o.damage);
            switch_row(ui, "Penalties", "Track limits and penalties.", &mut o.penalties);
            switch_row(ui, "Weather", "Rain starting and stopping.", &mut o.weather);
            ui.separator();
            switch_row(ui, "Always on top", "Keeps this window above other windows.", &mut s.always_on_top);
        });
        if s != before {
            *rt.settings.lock().unwrap() = s;
            self.dirty = true;
        }
    }

    fn log_card(&mut self, ui: &mut Ui, vs: &VoiceStatus) {
        let lines: Vec<_> = self.rt.voice.log.lock().unwrap().iter().cloned().collect();
        let rt = self.rt.clone();
        card(
            ui,
            "Radio log",
            |ui| {
                if vs.queued > 0 && ui.link(RichText::new(format!("Clear {} waiting", vs.queued)).size(12.5).color(muted())).clicked() {
                    rt.voice.send(crate::voice::Cmd::Hush);
                }
            },
            |ui| {
                egui::ScrollArea::vertical().id_salt("log").max_height(230.0).stick_to_bottom(true).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if lines.is_empty() {
                        caption(ui, "Nothing said yet.");
                    }
                    for l in lines.iter().rev().take(120).rev() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new(&l.time).size(12.0).color(faint()));
                            ui.label(RichText::new(if l.spotter { "SPOTTER" } else { "CHIEF" }).font(bold(10.0)).color(if l.spotter { BLUE } else { ACCENT }));
                            ui.add(egui::Label::new(RichText::new(&l.text).size(13.0).color(if l.spoken { TEXT } else { faint() })).wrap());
                        });
                    }
                });
            },
        );
    }
}

impl eframe::App for PitChiefUi {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let live = self.rt.live.lock().unwrap().clone();
        let vs = self.rt.voice.status.lock().unwrap().clone();
        let top = self.rt.settings.lock().unwrap().always_on_top;
        if self.applied_top != Some(top) {
            self.applied_top = Some(top);
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
            let r = ui.max_rect();
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(r.left_top(), BG2);
            mesh.colored_vertex(r.right_top(), BG);
            mesh.colored_vertex(r.right_bottom(), BG2);
            mesh.colored_vertex(r.left_bottom(), BG);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let w = ui.available_width().min(620.0);
                let pad = ((ui.available_width() - w) / 2.0).max(0.0) + 16.0;
                egui::Frame::new().inner_margin(Margin { left: pad as i8, right: pad as i8, top: 16, bottom: 16 }).show(ui, |ui| {
                    self.header(ui, &live);
                    self.session_card(ui, &live);
                    self.ask_card(ui);
                    self.log_card(ui, &vs);
                    self.voice_card(ui, &vs);
                    self.calls_card(ui);
                    ui.vertical_centered(|ui| ui.label(RichText::new(format!("PitChief {VERSION} · plays your CrewChief voice pack · not affiliated with CrewChief")).size(11.5).color(faint())));
                });
            });
        });
        if self.dirty && self.last_save.elapsed() > Duration::from_millis(600) && !ctx.input(|i| i.pointer.any_down()) {
            self.dirty = false;
            self.last_save = Instant::now();
            self.rt.settings.lock().unwrap().save();
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.rt.settings.lock().unwrap().save();
        self.rt.shutdown();
    }
}
