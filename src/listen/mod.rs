//! Asking the chief: hold a wheel button, ask, let go. Linux only for now.
//!
//! The button is read straight from the input device, the microphone is recorded while
//! it's held, whisper.cpp turns that into words on this PC, and `ask::parse` works out
//! the question. The runtime answers it with the chief's view of the session.

pub mod button;
pub mod mic;
pub mod stt;

use crate::ask::{parse, ListenState, Question};
use crate::settings::Settings;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn run(settings: Arc<Mutex<Settings>>, state: Arc<Mutex<ListenState>>, ask: Sender<(Question, Vec<String>)>, stop: Arc<AtomicBool>, notify: Arc<dyn Fn() + Send + Sync>) {
    let mut watcher: Option<(crate::settings::Button, button::Watcher)> = None;
    let mut rec: Option<mic::Recorder> = None;
    let mut model: Option<(String, Arc<stt::Transcriber>)> = None;
    let set = |f: &dyn Fn(&mut ListenState)| {
        f(&mut state.lock().unwrap());
        notify();
    };
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(15));
        let (btn, mic_name, model_name, threads) = {
            let s = settings.lock().unwrap();
            (s.talk_button.clone(), s.mic.clone(), s.whisper_model.clone(), s.cpu_cores)
        };
        let Some(btn) = btn else {
            watcher = None;
            continue;
        };
        if watcher.as_ref().map(|(b, _)| b != &btn).unwrap_or(true) {
            watcher = Some((btn.clone(), button::Watcher::new(btn.clone())));
        }
        let w = &mut watcher.as_mut().unwrap().1;
        let presses = w.poll();
        let conn = w.connected();
        if state.lock().unwrap().button_connected != conn {
            set(&|s| s.button_connected = conn);
        }
        for p in presses {
            match p {
                button::Press::Down if rec.is_none() => match mic::Recorder::start(&mic_name) {
                    Ok(r) => {
                        rec = Some(r);
                        set(&|s| {
                            s.listening = true;
                            s.error.clear();
                        });
                    }
                    Err(e) => set(&|s| s.error = e.clone()),
                },
                button::Press::Up => {
                    let Some(r) = rec.take() else { continue };
                    let pcm = r.stop();
                    set(&|s| s.listening = false);
                    // the model: loaded once, fetched the first time
                    if model.as_ref().map(|(n, _)| n != &model_name).unwrap_or(true) {
                        if !stt::have_model(&model_name) {
                            set(&|s| s.working = format!("Downloading the speech model ({} MB, once)...", stt::model_size_mb(&model_name)));
                            if let Err(e) = stt::fetch_model(&model_name, &|_, _| {}) {
                                set(&|s| {
                                    s.working.clear();
                                    s.error = e.clone();
                                });
                                continue;
                            }
                        }
                        set(&|s| s.working = "Loading the speech model...".into());
                        match stt::Transcriber::load(&model_name, threads) {
                            Ok(t) => model = Some((model_name.clone(), Arc::new(t))),
                            Err(e) => {
                                set(&|s| {
                                    s.working.clear();
                                    s.error = e.clone();
                                });
                                continue;
                            }
                        }
                    }
                    set(&|s| s.working = "Thinking...".into());
                    let t = model.as_ref().unwrap().1.clone();
                    let text = t.transcribe(&pcm).unwrap_or_default();
                    let q = if text.trim().is_empty() { None } else { Some(parse(&text)) };
                    set(&|s| {
                        s.working.clear();
                        s.heard = text.clone();
                        s.understood = q.map(|q| q.label().to_string()).unwrap_or_else(|| "nothing heard".into());
                    });
                    if let Some(q) = q {
                        let _ = ask.send((q, crate::ask::name_words(&text)));
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(r) = rec {
        let _ = r.stop();
    }
}
