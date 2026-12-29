// The hooks live in the git folder every worktree shares, and they name the lefthook of the checkout that
// installed them. A linked worktree must not install them: once it is deleted, the checks stop running.
import { execFileSync, execSync } from "node:child_process";
import { realpathSync } from "node:fs";

function gitFolder(which) {
  const path = execFileSync("git", ["rev-parse", which], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  return realpathSync.native(path.trim());
}

function install() {
  let own, shared;
  try {
    [own, shared] = [gitFolder("--git-dir"), gitFolder("--git-common-dir")];
  } catch {
    console.log("git hooks not installed: no git, or not a git checkout");
    return;
  }
  if (own !== shared) {
    console.log("git hooks not installed: this is a linked worktree, which uses the main checkout's");
    return;
  }
  execSync("lefthook install", { stdio: "inherit" });
}

install();
