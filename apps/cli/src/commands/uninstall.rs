use std::process::ExitCode;

use anyhow::Result;
use clap::Args;
use swofty_core::games::uninstall;

use crate::commands::{Execute, Invocation};

#[derive(Args)]
pub(crate) struct UninstallArgs;

impl Execute for UninstallArgs {
    fn execute(self, invocation: &Invocation) -> Result<ExitCode> {
        let report = uninstall::run(&invocation.store.root, &invocation.store.config());
        for line in &report.lines {
            println!("restored: {line}");
        }
        for line in &report.warnings {
            println!("warning: {line}");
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
