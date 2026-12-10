---
title: Package and publish standalone Tools
description: Give a desktop application its own install, update and launch flow in Swofty Launcher.
---

# Package and publish standalone Tools

A Tool is a desktop application that Swofty Launcher installs and starts as its own process. Ship a native executable or a self-contained build of your application, along with its libraries and assets. A Tool can use [Tool IPC](./ipc) to inspect game assets, build content and start a session with its output.

## Build a package

Put `swofty-tool.json` at the root of a ZIP and use the `.swoftytool` extension. You can put multiple platform builds in one archive or make a separate archive for each platform.

```text
paint-suite.swoftytool
├── swofty-tool.json
├── windows/
│   ├── PaintSuite.exe
│   └── graphics.dll
└── linux/
    ├── paint-suite
    └── lib/
```

```json
{
  "schema_version": 1,
  "ipc_version": 1,
  "id": "yourstudio.paint-suite",
  "name": "Paint Suite",
  "publisher": "Your Studio",
  "description": "Inspect stock textures and build liveries for F1 25.",
  "version": "1.0.0",
  "entrypoints": {
    "windows-x86_64": "windows/PaintSuite.exe",
    "linux-x86_64": "linux/paint-suite"
  },
  "permissions": {
    "game_content": true,
    "game_launch": true
  }
}
```

| Field | Meaning |
|---|---|
| `schema_version` | Package format version. Set it to `1`. |
| `ipc_version` | IPC major version. Set it to `1`. |
| `id` | Stable identifier with at least two dot-separated components. Use lowercase ASCII letters, digits, underscores and hyphens, up to 96 bytes total. Use a namespace you control. |
| `name`, `publisher`, `description` | Display text. Name and publisher are limited to 120 bytes each, description to 1,024 bytes. |
| `version` | Semantic version of the app. Use the same version and publisher in all platform packages for one release. |
| `entrypoints` | One or more relative executable paths, keyed by `windows-x86_64`, `windows-aarch64`, `linux-x86_64` or `linux-aarch64`. Windows paths end in `.exe`. |
| `permissions` | Optional. Request `game_content` to stage and build exports. Request both `game_content` and `game_launch` to start F1 25 with an export. Request `account_read` for the signed-in Launcher profile, or `lobby_read` for public race lobbies and the active Launcher lobby. Each permission defaults to `false`. Players see the requested access before granting it for an opening. |

Archive paths use UTF-8 and forward slashes. Paths must be portable across Windows and Linux and stay within the archive. Use regular files and directories with unique case-insensitive paths. The compressed limit is 2 GiB, the expanded limit is 4 GiB and the entry limit is 40,000.

The Launcher extracts to a private version directory, checks the entrypoints and switches the installed version after extraction succeeds. It runs the entrypoint directly with the working directory set to its parent. Include dependencies with your application and write projects and preferences to `SWOFTY_TOOL_WORKSPACE`. The install directory can be replaced during updates. Keep the entrypoint alive for as long as the app needs IPC.

```sh
cd package-root
zip -r ../paint-suite-1.0.0.swoftytool swofty-tool.json windows linux
cd ..
swofty tools inspect paint-suite-1.0.0.swoftytool
swofty tools install paint-suite-1.0.0.swoftytool
swofty tools run yourstudio.paint-suite --allow-game-access
```

Players can do the same locally with **Tools → Install package…**, then **Open** or the **Open with … access** button. Installation copies the package. The app starts when the player opens it. Updates and removal require the app and its running game jobs to close. Removal keeps workspace files and staged exports.

## Upload a release

1. Upload each `.swoftytool` as a release asset in a repository you control, or host it on an HTTPS release service. Use versioned URLs and keep each version's bytes fixed.
2. Generate the catalog listing from your local copy of the uploaded archive. The command records its exact byte size and SHA-256 for the Launcher to verify before installation.
3. Submit the listing in a pull request to the Launcher repository, in [the standalone Tool catalog](https://github.com/Swofty-Developments/SwoftyLauncher/blob/main/docs/public/standalone-tools/v1.json). Include one entry per Tool ID. For separate platform archives, combine the generated `packages` maps into the one entry.
4. For an update, upload new assets under a new version, then replace your catalog entry. The new version appears as **Update** on the Tools page after the catalog is published and refreshed.

```sh
gh release upload v1.0.0 paint-suite-1.0.0.swoftytool --repo yourstudio/paint-suite

swofty tools listing paint-suite-1.0.0.swoftytool \
  https://github.com/yourstudio/paint-suite/releases/download/v1.0.0/paint-suite-1.0.0.swoftytool
```

The catalog is reviewed through the Launcher repository. You can also distribute the package directly to users for local installation.
