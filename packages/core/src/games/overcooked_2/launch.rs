//! Starting Overcooked 2 with the Swofty Core: the Linux build through Doorstop's `LD_PRELOAD`, the Windows build
//! through Doorstop's `winhttp.dll` placed next to the exe for the session, on Windows or under Proton on Linux.
//!
//! The Windows launches give Doorstop its settings on the command line (`--doorstop-enabled`,
//! `--doorstop-target-assembly`) and never write a `doorstop_config.ini`: Doorstop is off by default, so a
//! `winhttp.dll` an unfinished session left behind does nothing when Steam starts the game, and Swofty Core only
//! ever loads in a launch the launcher made.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::core_dir::CoreDir;
use super::proton::Proton;
use crate::{Error, Result, io_err};

pub const LINUX_EXE: &str = "Overcooked2.x86_64";
pub const WINDOWS_EXE: &str = "Overcooked2.exe";
pub const DOORSTOP_DLL: &str = "winhttp.dll";
/// The settings file Doorstop reads next to the exe. The launcher never writes it; a copy someone else put there
/// is left alone.
pub const DOORSTOP_INI: &str = "doorstop_config.ini";
pub const STEAM_APP_ID: &str = "728880";
/// The loader the Linux build's ELF names; a system without it (NixOS) runs the game through `steam-run`.
pub const ELF_LOADER: &str = "/lib64/ld-linux-x86-64.so.2";
/// Wine loads the game folder's `winhttp.dll` (Doorstop) before its own.
pub const DOORSTOP_OVERRIDE: &str = "winhttp";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
}

impl Os {
    pub fn here() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Linux }
    }
}

/// What a Windows exe is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bits {
    X86,
    X64,
}

const PE_MACHINE_AMD64: u16 = 0x8664;

/// What the Windows exe `exe` is built for, from its PE header. Steam's Windows build of Overcooked 2 is 32-bit,
/// so an exe whose header can't be read counts as that.
pub fn exe_bits(exe: &Path) -> Bits {
    let machine = (|| {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(exe).ok()?;
        let mut dos = [0u8; 64];
        file.read_exact(&mut dos).ok()?;
        if &dos[..2] != b"MZ" {
            return None;
        }
        let pe = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]);
        file.seek(SeekFrom::Start(u64::from(pe))).ok()?;
        let mut head = [0u8; 6];
        file.read_exact(&mut head).ok()?;
        (&head[..4] == b"PE\0\0").then(|| u16::from_le_bytes([head[4], head[5]]))
    })();
    if machine == Some(PE_MACHINE_AMD64) {
        Bits::X64
    } else {
        Bits::X86
    }
}

/// Which build of the game Play starts, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// The Linux build, with Doorstop preloaded.
    Linux,
    /// The Windows build on Windows, with Doorstop's `winhttp.dll` beside it.
    Windows,
    /// The Windows build on Linux under Proton, with Doorstop's `winhttp.dll` beside it.
    Proton,
}

impl Build {
    pub fn exe(self) -> &'static str {
        match self {
            Self::Linux => LINUX_EXE,
            Self::Windows | Self::Proton => WINDOWS_EXE,
        }
    }

    /// How the game names the launcher's files.
    pub fn paths(self) -> Paths {
        match self {
            Self::Proton => Paths::Wine,
            Self::Linux | Self::Windows => Paths::Host,
        }
    }
}

/// How the game names a file of this computer: as the launcher does, or, for a Windows build under Wine, through
/// the `Z:` drive Wine maps to the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paths {
    #[default]
    Host,
    Wine,
}

impl Paths {
    /// `path` as the game opens it.
    pub fn show(self, path: &Path) -> PathBuf {
        match self {
            Self::Host => path.to_path_buf(),
            Self::Wine => {
                let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
                PathBuf::from(format!("Z:{}", abs.display().to_string().replace('/', "\\")))
            }
        }
    }

    /// A path the game gave back, as the launcher opens it. A Wine path names this computer's root through `Z:`.
    pub fn read(text: &str) -> PathBuf {
        if cfg!(windows) {
            return PathBuf::from(text);
        }
        crate::platform::process::host_path(text, None).unwrap_or_else(|| PathBuf::from(text))
    }

    /// The style of a path the game was given: a drive path on a system without drives was shown through Wine.
    pub fn of(text: &str) -> Self {
        let drive = text.as_bytes().get(1) == Some(&b':')
            && text.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
        if !cfg!(windows) && drive {
            Self::Wine
        } else {
            Self::Host
        }
    }
}

/// A file the launch puts in the game folder for the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Copy { from: PathBuf, to: PathBuf },
    Write { to: PathBuf, text: String },
}

impl Place {
    pub fn path(&self) -> &Path {
        match self {
            Self::Copy { to, .. } | Self::Write { to, .. } => to,
        }
    }

    /// What the file holds once placed.
    pub fn bytes(&self) -> Result<Vec<u8>> {
        match self {
            Self::Copy { from, .. } => std::fs::read(from).map_err(io_err(from)),
            Self::Write { text, .. } => Ok(text.as_bytes().to_vec()),
        }
    }
}

/// How Play starts the game: the program, its arguments and environment, and the files it places first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub build: Build,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub place: Vec<Place>,
    /// The game's exe, which the game process runs as.
    pub exe: PathBuf,
}

/// What [`plan`] needs to know about this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub os: Os,
    /// `LD_PRELOAD` as the launcher has it.
    pub ld_preload: Option<String>,
    /// The `steam-run` to wrap the Linux build in, when the system has no [`ELF_LOADER`].
    pub wrapper: Option<PathBuf>,
    /// The `steam-run` to run Proton in, when the system has one (NixOS), as F1 25's direct launch does.
    pub steam_run: Option<PathBuf>,
    /// `WINEDLLOVERRIDES` as the launcher has it.
    pub dll_overrides: Option<String>,
    /// The Proton that runs the Windows build on Linux, when [`Host::for_copy`] found one.
    pub proton: Option<Proton>,
}

impl Host {
    pub fn here() -> Self {
        let os = Os::here();
        let steam_run = (os == Os::Linux).then(|| which("steam-run")).flatten();
        let wrapper = steam_run.clone().filter(|_| !Path::new(ELF_LOADER).exists());
        Self {
            os,
            ld_preload: std::env::var("LD_PRELOAD").ok().filter(|v| !v.is_empty()),
            wrapper,
            steam_run,
            dll_overrides: std::env::var("WINEDLLOVERRIDES").ok().filter(|v| !v.is_empty()),
            proton: None,
        }
    }

    /// [`Host::here`] for the copy in `game_dir`, with the Proton it runs under when it is the Windows build on
    /// Linux; the data folder `root` holds the Wine prefix of a copy outside a Steam library.
    pub fn for_copy(game_dir: &Path, root: &Path) -> Result<Self> {
        let mut host = Self::here();
        if needs_proton(game_dir, host.os) {
            host.proton = Some(super::proton::find(game_dir, root)?);
        }
        Ok(host)
    }
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Whether the copy in `game_dir` is only the Windows build, which Linux runs under Proton.
pub fn needs_proton(game_dir: &Path, os: Os) -> bool {
    os == Os::Linux && !game_dir.join(LINUX_EXE).is_file() && game_dir.join(WINDOWS_EXE).is_file()
}

/// Which build of the game is in `game_dir`, and how `host` runs it.
pub fn build_in(game_dir: &Path, host: &Host) -> Result<Build> {
    let linux = game_dir.join(LINUX_EXE).is_file();
    let windows = game_dir.join(WINDOWS_EXE).is_file();
    match host.os {
        Os::Linux if linux => Ok(Build::Linux),
        Os::Windows if windows => Ok(Build::Windows),
        Os::Linux if windows && host.proton.is_some() => Ok(Build::Proton),
        Os::Linux if windows => Err(Error::Other(
            "this is the Windows build of Overcooked 2, which runs under Proton on Linux, and no Proton was found; \
             install one in Steam (search the Library for Proton), or install the Linux build (Properties > \
             Compatibility, untick forcing a compatibility tool)"
                .into(),
        )),
        _ => Err(Error::Other(format!(
            "{} has no {}",
            game_dir.display(),
            match host.os {
                Os::Linux => LINUX_EXE,
                Os::Windows => WINDOWS_EXE,
            }
        ))),
    }
}

/// The arguments that turn Doorstop on for one launch of the Windows build, loading `target`.
pub fn doorstop_args(target: &Path) -> Vec<String> {
    vec![
        "--doorstop-enabled".to_owned(),
        "true".to_owned(),
        "--doorstop-target-assembly".to_owned(),
        target.display().to_string(),
    ]
}

/// The argument that names the session file to the core, for a launch that can't give the game its own
/// environment: Steam's `-applaunch` on Windows.
pub const SESSION_ARG: &str = "-swofty-session";

/// What Swofty Core needs from a launch of the build in `game_dir`, however the game is started: its arguments,
/// its environment and the files put in the game folder first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreLaunch {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub place: Vec<Place>,
}

/// [`CoreLaunch`] for `build` in `game_dir` with `core`, playing the session at `session`. `ld_preload` and
/// `dll_overrides` are the `LD_PRELOAD` and `WINEDLLOVERRIDES` the launch already has, which Doorstop joins.
pub fn core_launch(
    build: Build,
    game_dir: &Path,
    core: &CoreDir,
    session: &Path,
    ld_preload: Option<&str>,
    dll_overrides: Option<&str>,
) -> CoreLaunch {
    let paths = build.paths();
    let session_dir = session.parent().unwrap_or(game_dir);
    let shown = |p: &Path| paths.show(p).display().to_string();
    let mut args = vec![
        "-logFile".to_owned(),
        shown(&session_dir.join(super::session::GAME_LOG_FILE)),
        SESSION_ARG.to_owned(),
        shown(session),
    ];
    let mut env = vec![(super::session::ENV.to_owned(), shown(session))];
    let doorstop = vec![Place::Copy {
        from: core.doorstop_windows(exe_bits(&game_dir.join(build.exe()))),
        to: game_dir.join(DOORSTOP_DLL),
    }];
    let place = match build {
        Build::Linux => {
            let preload = match ld_preload.filter(|p| !p.is_empty()) {
                Some(existing) => format!("{}:{existing}", core.doorstop_linux().display()),
                None => core.doorstop_linux().display().to_string(),
            };
            env.push(("DOORSTOP_ENABLED".into(), "1".into()));
            env.push((
                "DOORSTOP_TARGET_ASSEMBLY".into(),
                core.target_assembly().display().to_string(),
            ));
            env.push(("LD_PRELOAD".into(), preload));
            Vec::new()
        }
        Build::Windows => {
            args.extend(doorstop_args(&core.target_assembly()));
            doorstop
        }
        Build::Proton => {
            args.extend(doorstop_args(&paths.show(&core.target_assembly())));
            let overrides = crate::session::with_dll_override(dll_overrides, DOORSTOP_OVERRIDE)
                .or_else(|| dll_overrides.map(str::to_owned));
            if let Some(overrides) = overrides {
                env.push(("WINEDLLOVERRIDES".into(), overrides));
            }
            doorstop
        }
    };
    CoreLaunch { args, env, place }
}

/// The launch of the copy in `game_dir` with `core`, playing the session at `session`.
pub fn plan(game_dir: &Path, core: &CoreDir, session: &Path, host: &Host) -> Result<Plan> {
    let build = build_in(game_dir, host)?;
    let exe = game_dir.join(build.exe());
    let CoreLaunch {
        args: game_args,
        env: core_env,
        place,
    } = core_launch(
        build,
        game_dir,
        core,
        session,
        host.ld_preload.as_deref(),
        host.dll_overrides.as_deref(),
    );
    let mut env = vec![
        ("SteamAppId".to_owned(), STEAM_APP_ID.to_owned()),
        ("SteamGameId".to_owned(), STEAM_APP_ID.to_owned()),
    ];
    env.extend(core_env);
    let (program, args) = match build {
        Build::Linux => match &host.wrapper {
            Some(wrapper) => {
                let preload = env
                    .iter()
                    .position(|(k, _)| k == "LD_PRELOAD")
                    .map(|i| env.remove(i).1)
                    .unwrap_or_default();
                let mut wrapped = vec![
                    "env".to_owned(),
                    format!("LD_PRELOAD={preload}"),
                    exe.display().to_string(),
                ];
                wrapped.extend(game_args);
                (wrapper.clone(), wrapped)
            }
            None => (exe.clone(), game_args),
        },
        Build::Windows => (exe.clone(), game_args),
        Build::Proton => {
            let proton = host
                .proton
                .as_ref()
                .ok_or_else(|| Error::Other("no Proton to run the Windows build with".into()))?;
            env.extend(proton.env(game_dir));
            let mut chain: Vec<String> = Vec::new();
            if let Some(runtime) = &proton.runtime {
                chain.push(runtime.join(super::proton::RUNTIME_ENTRY).display().to_string());
                chain.push("--verb=waitforexitandrun".to_owned());
                chain.push("--".to_owned());
            }
            chain.push(proton.script().display().to_string());
            let (program, mut args) = match &host.steam_run {
                Some(steam_run) => (steam_run.clone(), chain),
                None => (PathBuf::from(chain.remove(0)), chain),
            };
            args.push("waitforexitandrun".to_owned());
            args.push(exe.display().to_string());
            args.extend(game_args);
            (program, args)
        }
    };
    Ok(Plan {
        build,
        program,
        args,
        cwd: game_dir.to_path_buf(),
        env,
        place,
        exe,
    })
}

/// Puts `place` in the game folder. A file of the same name already there is refused unless an earlier session
/// left it, so a player's own Doorstop or mod loader is never overwritten.
pub fn place_all(place: &[Place]) -> Result<Vec<PathBuf>> {
    let mut placed = Vec::new();
    for p in place {
        let to = p.path();
        let ours = match p {
            Place::Copy { from, to } => std::fs::read(from).ok() == std::fs::read(to).ok(),
            Place::Write { to, text } => std::fs::read_to_string(to).ok().as_ref() == Some(text),
        };
        if to.exists() && !ours {
            for done in &placed {
                std::fs::remove_file(done).ok();
            }
            return Err(Error::Other(format!(
                "{} is already in the game folder; take it out (another mod loader?) and press Play again",
                to.display()
            )));
        }
        match p {
            Place::Copy { from, to } => std::fs::copy(from, to).map(|_| ()),
            Place::Write { to, text } => std::fs::write(to, text),
        }
        .map_err(io_err(to))?;
        placed.push(to.to_path_buf());
    }
    Ok(placed)
}

impl Plan {
    /// Puts the plan's files in the game folder, as [`place_all`] does.
    pub fn place(&self) -> Result<Vec<PathBuf>> {
        place_all(&self.place)
    }

    /// Spawns the game with its output in `output`. Proton packs the game's environment into one Windows block,
    /// so under Proton the launcher's build-shell variables are left out, as F1 25's direct launch does.
    pub fn spawn(&self, output: &Path) -> Result<std::process::Child> {
        let out = std::fs::File::create(output).map_err(io_err(output))?;
        let err = out.try_clone().map_err(io_err(output))?;
        let mut command = Command::new(&self.program);
        command.args(&self.args).current_dir(&self.cwd);
        if self.build == Build::Proton {
            let overrides: BTreeMap<String, String> = self.env.iter().cloned().collect();
            command
                .env_clear()
                .envs(crate::session::game_env(std::env::vars(), &overrides));
        } else {
            command.envs(self.env.iter().map(|(k, v)| (k, v)));
        }
        command
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(|e| Error::Other(format!("could not start {}: {e}", self.program.display())))
    }
}
