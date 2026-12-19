//! Cooperative Pause / Resume / Cancel control for offline warm workers.
//!
//! The launcher writes a word to a small control file beside the cache. Workers
//! check it at item boundaries. A paused worker waits before taking the next
//! item; a cancelled worker leaves its current item finished and then stops so
//! completed shaders and blobs are kept.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Signal {
    Run,
    Pause,
    Cancel,
}

struct State {
    next_read: Instant,
    signal: Signal,
    announced: Signal,
}

pub struct WarmControl {
    path: PathBuf,
    state: Mutex<State>,
}

impl WarmControl {
    pub fn new(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // Do not overwrite an existing file here: the launcher or CLI resets
        // it to "run" before startup, and a pause/cancel requested during
        // startup must reach the workers.
        Self {
            path,
            state: Mutex::new(State {
                next_read: Instant::now(),
                signal: Signal::Run,
                announced: Signal::Run,
            }),
        }
    }

    fn from_word(word: &str) -> Signal {
        match word.trim().to_ascii_lowercase().as_str() {
            "pause" | "paused" => Signal::Pause,
            "cancel" | "cancelled" | "canceled" | "stop" => Signal::Cancel,
            _ => Signal::Run,
        }
    }

    fn read_signal(&self) -> Signal {
        fs::read_to_string(&self.path)
            .map(|text| Self::from_word(&text))
            .unwrap_or(Signal::Run)
    }

    fn announce(&self, state: &mut State, signal: Signal) {
        if state.announced == signal {
            return;
        }
        match signal {
            Signal::Pause => println!("WARM_STATE paused"),
            Signal::Cancel => println!("WARM_STATE cancelled"),
            Signal::Run if state.announced == Signal::Cancel => println!("WARM_STATE cancelled"),
            Signal::Run if state.announced == Signal::Pause => println!("WARM_STATE running"),
            Signal::Run => {}
        }
        let _ = std::io::stdout().flush();
        state.announced = signal;
    }

    /// Blocks while paused. Returns `Err(())` once cancellation is requested.
    pub fn checkpoint(&self) -> Result<(), ()> {
        loop {
            let signal = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                if now >= state.next_read {
                    state.signal = self.read_signal();
                    state.next_read = now + Duration::from_millis(100);
                }
                let signal = state.signal;
                self.announce(&mut state, signal);
                signal
            };
            match signal {
                Signal::Run => return Ok(()),
                Signal::Cancel => return Err(()),
                Signal::Pause => std::thread::sleep(Duration::from_millis(60)),
            }
        }
    }

    pub fn cancelled(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.signal = self.read_signal();
        let signal = state.signal;
        self.announce(&mut state, signal);
        state.signal == Signal::Cancel
    }
}
