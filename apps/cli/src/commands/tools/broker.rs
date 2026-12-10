//! One authenticated, framed IPC session tied to a standalone Tool process.

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use swofty_core::games::f1_25::tool_assets as assets;
use swofty_core::tools::{IPC_VERSION, Manifest, Permissions, Platform, Tools, content::Revision, nonce};

use crate::commands::Invocation;

use super::{
    Access, failure,
    jobs::{GameAction, Jobs},
    online::Online,
};

const MAX_REQUEST: usize = 256 * 1024;
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    ipc: u32,
    id: String,
    token: String,
    method: String,
    #[serde(default = "empty")]
    params: Value,
}

#[derive(Serialize)]
struct Response<'a> {
    ipc: u32,
    id: &'a str,
    #[serde(flatten)]
    body: Body,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Body {
    Result(Value),
    Error { code: String, message: String },
}

fn empty() -> Value {
    json!({})
}

pub(super) fn run(
    invocation: &Invocation,
    tools: &Tools,
    id: &str,
    access: Access,
    game_dir: Option<PathBuf>,
) -> Result<ExitCode> {
    let (tool, exe, _instance) = tools.open(id)?;
    let workspace = tools.workspace(id)?;
    for name in ["exports", "imports", "jobs"] {
        fs::create_dir_all(workspace.join(name))?;
    }
    let workspace = fs::canonicalize(workspace)?;
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).context("creating the Tool IPC listener")?;
    server.set_nonblocking(true)?;
    let token = nonce()?;
    let declared = tool.manifest.permissions;
    let permissions = Permissions {
        game_content: declared.game_content && access.allow_game_access,
        game_launch: declared.game_launch && access.allow_game_access,
        account_read: declared.account_read && access.allow_account_access,
        lobby_read: declared.lobby_read && access.allow_lobby_access,
    };
    let online = Online::new(
        &invocation.store.root,
        permissions.account_read || permissions.lobby_read,
        permissions.lobby_read && access.launcher_lobby,
    );
    let jobs = workspace.join("jobs");
    let stdout = fs::File::create(jobs.join("tool.log"))?;
    let stderr = stdout.try_clone()?;

    let mut child = Command::new(&exe)
        .current_dir(exe.parent().expect("Tool executable folder"))
        .env("SWOFTY_TOOL_IPC", server.local_addr()?.to_string())
        .env("SWOFTY_TOOL_TOKEN", &token)
        .env("SWOFTY_TOOL_IPC_VERSION", IPC_VERSION.to_string())
        .env("SWOFTY_TOOL_WORKSPACE", &workspace)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
        .with_context(|| format!("opening {}", exe.display()))?;
    let mut broker = Broker {
        invocation,
        manifest: &tool.manifest,
        permissions,
        workspace,
        game_dir,
        jobs: Jobs::default(),
        online,
    };
    loop {
        broker.jobs.tick(invocation)?;
        if let Some(status) = child.try_wait()? {
            // The wrapper owns any live game and its rollback. Reap the game command even
            // after the desktop app disconnects.
            drop(server);
            while broker.jobs.busy() {
                std::thread::sleep(Duration::from_millis(100));
                broker.jobs.tick(invocation)?;
            }
            if !status.success() {
                anyhow::bail!(
                    "{} exited with {status}. See {}",
                    tool.manifest.name,
                    jobs.join("tool.log").display()
                );
            }
            return Ok(ExitCode::SUCCESS);
        }
        match server.accept() {
            Ok((mut stream, _)) => {
                let _ = handle(&mut stream, &token, &mut broker);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::Interrupted => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e).context("accepting a Tool IPC request"),
        }
    }
}

fn handle(stream: &mut TcpStream, token: &str, broker: &mut Broker<'_>) -> io::Result<()> {
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))?;
    stream.set_write_timeout(Some(SOCKET_TIMEOUT))?;
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let size = u32::from_be_bytes(header) as usize;
    if !(1..=MAX_REQUEST).contains(&size) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; size];
    stream.read_exact(&mut data)?;
    let request: Request = serde_json::from_slice(&data).map_err(io::Error::other)?;
    if request.id.is_empty() || request.id.len() > 128 || !token_matches(token, &request.token) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let body = if request.ipc != IPC_VERSION {
        Body::Error {
            code: "unsupported_version".into(),
            message: "supported Tool IPC version is 1".into(),
        }
    } else {
        match broker.call(&request.method, request.params) {
            Ok(result) => Body::Result(result),
            Err(error) => {
                let error = format!("{error:#}");
                let (code, message) = error
                    .split_once(": ")
                    .filter(|(code, _)| {
                        matches!(
                            *code,
                            "invalid_params"
                                | "permission_denied"
                                | "method_not_found"
                                | "not_found"
                                | "busy"
                                | "signed_out"
                                | "online_unavailable"
                        )
                    })
                    .unwrap_or(("operation_failed", &error));
                Body::Error {
                    code: code.into(),
                    message: message.into(),
                }
            }
        }
    };
    let mut bytes = serde_json::to_vec(&Response {
        ipc: IPC_VERSION,
        id: &request.id,
        body,
    })?;
    if bytes.len() > MAX_RESPONSE {
        bytes = serde_json::to_vec(&Response {
            ipc: IPC_VERSION,
            id: &request.id,
            body: Body::Error {
                code: "response_too_large".into(),
                message: "request fewer results".into(),
            },
        })?;
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)
}

fn token_matches(expected: &str, got: &str) -> bool {
    expected.len() == got.len()
        && expected
            .bytes()
            .zip(got.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

struct Broker<'a> {
    invocation: &'a Invocation,
    manifest: &'a Manifest,
    permissions: Permissions,
    workspace: PathBuf,
    game_dir: Option<PathBuf>,
    jobs: Jobs,
    online: Online,
}

impl Broker<'_> {
    fn call(&mut self, method: &str, input: Value) -> Result<Value> {
        let store = &self.invocation.store;
        match method {
            "hello" => {
                let _: NoParams = params(input)?;
                Ok(json!({
                    "ipc": IPC_VERSION, "launcher_version": env!("CARGO_PKG_VERSION"), "platform": Platform::current(),
                    "tool": self.manifest.id, "tool_version": self.manifest.version,
                    "permissions": self.permissions, "games": ["f1_25"], "max_request_bytes": MAX_REQUEST,
                    "max_response_bytes": MAX_RESPONSE
                }))
            }
            "account.get" => {
                self.require(self.permissions.account_read, "account_read")?;
                let _: NoParams = params(input)?;
                let account = self.online.account(&store.root);
                Ok(json!({"signed_in": account.is_some(), "account": account}))
            }
            "lobbies.current" => {
                self.require(self.permissions.lobby_read, "lobby_read")?;
                let _: NoParams = params(input)?;
                Ok(json!({"lobby": self.online.current(&store.root)?}))
            }
            "lobbies.list" => {
                self.require(self.permissions.lobby_read, "lobby_read")?;
                let page: LobbyPage = params(input)?;
                let limit = limit(page.limit)?;
                let mut rooms = self.online.list(&store.root)?.iter().skip(page.offset);
                let items: Vec<_> = rooms.by_ref().take(limit).collect();
                Ok(json!({"items": items, "next_offset": rooms.next().map(|_| page.offset + items.len())}))
            }
            "profiles.list" => {
                let _: NoParams = params(input)?;
                Ok(json!({"selected": self.invocation.profile, "profiles": store.profile_names()?}))
            }
            "game.info" => {
                let _: NoParams = params(input)?;
                let copy = match &self.game_dir {
                    Some(dir) => swofty_core::game_folder::copies::discover(&store.config())
                        .into_iter()
                        .find(|copy| swofty_core::game_folder::copies::same_dir(&copy.dir, dir)),
                    None => swofty_core::game_folder::copies::find_active(&store.config()),
                };
                Ok(json!({
                    "game": "f1_25", "installed": self.game_dir.as_deref().is_some_and(|dir| dir.join(swofty_core::GAME_EXE).is_file()) || copy.is_some(),
                    "directory": self.game_dir.as_ref().or_else(|| copy.as_ref().map(|c| &c.dir)),
                    "version": copy.as_ref().and_then(|c| c.version()), "steam_build": copy.as_ref().and_then(|c| c.build_id()),
                    "running": swofty_core::platform::process::game_running()
                }))
            }
            "game.archives" => {
                let page: ArchivePage = params(input)?;
                let game = self.game()?;
                let mut matches = assets::archives(&game, page.prefix.as_deref())?
                    .into_iter()
                    .skip(page.offset);
                let items: Vec<_> = matches.by_ref().take(limit(page.limit)?).collect();
                Ok(json!({"items": items, "next_offset": matches.next().map(|_| page.offset + items.len())}))
            }
            "game.export_asset" => {
                let p: StockAsset = params(input)?;
                assets::export(&store.root, &self.game()?, &self.workspace, &p.path).map_err(Into::into)
            }
            "game.resources" => {
                let page: ResourcePage = params(input)?;
                assets::resources(
                    &store.root,
                    &self.game()?,
                    &page.archive,
                    page.filter.as_deref(),
                    page.offset,
                    limit(page.limit)?,
                )
                .map_err(Into::into)
            }
            "game.fragment" => {
                let p: Fragment = params(input)?;
                assets::fragment(
                    &store.root,
                    &self.game()?,
                    &self.workspace,
                    &p.archive,
                    &p.resource,
                    p.index,
                )
                .map_err(Into::into)
            }
            "game.texture" => {
                let p: Texture = params(input)?;
                assets::texture_png(
                    &store.root,
                    &self.game()?,
                    &self.workspace,
                    &p.archive,
                    &p.resource,
                )
                .map_err(Into::into)
            }
            "content.import" => {
                self.require(self.permissions.game_content, "game_content")?;
                let p: Import = params(input)?;
                let revision =
                    Revision::import(&store.root, &self.manifest.id, &self.manifest.publisher, &p.file)?;
                Ok(serde_json::to_value(revision)?)
            }
            "content.list" => {
                let _: NoParams = params(input)?;
                Ok(json!({"items": Revision::list(&store.root, &self.manifest.id)?}))
            }
            "content.remove" => {
                self.require(self.permissions.game_content, "game_content")?;
                if self.jobs.busy() {
                    return Err(failure("busy", "wait for the current Tool job to finish"));
                }
                let p: Remove = params(input)?;
                self.revision(&p.revision)?.remove(&store.root)?;
                Ok(json!({"removed": true}))
            }
            "game.build" | "game.launch" => {
                let launch = method == "game.launch";
                self.require(self.permissions.game_content, "game_content")?;
                if launch {
                    self.require(self.permissions.game_launch, "game_launch")?;
                }
                let p: GameJob = params(input)?;
                if p.vr && !launch {
                    return Err(failure("invalid_params", "vr applies to game.launch"));
                }
                let revision = self.revision(&p.revision)?;
                let profile = p.profile.unwrap_or_else(|| self.invocation.profile.clone());
                if profile == swofty_core::profile::VANILLA || !store.profile_names()?.contains(&profile) {
                    return Err(failure(
                        "invalid_params",
                        "select an existing modded F1 25 profile",
                    ));
                }
                let game = self.game()?;
                self.jobs.start(
                    self.invocation,
                    &self.workspace,
                    &game.dir,
                    &revision,
                    profile,
                    if launch {
                        GameAction::Launch { vr: p.vr }
                    } else {
                        GameAction::Build
                    },
                )
            }
            "jobs.status" => {
                let p: Status = params(input)?;
                self.jobs.status(&p.job)
            }
            "jobs.logs" => {
                let p: Logs = params(input)?;
                self.jobs.logs(&p.job, p.offset)
            }
            _ => Err(failure("method_not_found", method)),
        }
    }

    fn revision(&self, id: &str) -> Result<Revision> {
        Revision::load(&self.invocation.store.root, id)
            .ok()
            .filter(|revision| revision.tool == self.manifest.id)
            .ok_or_else(|| failure("not_found", "unknown Tool content revision"))
    }

    fn game(&self) -> Result<swofty_core::install::Game> {
        crate::commands::build::game(&self.invocation.store, self.game_dir.clone())
    }

    fn require(&self, allowed: bool, name: &str) -> Result<()> {
        if !allowed {
            return Err(failure(
                "permission_denied",
                format!("{name} permission is required"),
            ));
        }
        Ok(())
    }
}

fn params<T: DeserializeOwned>(input: Value) -> Result<T> {
    serde_json::from_value(input).map_err(|e| failure("invalid_params", e))
}

fn limit(n: Option<usize>) -> Result<usize> {
    let n = n.unwrap_or(50);
    if !(1..=200).contains(&n) {
        return Err(failure("invalid_params", "limit must be 1 to 200"));
    }
    Ok(n)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoParams {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LobbyPage {
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchivePage {
    prefix: Option<String>,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StockAsset {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourcePage {
    archive: String,
    filter: Option<String>,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fragment {
    archive: String,
    resource: String,
    index: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texture {
    archive: String,
    resource: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Import {
    file: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    revision: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GameJob {
    revision: String,
    profile: Option<String>,
    #[serde(default)]
    vr: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Status {
    job: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logs {
    job: String,
    #[serde(default)]
    offset: u64,
}
