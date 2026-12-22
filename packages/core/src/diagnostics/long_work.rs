//! Lines in the registry log around work that takes minutes, so a launcher that closes or stops answering part
//! way leaves what it was doing, for how long and with how much memory.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::live_memory;

const EVERY: Duration = Duration::from_secs(30);

/// Held while the work runs; dropping it logs the end.
pub(crate) struct Watched {
    root: PathBuf,
    what: String,
    step: Arc<Mutex<Option<String>>>,
    began: Instant,
    failed: bool,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

pub(crate) fn watch(root: &Path, what: impl Into<String>) -> Watched {
    watch_every(root, what, EVERY)
}

fn line(what: &str, state: &str, began: Instant) -> String {
    let memory = live_memory::now().map_or_else(String::new, |m| format!("; {m}"));
    format!("{what}: {state} after {} s{memory}", began.elapsed().as_secs())
}

impl Watched {
    /// Logs that the work has reached `step`, which the lines while it runs then name instead of [`crate::doing`].
    pub(crate) fn step(&self, step: &str) {
        *self.step.lock().unwrap_or_else(|e| e.into_inner()) = Some(step.to_owned());
        crate::catalog::log(&self.root, &line(&self.what, step, self.began));
    }

    /// Ends the watch with the work's `result`, so that the last line says when it failed.
    pub(crate) fn finish<T>(mut self, result: crate::Result<T>) -> crate::Result<T> {
        self.failed = result.is_err();
        result
    }
}

fn watch_every(root: &Path, what: impl Into<String>, every: Duration) -> Watched {
    let began = Instant::now();
    let what = what.into();
    let step = Arc::new(Mutex::new(None::<String>));
    crate::catalog::log(root, &line(&what, "started", began));
    let (stop, stopped) = channel::<()>();
    let at = root.to_path_buf();
    let (named, own) = (what.clone(), Arc::clone(&step));
    let thread = std::thread::Builder::new()
        .name("long-work".into())
        .spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(every) {
                let step = own.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let state = format!("still running, step \"{}\",", step.unwrap_or_else(crate::doing));
                crate::catalog::log(&at, &line(&named, &state, began));
            }
        })
        .ok();
    Watched {
        root: root.to_path_buf(),
        what,
        step,
        began,
        failed: false,
        stop: Some(stop),
        thread,
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
        let state = if std::thread::panicking() {
            "panicked"
        } else if self.failed {
            "failed"
        } else {
            "ended"
        };
        crate::catalog::log(&self.root, &line(&self.what, state, self.began));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_the_start_the_running_step_and_the_end() {
        let root = std::env::temp_dir().join(format!("swofty-long-work-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        let watched = watch_every(&root, "test work", Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(200));
        watched.step("unpacking");
        std::thread::sleep(Duration::from_millis(200));
        drop(watched);
        let log = std::fs::read_to_string(root.join(crate::catalog::LOG_FILE)).unwrap();
        assert!(log.contains("test work: started after 0 s"), "{log}");
        assert!(log.contains("test work: still running, step "), "{log}");
        assert!(log.contains("test work: unpacking after "), "{log}");
        assert!(log.contains("still running, step \"unpacking\""), "{log}");
        assert!(
            log.lines().last().unwrap().contains("test work: ended after"),
            "{log}"
        );
        let failed: crate::Result<()> = Err(crate::Error::Other("no".into()));
        assert!(watch(&root, "bad work").finish(failed).is_err());
        let log = std::fs::read_to_string(root.join(crate::catalog::LOG_FILE)).unwrap();
        assert!(
            log.lines().last().unwrap().contains("bad work: failed after"),
            "{log}"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
