use std::process::ExitCode;

use anyhow::Result;
use clap::Args;
use swofty_core::games::uninstall;

use crate::commands::{Execute, Invocation};

#[derive(Args)]
pub(crate) struct UninstallArgs;

impl Execute for UninstallArgs {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        let missing = swofty_core::data::relocate::dead::find(&invocation.store.root);
        if let Some(folder) = &missing {
            println!(
                "warning: {} isn't there, and it has the records of what the launcher changed in the games; only \
                 what can be told without them is taken out",
                folder.display()
            );
        }
        let report = uninstall::run(&invocation.store.root, &invocation.store.config());
        for line in &report.lines {
            println!("restored: {line}");
        }
        for line in &report.warnings {
            println!("warning: {line}");
        }
        if missing.is_some() {
            for line in &report.left {
                println!("not restored: {line}");
            }
            println!(
                "connect or restore that folder and run swofty uninstall again; if it is gone for good, verify each \
                 game's files in Steam, the EA app or Epic"
            );
            return Ok(ExitCode::FAILURE);
        }
        if report.left.is_empty() {
            println!("restored: nothing of the launcher's is left in any game; you can remove it now");
            return Ok(ExitCode::SUCCESS);
        }
        for line in &report.left {
            println!("not restored: {line}");
        }
        println!("close the games, run swofty uninstall again, or delete the files above by hand");
        Ok(ExitCode::FAILURE)
    }
}
