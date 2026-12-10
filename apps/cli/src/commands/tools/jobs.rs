use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};

use anyhow::{Context, Result};
use serde_json::{Value, json};
use swofty_core::session::SessionRecord;
use swofty_core::tools::{content::Revision, nonce};

use crate::commands::Invocation;

use super::failure;

const MAX_JOBS: usize = 16;
const MAX_LOG: u64 = 64 * 1024;

#[derive(Default)]
pub(super) struct Jobs(VecDeque<Job>);

pub(super) enum GameAction {
    Build,
    Launch { vr: bool },
}

struct Job {
    id: String,
    launch: bool,
    revision: String,
    profile: String,
    log: PathBuf,
    child: Child,
    status: Option<ExitStatus>,
    session: Option<PathBuf>,
}

impl Jobs {
    pub fn start(
        &mut self,
        invocation: &Invocation,
        workspace: &Path,
        game_dir: &Path,
        revision: &Revision,
        profile: String,
        action: GameAction,
    ) -> Result<Value> {
        if self.busy() || swofty_core::platform::process::game_running() {
            return Err(failure("busy", "wait for the current game or Tool job to finish"));
        }
        let launch = matches!(action, GameAction::Launch { .. });
        let id = nonce()?;
        let log = workspace.join("jobs").join(format!("{id}.log"));
        let stdout = File::create(&log)?;
        let stderr = stdout.try_clone()?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("--data-dir")
            .arg(&invocation.store.root)
            .arg(format!("--profile={profile}"))
            .arg(if launch { "run" } else { "build" })
            .arg(swofty_core::platform::process::flag("game", game_dir))
            .arg(format!("--tool-content={}", revision.revision));
        if let GameAction::Launch { vr } = action {
            command.args(["--apply", &format!("--tool-job={id}")]);
            if vr {
                command.arg("--vr");
            }
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let child = command
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .context("starting the Launcher game command")?;
        if self.0.len() == MAX_JOBS
            && let Some(old) = self.0.pop_front()
        {
            fs::remove_file(old.log).ok();
        }
        self.0.push_back(Job {
            id: id.clone(),
            launch,
            revision: revision.revision.clone(),
            profile,
            log,
            child,
            status: None,
            session: None,
        });
        Ok(json!({"job": id}))
    }

    pub fn tick(&mut self, invocation: &Invocation) -> Result<()> {
        for job in &mut self.0 {
            if job.status.is_some() {
                continue;
            }
            job.status = job.child.try_wait()?;
            if job.launch
                && job.session.is_none()
                && let Some(dir) = invocation.store.latest_session()
                && SessionRecord::read(&dir).request_id.as_deref() == Some(&job.id)
            {
                job.session = Some(dir);
            }
        }
        Ok(())
    }

    pub fn busy(&self) -> bool {
        self.0.iter().any(|job| job.status.is_none())
    }

    pub fn status(&self, id: &str) -> Result<Value> {
        let job = self
            .0
            .iter()
            .find(|job| job.id == id)
            .ok_or_else(|| failure("not_found", "unknown job"))?;
        let session = job.session.as_deref().map(SessionRecord::read);
        let state = match (job.status, session.as_ref()) {
            (Some(status), _) if !status.success() => "failed",
            (Some(_), _) => "finished",
            (None, Some(session)) if session.ended.is_some() => "restoring",
            (None, Some(session)) if session.started.is_some() => "running",
            (None, _) if job.launch => "starting",
            (None, _) => "building",
        };
        Ok(json!({
            "job": id, "kind": if job.launch { "launch" } else { "build" }, "state": state,
            "revision": job.revision, "profile": job.profile,
            "exit_code": job.status.and_then(|s| s.code()),
            "game_started": session.as_ref().and_then(|s| s.started),
            "game_ended": session.as_ref().and_then(|s| s.ended),
            "game_result": session.and_then(|s| s.end),
        }))
    }

    pub fn logs(&self, id: &str, offset: u64) -> Result<Value> {
        let job = self
            .0
            .iter()
            .find(|job| job.id == id)
            .ok_or_else(|| failure("not_found", "unknown job"))?;
        let mut f = File::open(&job.log)?;
        let len = f.metadata()?.len();
        if offset > len {
            return Err(failure("invalid_params", "log offset exceeds file size"));
        }
        f.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        f.take(MAX_LOG).read_to_end(&mut bytes)?;
        let text = match std::str::from_utf8(&bytes) {
            // Preserve a multibyte code point split by a page boundary. If the job is
            // still writing, the client can ask for this same offset again.
            Err(e) if e.error_len().is_none() && (job.status.is_none() || bytes.len() as u64 == MAX_LOG) => {
                bytes.truncate(e.valid_up_to());
                String::from_utf8_lossy(&bytes)
            }
            _ => String::from_utf8_lossy(&bytes),
        };
        Ok(
            json!({"text": text, "next_offset": offset + bytes.len() as u64, "complete": job.status.is_some() && offset + bytes.len() as u64 >= len}),
        )
    }
}
