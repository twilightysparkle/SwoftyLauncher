// The SWOFTY menu: a full page in the game's own Settings style, built from the game's Settings components (header
// with the back button, a tab per page, the titled panel with option rows, toggles, selectors and sliders), so focus,
// controller, mouse and back behave as they do in Settings. The game's options menu hosts it the way it hosts
// Settings; anywhere else (the main menu's SWOFTY button, std.menu.open()) it mounts on its own layer.
define(["require", "exports", "./log", "./events", "./guard", "./game", "../std/strings"], function (require, exports, log, events, guard, game, strings) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const MODULES = {
        Focusable: "common/components/Focusable",
        Focus: "common/core/Focus",
        Input: "common/core/Input",
        InputHelper: "common/core/InputHelper",
        CSSUtil: "common/util/CSSUtil",
        Layer: "common/components/Layer",
        StandardBackground: "common/components/StandardBackground",
        Tab: "common/components/Tab",
        ScrollPane: "common/components/ScrollPane",
        ListStepper: "common/components/ListStepper",
        TabBarWithInputIcons: "project/components/TabBarWithInputIcons",
        Panel: "project/components/PanelWithFocusableChildren",
        CheckBox: "project/components/CheckBox",
        Slider: "project/components/Slider",
        InfoPanelSubTitle: "project/components/InfoPanelSubTitle",
        SettingsHeader: "project/modules/options/SettingsHeader",
        ControlContextPriority: "config/ControlContextPriority",
        LayerPriority: "project/utils/VoltaLayerPriority",
        FocusPriority: "project/utils/VoltaModuleFocusPriority",
    };
    const CONTEXT = "SwoftySettings";
    const LOG_LINES = 200;
    const LOG_REFRESH_MS = 250;

    const pages = [];
    const bus = new events.Bus();
    let preact = null;
    let info = null;
    let m = null;
    let Page = null;
    let Host = null;
    let host = null;
    let root = null;
    let active = null;
    let standalone = false;
    let pendingOpen = false;
    let loading = null;
    let current = "addons";

    function setup(p, coreInfo) {
        preact = p;
        info = coreInfo;
    }

    function addPage(page, owner) {
        if (!page || typeof page.id !== "string" || !page.id)
            throw new TypeError("menu.addPage(): the page needs an id");
        const builtin = (!owner || owner === "core") && typeof page.builtin === "function" ? page.builtin : null;
        if (!builtin && typeof page.render !== "function" && typeof page.component !== "function")
            throw new TypeError("menu.addPage(" + page.id + "): the page needs render() or component");
        const id = (owner && owner !== "core" ? owner + ":" : "") + page.id;
        const entry = { id, title: String(page.title || page.id), render: page.render, component: page.component, builtin, owner: owner || "core", order: Number(page.order) || 0 };
        const existing = pages.findIndex((p) => p.id === id);
        if (existing >= 0)
            pages[existing] = entry;
        else
            pages.push(entry);
        update();
        return {
            id,
            remove() {
                const i = pages.indexOf(entry);
                if (i >= 0) {
                    pages.splice(i, 1);
                    if (current === id)
                        current = "addons";
                    update();
                }
            },
            open() { open(id); },
        };
    }

    function removeOwner(owner) {
        for (let i = pages.length - 1; i >= 0; --i) {
            if (pages[i].owner === owner)
                pages.splice(i, 1);
        }
        if (!pages.some((p) => p.id === current))
            current = "addons";
        update();
    }

    function ordered() {
        const core = pages.filter((p) => p.owner === "core").sort((a, b) => a.order - b.order);
        const added = pages.filter((p) => p.owner !== "core").map((p, i) => ({ p, i })).sort((a, b) => a.p.order - b.p.order || a.i - b.i).map((x) => x.p);
        const tail = core.filter((p) => p.order >= 100);
        return core.filter((p) => p.order < 100).concat(added, tail);
    }

    function update() {
        if (active)
            active.setState({ tick: (active.state.tick || 0) + 1 });
    }

    function pick(pageId) {
        if (pageId && pages.some((p) => p.id === pageId))
            current = pageId;
        if (!pages.some((p) => p.id === current))
            current = ordered()[0] ? ordered()[0].id : "addons";
    }

    function open(pageId) {
        if (!preact)
            return;
        pick(pageId);
        if (active) {
            update();
            return;
        }
        if (!Page) {
            pendingOpen = true;
            return;
        }
        if (!root || !root.parentNode) {
            root = document.createElement("div");
            root.className = "swofty-menu-root";
            root.setAttribute("data-swofty", "menu");
            document.body.appendChild(root);
            preact.render(preact.h(Host, null), root);
        }
        standalone = true;
        if (host)
            host.forceUpdate();
    }

    function close() {
        pendingOpen = false;
        if (active && typeof active.props.onGoBack === "function")
            active.props.onGoBack();
    }

    function closeStandalone() {
        standalone = false;
        if (host)
            host.forceUpdate();
    }

    function element(props) {
        if (!Page)
            return null;
        return preact.h(Page, Object.assign({
            focusBarrier: m.Focus.Barrier.Input_Hover_Spatial | m.Focus.Barrier.InputUnhandled,
            focusModulePriority: m.FocusPriority.VoltaModuleFocusPriority.Options,
        }, props));
    }

    function h() {
        return preact.h.apply(null, arguments);
    }

    function text(value) {
        return strings.text(value);
    }

    function meta(value, failed) {
        return h("div", { className: "swofty-settings-meta" + (failed ? " swofty-settings-failed" : "") }, value);
    }

    function note(value, key) {
        return h("div", { key, className: "swofty-settings-text" }, value);
    }

    function optionValueLabel(o) {
        if (o.type === "toggle")
            return o.value ? "On" : "Off";
        if (o.type === "choice") {
            const v = o.values.find((x) => x.value === o.value);
            return v ? v.label : String(o.value);
        }
        return o.value === undefined || o.value === null ? "-" : String(o.value);
    }

    function sliderValue(o, v) {
        const step = Number(o.step) || 1;
        const lo = typeof o.min === "number" ? o.min : 0;
        const hi = typeof o.max === "number" ? o.max : 100;
        const n = Math.round(Math.min(hi, Math.max(lo, Number(v) || 0)) / step) * step;
        return Number(n.toFixed(6));
    }

    function optionControl(addon, o) {
        const set = (value) => {
            if (value !== o.value)
                info.setOption(addon, o.key, value);
        };
        const label = text(o.label);
        if (o.type === "toggle")
            return h(m.CheckBox.CheckBox, { rootClassName: "Settings_checkbox", label, toggled: !!o.value, onToggle: (v) => set(!!v) });
        if (o.type === "choice" && o.values.length) {
            const i = o.values.findIndex((x) => x.value === o.value);
            return h(m.ListStepper.ListStepper, {
                rootClassName: "Settings_stepper", label, items: o.values.map((x) => x.label), listIndex: i < 0 ? 0 : i,
                wrapValue: true, modal: false, onChange: (n) => { const v = o.values[n]; if (v) set(v.value); },
            });
        }
        if (o.type === "slider") {
            return h(m.Slider.Slider, {
                rootClassName: "Settings_slider", label, step: Number(o.step) || 1,
                min: typeof o.min === "number" ? o.min : 0, max: typeof o.max === "number" ? o.max : 100,
                value: sliderValue(o, o.value), formatter: (v) => String(sliderValue(o, v)), onChange: (v) => set(sliderValue(o, v)),
            });
        }
        return h(m.ListStepper.ListStepper, { rootClassName: "Settings_stepper", label, items: [optionValueLabel(o)], listIndex: 0, disabled: true, modal: false });
    }

    function AddonsPage(hints) {
        const list = info.addons();
        if (!list.length)
            return [note("No addons are on. Turn them on in Swofty Launcher's F1 Manager 2024 library.", "empty")];
        const out = [];
        for (const a of list) {
            const failed = a.status === "failed";
            const details = failed ? "Failed: " + a.error : ["v" + a.version, a.author ? "by " + a.author : null].filter(Boolean).join("  ·  ");
            out.push(h(m.InfoPanelSubTitle.InfoPanelSubTitle, { key: "addon:" + a.id, label: text(a.name), modifiers: "marginTop-20" }, meta(details, failed)));
            if (failed || !info.options)
                continue;
            for (const o of info.options(a.id)) {
                const key = a.id + ":" + o.key;
                hints[key] = o.description || "";
                out.push(h("div", { key: "option:" + key, className: "swofty-settings-option", ref: (el) => { if (el) el.__swoftyHint = key; } }, optionControl(a.id, o)));
            }
        }
        return out;
    }

    function TracksPage() {
        const list = info.tracks();
        if (!list.length)
            return [note("No custom tracks are on. Turn a track addon on in Swofty Launcher's F1 Manager 2024 library.", "empty")];
        const out = [];
        for (const t of list) {
            const key = t.addon + ":" + t.slot;
            out.push(h(m.InfoPanelSubTitle.InfoPanelSubTitle, { key: "track:" + key, label: text(t.name), modifiers: "marginTop-20" },
                meta([t.addonName, t.version ? "v" + t.version : null].filter(Boolean).join("  ·  "))));
            out.push(h("div", { key: "detail:" + key, className: "swofty-settings-detail" },
                t.icon ? h("img", { className: "swofty-settings-icon", src: t.icon }) : null,
                h("div", { className: "swofty-settings-text" },
                    [t.country, t.place, t.laps ? t.laps + " laps" : null, t.lengthKm ? t.lengthKm.toFixed(3) + " km" : null].filter(Boolean).join("  ·  "))));
        }
        return out;
    }

    function AboutPage() {
        const rows = [
            ["Swofty Std", "v" + info.std, "The standard library for F1 Manager 2024 addons"],
            ["Swofty Core", "v" + info.version, "The in-game loader"],
        ];
        if (info.launcher())
            rows.push(["Swofty Launcher", "v" + info.launcher(), "Built this game session"]);
        const out = [];
        for (const r of rows) {
            out.push(h(m.InfoPanelSubTitle.InfoPanelSubTitle, { key: "about:" + r[0], label: text(r[0]), modifiers: "marginTop-20" }, meta(r[1])));
            out.push(note(r[2], "about-text:" + r[0]));
        }
        out.push(note("launcher.swofty.net", "url"));
        return out;
    }

    function LogPage() {
        return log.lines().slice(-LOG_LINES).map((l, i) => h("div", { key: i, className: "swofty-settings-log swofty-settings-log-" + l.level }, log.format(l)));
    }

    function hintKeyOf(node) {
        for (let n = node, depth = 0; n && depth < 12; n = n.parentNode, ++depth) {
            if (n.__swoftyHint)
                return n.__swoftyHint;
        }
        return null;
    }

    function definePage() {
        const Component = preact.Component;
        class SwoftySettings extends Component {
            constructor(props) {
                super(props);
                this.state = { tick: 0, hint: null };
                this.hints = {};
                this.logTimer = 0;
                this.inputs = new m.InputHelper.InputHelper(this);
                this.onBack = () => { if (typeof this.props.onGoBack === "function") this.props.onGoBack(); };
                this.onTab = (id) => {
                    if (id === current)
                        return;
                    current = id;
                    this.setState({ tick: this.state.tick + 1, hint: null });
                };
                this.onFocus = (e) => {
                    let key = null;
                    try {
                        key = hintKeyOf(m.Focus.getFocuableBase(e.currentFocusKey));
                    }
                    catch (err) { }
                    if (key !== this.state.hint)
                        this.setState({ hint: key });
                };
                this.onLog = () => {
                    if (current !== "log" || this.logTimer)
                        return;
                    this.logTimer = setTimeout(() => {
                        this.logTimer = 0;
                        if (active === this && current === "log")
                            this.setState({ tick: this.state.tick + 1 });
                    }, LOG_REFRESH_MS);
                };
            }
            componentWillMount() {
                active = this;
                m.Focus.onChange.add(this.onFocus);
                this.logHandle = log.onLine(this.onLog);
                try {
                    m.Input.createExtendedUIControlContext(CONTEXT, m.ControlContextPriority.ControlContextPriority.Settings).enable();
                }
                catch (e) {
                    log.core.warn("the SWOFTY menu's input context failed", e);
                }
                bus.emit("open", { page: current });
            }
            componentWillUnmount() {
                if (active === this)
                    active = null;
                m.Focus.onChange.remove(this.onFocus);
                if (this.logHandle)
                    this.logHandle.remove();
                clearTimeout(this.logTimer);
                try {
                    const context = m.Input.getControlContext(CONTEXT);
                    if (context)
                        context.destroy();
                }
                catch (e) { }
                bus.emit("close", {});
            }
            renderPage(page) {
                const props = { close, tick: this.state.tick };
                try {
                    if (page.builtin)
                        return page.builtin(this.hints);
                    if (page.component)
                        return h(guard.guardType(preact, page.component, page.owner), props);
                    return page.render(props);
                }
                catch (e) {
                    log.scoped(page.owner).error("menu page " + page.id + " failed to render", e);
                    return note("This page failed to render. See the log.", "failed");
                }
            }
            renderHint(page) {
                const description = this.state.hint ? this.hints[this.state.hint] : "";
                const bridgeNote = page && page.id === "addons" && Object.keys(this.hints).length && info.bridged && !info.bridged()
                    ? "Changes here apply in this screen; set them in Swofty Launcher to apply everywhere."
                    : "";
                return h("div", { className: "swofty-settings-hint" },
                    h("div", { className: "Settings_divider" }),
                    h("div", { className: "swofty-settings-description" }, description || ""),
                    bridgeNote ? h("div", { key: "bridge", className: "swofty-settings-note swofty-note" }, bridgeNote) : null);
            }
            render() {
                const list = ordered();
                const page = list.find((p) => p.id === current) || list[0];
                const tabs = list.map((p, i) => h(m.Tab.Tab, {
                    key: p.id, rootClassName: "Settings_tab", label: text(p.title), tabID: p.id,
                    modifiers: i === 0 ? "left" : (i === list.length - 1 ? "right" : undefined),
                }));
                this.hints = {};
                const body = page ? this.renderPage(page) : null;
                return h(m.Layer.Layer, { rootClassName: "Settings_root swofty-settings", layerPriority: m.LayerPriority.VoltaLayerPriority.OptionsMenu },
                    h(m.StandardBackground.StandardBackground, { modifiers: "show noteamGradient" }),
                    h("div", { className: "Settings_content" },
                        h(m.SettingsHeader.SettingsHeader, { onBack: this.onBack, manualFocusKey: this.inputs.get("header"), focusable: false, breadcrumbs: [{ label: "SWOFTY" }] }),
                        h("div", { className: "Settings_tabBarContainer" },
                            h(m.TabBarWithInputIcons.TabBarWithInputIcons, { manualFocusKey: this.inputs.get("tabs"), toggledID: page ? page.id : undefined, onChange: this.onTab, tabs })),
                        h(m.Panel.TitledPanelWithFocusableChildren, { title: page ? text(page.title) : "", modifiers: "noBottomMargin focused", rootClassName: "Settings_focusablePanel" },
                            h(m.ScrollPane.ScrollPane, { key: "page:" + (page ? page.id : ""), rootClassName: "Settings_panelContent swofty-settings-scroll" }, body),
                            this.renderHint(page))));
            }
        }
        Page = m.Focusable.decorate(SwoftySettings);
        Host = class extends Component {
            componentDidMount() {
                host = this;
            }
            componentWillUnmount() {
                if (host === this)
                    host = null;
            }
            render() {
                return standalone ? element({ onGoBack: closeStandalone }) : null;
            }
        };
    }

    function load() {
        if (loading)
            return loading;
        loading = game.loadAll(Object.values(MODULES)).then((loaded) => {
            const out = {};
            const missing = [];
            for (const name of Object.keys(MODULES)) {
                out[name] = loaded[MODULES[name]];
                if (!out[name])
                    missing.push(MODULES[name]);
            }
            if (missing.length) {
                log.core.error("the SWOFTY menu needs the game's Settings components; missing: " + missing.join(", "));
                return false;
            }
            m = out;
            try {
                m.CSSUtil.loadCSS("project/components/options/Settings");
            }
            catch (e) { }
            definePage();
            if (pendingOpen) {
                pendingOpen = false;
                open();
            }
            return true;
        });
        return loading;
    }

    function install() {
        addPage({ id: "addons", title: "Addons", order: 0, builtin: AddonsPage });
        addPage({ id: "tracks", title: "Tracks", order: 1, builtin: TracksPage });
        addPage({ id: "about", title: "About", order: 100, builtin: AboutPage });
        addPage({ id: "log", title: "Log", order: 101, builtin: LogPage });
    }

    exports.setup = setup;
    exports.install = install;
    exports.load = load;
    exports.addPage = addPage;
    exports.removeOwner = removeOwner;
    exports.open = open;
    exports.close = close;
    exports.element = element;
    exports.isOpen = () => !!active;
    exports.on = (name, callback, owner) => bus.on(name, callback, owner);
    exports.refresh = () => update();
    exports.pages = () => ordered().map((p) => ({ id: p.id, title: p.title, owner: p.owner }));
});
