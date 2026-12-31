use super::{Installer, Plan};
use crate::Result;
use crate::game_folder::baseline::{Hashes, sha256_bytes};
use crate::game_folder::journal::{Journal, Op, State};
use crate::game_folder::placed::Placed;

impl Installer<'_> {
    pub(super) fn owns_session(&self, j: &Journal) -> bool {
        j.session
            && j.committed
            && j.build_id == self.game.identity.build_id
            && j.game
                .as_ref()
                .is_some_and(|dir| crate::game_folder::copies::same_dir(dir, &self.game.dir))
            && j.entries.iter().all(|e| e.state == State::Done)
    }

    pub fn retained_session(&self) -> Result<Option<Journal>> {
        Ok(self.current_session()?.filter(|j| j.retained_build.is_some()))
    }

    pub fn current_session(&self) -> Result<Option<Journal>> {
        let mut open = self.own_journals()?;
        Ok((open.len() == 1 && self.owns_session(&open[0])).then(|| open.remove(0)))
    }

    /// Confirm both the new plan and the live files match the retained journal.
    /// Mark it as active before launch so interrupted runs recover as usual.
    pub fn resume_install(&self, plan: &Plan, buildhash: &str) -> Result<bool> {
        let Some(mut j) = self.retained_session()? else {
            return Ok(false);
        };
        if j.profile != plan.profile || j.retained_build.as_deref() != Some(buildhash) {
            return Ok(false);
        }
        let live_shader = self.live_shader_path();
        if self.path(live_shader).is_file() && !plan.loader.contains_key(live_shader) {
            return Ok(false);
        }
        let mut hashes = Hashes::load(self.data);
        let mut expected = super::checks::hashed(plan, &mut hashes)?;
        if !plan.loader.is_empty() {
            let (target, text) = self.loader_state();
            expected.insert(target, sha256_bytes(text.as_bytes()));
        }
        let placed = Placed::load(self.data)?;
        if placed.files.len() != expected.len() {
            return Ok(false);
        }
        for e in &j.entries {
            let path = self.path(&e.path);
            match e.op {
                Op::ReplaceFile | Op::CreateFile => {
                    let Some(sha) = expected.remove(e.path.as_str()) else {
                        return Ok(false);
                    };
                    if plan.data.contains_key(&e.path) != (e.op == Op::ReplaceFile)
                        || !placed.wrote(&e.path, &sha)
                        || e.after.as_deref() != Some(&sha)
                        || hashes.sha256_opt(&path)?.as_deref() != Some(&sha)
                    {
                        return Ok(false);
                    }
                }
                Op::RegistryOverride => {
                    if !plan.registry_override
                        || self.game.user_reg.as_deref() != Some(path.as_path())
                        || !std::fs::read_to_string(&path).is_ok_and(|text| super::has_override(&text))
                    {
                        return Ok(false);
                    }
                }
                Op::CreateDir => {}
            }
        }
        if !expected.is_empty() {
            return Ok(false);
        }
        if plan.registry_override
            && let Some(reg) = &self.game.user_reg
            && !std::fs::read_to_string(reg).is_ok_and(|text| super::has_override(&text))
        {
            return Ok(false);
        }
        hashes.save();
        crate::game_folder::busy::check(self.data)?;
        j.retained_build = None;
        j.save()?;
        self.put_back_storage(plan, &super::copy::sources(plan))?;
        Ok(true)
    }

    pub fn retain_install(&self, id: &str, buildhash: &str) -> Result<bool> {
        let Some(mut j) = self.current_session()?.filter(|j| j.id == id) else {
            return Ok(false);
        };
        self.save_session_changes(&j, &mut self.folders_of(std::slice::from_ref(&j)))?;
        j.retained_build = Some(buildhash.to_owned());
        j.save()?;
        Ok(true)
    }
}
