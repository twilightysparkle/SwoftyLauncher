//! Browse, install, and run standalone Tools.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::tools::{
    Permissions, Platform, Tool, Tools, catalog,
    online::{self, Snapshot},
};
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::px;
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;

const CREATOR_DOCS: &str = "https://launcher.swofty.net/reference/tools/publishing";

#[derive(Default)]
pub(crate) struct ToolsPage {
    installed: Option<Result<Vec<Tool>, String>>,
    catalog: Option<Vec<catalog::Listing>>,
    catalog_loading: bool,
    catalog_error: Option<String>,
    busy: bool,
    running: BTreeSet<String>,
    lobby_channels: BTreeMap<String, SyncSender<Snapshot>>,
}

impl ToolsPage {
    pub(crate) fn new(data: &std::path::Path) -> Self {
        Self {
            installed: Some(Tools::new(data).list().map_err(|e| e.to_string())),
            ..Self::default()
        }
    }
}

impl Shell {
    pub(crate) fn standalone_tools_busy(&self) -> bool {
        self.tools.busy || !self.tools.running.is_empty()
    }

    pub(crate) fn has_installed_tools(&self) -> bool {
        self.tools
            .installed
            .as_ref()
            .is_some_and(|items| items.as_ref().is_ok_and(|tools| !tools.is_empty()))
    }

    pub(crate) fn installed_tools(&self) -> &[Tool] {
        match &self.tools.installed {
            Some(Ok(items)) => items,
            _ => &[],
        }
    }

    pub(crate) fn enter_tools(&mut self, cx: &mut Context<Self>) {
        if !self.tools.busy {
            self.set_tool_inventory(Tools::new(&self.store.root).list().map_err(|e| e.to_string()));
        }
        if self.tools.catalog.is_none() {
            self.fetch_tool_catalog(cx);
        }
    }

    fn set_tool_inventory(&mut self, installed: Result<Vec<Tool>, String>) {
        let had_tools = self.has_installed_tools();
        self.tools.installed = Some(installed);
        if had_tools != self.has_installed_tools() {
            self.navigation.cursor = None;
        }
    }

    pub(crate) fn publish_tool_lobbies(&self) {
        let channels = &self.tools.lobby_channels;
        if channels.is_empty() {
            return;
        }
        let session = self.account.session.as_ref();
        let binding = session.map(|session| online::binding(&session.token));
        let lobby = binding
            .as_deref()
            .filter(|_| self.account.allowed() || self.account.coop())
            .and_then(|account| self.rooms.tool_lobby(account));
        let snapshot = Snapshot { binding, lobby };
        for channel in channels.values() {
            let _ = channel.try_send(snapshot.clone());
        }
    }

    pub(crate) fn tools_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.tools;
        let installed = state.installed.as_ref().and_then(|items| items.as_ref().ok());
        let actions = h_flex()
            .gap(px(8.))
            .flex_wrap()
            .child(
                Button::new("tool-install-package")
                    .primary()
                    .label(tr("Install package…"))
                    .disabled(state.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_tool(window, cx))),
            )
            .child(
                Button::new("tool-catalog")
                    .outline()
                    .label(if state.catalog.is_some() {
                        tr("Refresh catalog")
                    } else {
                        tr("Browse catalog")
                    })
                    .disabled(state.catalog_loading)
                    .on_click(cx.listener(|this, _, _, cx| this.fetch_tool_catalog(cx))),
            )
            .child(
                Button::new("tool-publish")
                    .outline()
                    .label(tr("Publish a Tool"))
                    .on_click(|_, _, cx| cx.open_url(CREATOR_DOCS)),
            );
        let mut section = v_flex()
            .px(px(GUTTER))
            .pb(px(24.))
            .gap(px(12.))
            .child(div().text_xl().text_color(p.text).child(tr("Standalone Tools")))
            .child(actions);
        if state.busy {
            section = section.child(div().text_color(p.text_muted).child(tr("Working…")));
        }
        if let Some(Err(error)) = &state.installed {
            section = section.child(div().text_color(p.text_muted).child(error.clone()));
        }
        if let Some(installed) = installed {
            if installed.is_empty() && !state.busy {
                section = section.child(
                    div()
                        .text_color(p.text_muted)
                        .child(tr("No standalone Tools installed")),
                );
            }
            for (i, tool) in installed.iter().enumerate() {
                section = section.child(self.installed_tool(tool, p, cx).enter_nth(
                    SharedString::from(format!("tool-installed-{}", tool.manifest.id)),
                    i,
                    Enter::Rise(6.),
                ));
            }
        }
        if state.catalog_loading {
            section = section.child(div().text_color(p.text_muted).child(tr("Loading Tool catalog…")));
        }
        if let Some(error) = &state.catalog_error {
            section = section.child(div().text_color(p.text_muted).child(error.clone()));
        }
        if let Some(catalog) = &state.catalog {
            section = section.child(
                div()
                    .text_lg()
                    .pt(px(8.))
                    .text_color(p.text)
                    .child(tr("Tool catalog")),
            );
            if catalog.is_empty() {
                section = section.child(
                    div()
                        .text_color(p.text_muted)
                        .child(tr("No Tools available for this platform")),
                );
            }
            let mut shown = 0;
            for tool in catalog {
                let current =
                    installed.and_then(|items| items.iter().find(|item| item.manifest.id == tool.id));
                let busy = state.busy || state.running.contains(&tool.id);
                if current.is_some_and(|item| item.manifest.version >= tool.version) {
                    continue;
                }
                let label = if current.is_some() {
                    tr("Update")
                } else {
                    tr("Install")
                };
                let listing = tool.clone();
                shown += 1;
                let nth = shown - 1;
                section = section.child(
                    tool_row(
                        &tool.name,
                        &tool.publisher,
                        &tool.version.to_string(),
                        &tool.description,
                        p,
                        Button::new(SharedString::from(format!("tool-get-{}", tool.id)))
                            .outline()
                            .label(label)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let listing = listing.clone();
                                this.change_tools(window, cx, move |tools| {
                                    tools.install_release(&listing).map(|item| {
                                        trf!(
                                            "Installed {name} {version}",
                                            name = item.manifest.name,
                                            version = item.manifest.version
                                        )
                                    })
                                });
                            })),
                    )
                    .enter_nth(
                        SharedString::from(format!("tool-catalog-{}", tool.id)),
                        nth,
                        Enter::Rise(6.),
                    ),
                );
            }
        }
        section.into_any_element()
    }

    fn installed_tool(&self, tool: &Tool, p: Palette, cx: &mut Context<Self>) -> Div {
        let m = &tool.manifest;
        let permissions = m.permissions;
        let online_access = permissions.account_read || permissions.lobby_read;
        let grants = [
            (permissions.game_content, tr("Build game content")),
            (permissions.game_launch, tr("Launch F1 25")),
            (permissions.account_read, tr("Read your Launcher profile")),
            (permissions.lobby_read, tr("Read lobby details")),
        ];
        let running = self.tools.running.contains(&m.id);
        let disabled = self.tools.busy || running;
        let open = m.id.clone();
        let access = m.id.clone();
        let remove = m.id.clone();
        let actions = h_flex()
            .gap(px(8.))
            .flex_wrap()
            .items_center()
            .child(
                Button::new(SharedString::from(format!("tool-open-{}", m.id)))
                    .primary()
                    .label(if running { tr("Running") } else { tr("Open") })
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_tool(&open, Permissions::default(), window, cx)
                    })),
            )
            .when(grants.iter().any(|(requested, _)| *requested), |d| {
                d.child(
                    Button::new(SharedString::from(format!("tool-open-access-{}", m.id)))
                        .outline()
                        .label(if online_access {
                            tr("Open with requested access")
                        } else if permissions.game_launch {
                            tr("Open with game launch access")
                        } else {
                            tr("Open with game content access")
                        })
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_tool(&access, permissions, window, cx)
                        })),
                )
            })
            .child(
                Button::new(SharedString::from(format!("tool-remove-{}", m.id)))
                    .outline()
                    .label(tr("Remove"))
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let id = remove.clone();
                        this.change_tools(window, cx, move |tools| {
                            tools.remove(&id).map(|()| tr("Tool removed").to_owned())
                        });
                    })),
            );
        tool_row(
            &m.name,
            &m.publisher,
            &m.version.to_string(),
            &m.description,
            p,
            v_flex()
                .gap(px(6.))
                .when(online_access, |d| {
                    d.child(
                        div().text_sm().text_color(p.text_muted).child(
                            grants
                                .iter()
                                .filter_map(|(requested, label)| requested.then_some(*label))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                    )
                })
                .child(actions),
        )
    }

    fn pick_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Install Tool package").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.change_tools(window, cx, move |tools| {
                    tools.install(&path).map(|item| {
                        trf!(
                            "Installed {name} {version}",
                            name = item.manifest.name,
                            version = item.manifest.version
                        )
                    })
                });
            })
            .ok();
        })
        .detach();
    }

    fn change_tools(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Tools) -> swofty_core::Result<String> + Send + 'static,
    ) {
        if self.tools.busy {
            return;
        }
        self.tools.busy = true;
        let tools = Tools::new(&self.store.root);
        cx.spawn_in(window, async move |this, cx| {
            let (result, installed) = cx
                .background_executor()
                .spawn(async move {
                    let result = change(&tools);
                    (result, tools.list().map_err(|e| e.to_string()))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.set_tool_inventory(installed);
                this.tools.busy = false;
                match result {
                    Ok(message) => window.notify(Notification::success(message), cx),
                    Err(e) => window.notify(Notification::error(e.to_string()), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn fetch_tool_catalog(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.tools;
        if state.catalog_loading {
            return;
        }
        state.catalog_loading = true;
        state.catalog_error = None;
        cx.spawn(async move |this, cx| {
            let catalog = cx
                .background_executor()
                .spawn(async { catalog::Catalog::fetch() })
                .await;
            this.update(cx, |this, cx| {
                let state = &mut this.tools;
                state.catalog_loading = false;
                match catalog {
                    Ok(catalog) => {
                        state.catalog = Some(
                            catalog
                                .tools
                                .into_iter()
                                .filter(|tool| {
                                    Platform::current()
                                        .is_some_and(|platform| tool.packages.contains_key(&platform))
                                })
                                .collect(),
                        );
                    }
                    Err(e) => state.catalog_error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn open_tool(
        &mut self,
        id: &str,
        access: Permissions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cli) = crate::services::game::cli_path(&self.store) else {
            window.notify(Notification::error(tr("Swofty command not found")), cx);
            return;
        };
        let id = id.to_owned();
        if !self.tools.running.insert(id.clone()) {
            return;
        }
        let receiver = access.lobby_read.then(|| {
            let (send, receive) = mpsc::sync_channel(1);
            self.tools.lobby_channels.insert(id.clone(), send);
            self.publish_tool_lobbies();
            receive
        });
        let root = self.store.root.clone();
        let profile = self.library.profile.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn({
                    let id = id.clone();
                    async move {
                        let mut command = Command::new(cli);
                        command
                            .arg("--data-dir")
                            .arg(root)
                            .arg(format!("--profile={profile}"))
                            .args(["tools", "run", &id]);
                        if access.game_content || access.game_launch {
                            command.arg("--allow-game-access");
                        }
                        if access.account_read {
                            command.arg("--allow-account-access");
                        }
                        if access.lobby_read {
                            command.args(["--allow-lobby-access", "--launcher-lobby"]);
                        }
                        #[cfg(windows)]
                        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
                        let mut child = command
                            .stdin(if receiver.is_some() {
                                Stdio::piped()
                            } else {
                                Stdio::null()
                            })
                            .stdout(Stdio::null())
                            .stderr(Stdio::piped())
                            .spawn()
                            .map_err(|e| e.to_string())?;
                        if let (Some(receiver), Some(mut stdin)) = (receiver, child.stdin.take()) {
                            std::thread::spawn(move || {
                                for state in receiver {
                                    let Ok(mut bytes) = serde_json::to_vec(&state) else {
                                        continue;
                                    };
                                    bytes.push(b'\n');
                                    if bytes.len() as u64 <= online::MAX_SNAPSHOT
                                        && stdin.write_all(&bytes).is_err()
                                    {
                                        break;
                                    }
                                }
                            });
                        }
                        let output = child.wait_with_output().map_err(|e| e.to_string())?;
                        if output.status.success() {
                            Ok(())
                        } else {
                            Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
                        }
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.tools.running.remove(&id);
                this.tools.lobby_channels.remove(&id);
                if let Err(e) = result {
                    window.notify(Notification::error(e), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

fn tool_row(
    name: &str,
    publisher: &str,
    version: &str,
    description: &str,
    p: Palette,
    actions: impl IntoElement,
) -> Div {
    v_flex()
        .gap(px(6.))
        .p(px(12.))
        .border_1()
        .border_color(p.border)
        .rounded(px(6.))
        .child(div().text_color(p.text).child(name.to_owned()))
        .child(
            div()
                .text_sm()
                .text_color(p.text_muted)
                .child(format!("{publisher} · {version}")),
        )
        .child(div().text_color(p.text_muted).child(description.to_owned()))
        .child(actions)
}
