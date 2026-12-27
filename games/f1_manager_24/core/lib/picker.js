// The New Career season picker: two real frontend screens (the picker, id 900, and the team step, id 901) built from
// the game's own components, in the look of the Scenario Mode selection and the team select, plus the "Building your
// season" overlay and the start flow around the stock career creation. With no career type in the registry nothing
// here is installed and New Career is stock. Stock pictures are referenced by the game's own paths at runtime.
define(["require", "exports", "./log", "./quiet", "./game", "./style", "../std/strings", "../std/career"], function (require, exports, log, quiet, game, style, strings, career) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const PICKER_ID = 900;
    const TEAMS_ID = 901;
    const STOCK_TEXTURE = "Frontend/NewCareer";
    const CAREER_SETTINGS_CSS = "project/components/Frontend/ScenarioMode/ScenarioDLCSelection";

    const OPTIONAL = new Set(["Dialog", "DialogTypes"]);

    const MODULES = {
        preact: "common/lib/preact",
        Focusable: "common/components/Focusable",
        FDiv: "common/components/FDiv",
        Focus: "common/core/Focus",
        Input: "common/core/Input",
        InputTypes: "common/core/InputTypes",
        Engine: "common/core/Engine",
        DS: "common/core/DataStore",
        Localisation: "common/core/Localisation",
        CSSUtil: "common/util/CSSUtil",
        classnames: "common/lib/classnames",
        StandardBackground: "common/components/StandardBackground",
        Layer: "common/components/Layer",
        Icon: "common/components/Icon",
        TeamLogo: "project/components/TeamLogo",
        ButtonBehaviour: "common/components/ButtonBehaviour",
        Dialog: "project/modules/dialogsModule/components/HorizontalDialogBox",
        DialogTypes: "project/modules/dialogsModule/data/DialogTypes",
        Nav: "project/utils/FrontendNavigation",
        Screens: "project/data/FrontendScreens",
        FrontendData: "project/data/FrontendData",
        Header: "project/modules/teamManagement/TeamManagementHeader",
        ContinueButton: "project/components/ContinueButton",
        ContinueButtonHeader: "project/components/ContinueButtonHeader",
        FrontendTextureButton: "project/modules/frontend/components/FrontendTextureButton",
        FadeToBlack: "project/modules/frontend/components/FadeToBlack",
        SimpleButton: "project/components/SimpleButton",
        Priority: "project/utils/VoltaModuleFocusPriority",
        LayerPriority: "project/utils/VoltaLayerPriority",
    };
    const STYLES = [CAREER_SETTINGS_CSS, "project/components/Frontend/TeamSelectMenu", "project/components/TeamIconButton"];

    let m = null;
    let h = null;
    let uiRoot = "";
    let selected = 0;
    let teamPick = 0;
    let host = null;
    let overlayRoot = null;
    let noticeHost = null;
    let noticeRoot = null;
    let overlay = null;
    let dropPlay = false;
    let catMode = false;
    let flowTeam = null;
    let cameFromPicker = false;
    let installed = false;

    const DESCRIPTION_CHARS = 250;

    function clip(value, max) {
        const s = String(value);
        if (s.length <= max)
            return s;
        const cut = s.slice(0, max);
        const at = cut.lastIndexOf(" ");
        return (at > max * 0.6 ? cut.slice(0, at) : cut).replace(/[\s,;:.\-]+$/, "") + "\u2026";
    }

    function text(value) {
        return strings.text(value);
    }

    function url(path) {
        if (typeof path !== "string" || !path)
            return null;
        if (/^[a-z][a-z0-9+.-]*:/i.test(path) || path.charAt(0) === "/")
            return path;
        return uiRoot + path.replace(/^\/+/, "");
    }

    function ours(id) {
        return id === PICKER_ID || id === TEAMS_ID;
    }


    function reveal(strip, item) {
        if (!strip || !item)
            return;
        const left = item.offsetLeft;
        const right = left + item.offsetWidth;
        if (left < strip.scrollLeft)
            strip.scrollLeft = Math.max(0, left - 16);
        else if (right > strip.scrollLeft + strip.clientWidth)
            strip.scrollLeft = right - strip.clientWidth + 16;
    }

    function wheel(strip, e) {
        if (!strip || !e)
            return;
        const d = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
        if (d)
            strip.scrollLeft += d;
    }

    function listed(cat) {
        const all = career.list().filter((t) => !t.closed);
        return (cat === undefined ? catMode : cat) ? all.filter((t) => t.stock || t.custom_team === true) : all;
    }

    function goCreateATeam() {
        dropPlay = false;
        m.Nav.set(m.Screens.ScreenID.CreateASeason);
    }

    function proceedStock() {
        flowTeam = null;
        career.set("stock", false);
        if (catMode) {
            goCreateATeam();
            return;
        }
        goStock();
    }

    function goStock() {
        dropPlay = false;
        cameFromPicker = true;
        m.Nav.set(m.Screens.ScreenID.FrontendCinematics);
        m.Engine.sendEvent("FrontendCinematicsPlay");
    }

    function proceedType(type) {
        career.set(type.id, true);
        if (catMode) {
            flowTeam = null;
            goCreateATeam();
            return;
        }
        if (Array.isArray(type.teams) && type.teams.length) {
            teamPick = 0;
            m.Nav.set(TEAMS_ID);
            return;
        }
        flowTeam = null;
        goStock();
    }

    function proceedTeam(type, team) {
        flowTeam = Number(team.team);
        m.Engine.sendEvent("ChangeTeam", flowTeam);
        goStock();
    }

    function define() {
        const preact = m.preact;
        const classNames = m.classnames.classNames;
        const Priority = m.Priority.VoltaModuleFocusPriority;

        class _Picker extends preact.Component {
            constructor(props) {
                super(props);
                this.state = { index: Math.min(selected, listed().length - 1) };
                this.continueKey = Symbol("SwoftyPicker:Continue");
                this.backKey = Symbol("SwoftyPicker:Back");
                this.cards = [];
                this.strip = null;
                this.setStrip = (el) => { this.strip = el; };
                this.onWheel = (e) => wheel(this.strip, e);
                this.onBack = () => m.Nav.set(m.Screens.ScreenID.MainMenu);
                this.onContinue = () => this.choose(this.state.index);
                this.onFocused = (e) => {
                    if (e && e.focused && typeof e.userData === "number" && e.userData !== this.state.index) {
                        selected = e.userData;
                        this.setState({ index: e.userData });
                    }
                };
            }
            componentWillMount() {
                m.Input.onInputMethodChanged.add(this.onInput);
            }
            componentDidMount() {
                this.follow();
            }
            componentDidUpdate() {
                this.follow();
            }
            follow() {
                if (this.strip)
                    reveal(this.strip, this.strip.children[this.state.index]);
            }
            componentWillUnmount() {
                m.Input.onInputMethodChanged.remove(this.onInput);
            }
            onInput = () => this.forceUpdate();
            choose(index) {
                const type = listed()[index];
                if (!type)
                    return;
                selected = index;
                if (type.stock)
                    proceedStock();
                else
                    proceedType(type);
            }
            handleInput(e) {
                if (m.Focus.getFocusable(this.continueKey) && m.Focus.getFocusable(this.continueKey).handleInput(e))
                    return true;
                const back = m.Focus.getFocusable(this.backKey);
                return !!(back && back.handleInput(e));
            }
            render(props, state) {
                const types = listed();
                const type = types[Math.min(state.index, types.length - 1)];
                const background = type.art && type.art.background ? url(type.art.background) : null;
                return h(m.FDiv.FDiv, { rootClassName: "SwoftyPicker_root", focusModulePriority: Priority.CareerSettings },
                    h(m.StandardBackground.StandardBackground, { modifiers: "frontEnd noteamGradient", disableBackgroundAnims: true }),
                    h("div", { key: type.id, className: classNames("SwoftyPicker_artBackground", { show: !!background }), style: background ? { backgroundImage: "url(" + background + ")" } : undefined }),
                    h(m.Header.TeamManagementHeader, {
                        breadcrumbs: [{ label: m.Localisation.translate("[NEW_CAREER]"), descr: text(catMode ? "Choose the season for your own team to join" : "Choose the season your career starts in") }],
                        onBack: this.onBack, alwaysShowBackButton: true, manualFocusKey: this.backKey, outcome: "MainMenu",
                    }),
                    h(m.ContinueButtonHeader.ContinueButtonHeader, null,
                        h(m.ContinueButton.ContinueButton, {
                            label: "[CONTINUE]", subLabel: text(type.stock ? (catMode ? "Create a team in the stock game" : "Start the stock career") : (catMode ? "Create your team in this season" : Array.isArray(type.teams) && type.teams.length ? "Choose your team" : "Choose your team in the game")),
                            alwaysShowInputIcon: true, manualFocusKey: this.continueKey, onSelect: this.onContinue, focusable: false,
                        })),
                    h("div", { className: "SwoftyPicker_content" },
                        h("div", { className: "SwoftyPicker_cards", ref: this.setStrip, onWheel: this.onWheel }, types.map((t, i) => this.card(t, i, state.index))),
                        this.info(type)));
            }
            card(t, i, current) {
                const art = t.art && t.art.card ? url(t.art.card) : null;
                return h("div", { key: t.id, className: classNames("SwoftyPicker_cardSlot", { current: i === current }) },
                    h(m.FrontendTextureButton.FrontendTextureButton, {
                        rootClassName: "SwoftyPicker_card", label: text(t.name), texture: STOCK_TEXTURE,
                        showImage: !!art, image: art || undefined, imageModifiers: "SwoftyPicker_cardArt",
                        modifiers: "size-40 height-200 SwoftyPicker_cardButton" + (t.stock ? " stock" : ""),
                        defaultFocus: i === current, userData: i, onFocusChanged: this.onFocused, onSelect: () => this.choose(i),
                    }, h("div", { className: "SwoftyPicker_year" }, String(t.year || ""))));
            }
            info(t) {
                const facts = (Array.isArray(t.facts) ? t.facts : []).filter((f) => f && String(f.value === undefined || f.value === null ? "" : f.value).trim() !== "" && String(f.value).trim() !== "0").slice(0, 4);
                const longest = facts.reduce((n, f) => Math.max(n, String(f.value).length), 0);
                const total = facts.reduce((n, f) => n + Math.max(String(f.value).length, Math.ceil(String(f.label).length * 0.8)), 0);
                const compact = longest > 22 || total > 52;
                const tagline = t.stock ? "The stock career, exactly as the game ships it." : t.tagline;
                const description = t.stock ? "Start in the 2024 season with the 2024 teams, drivers and calendar." : t.description;
                return h("div", { className: "ScenarioDLCSelection_focusInfo SwoftyPicker_info" },
                    h("div", { className: "ScenarioDLCSelection_focusInfoLine" }),
                    h("div", { className: "SwoftyPicker_infoMain" },
                        h("div", { className: "ScenarioDLCSelection_focusInfoTitle" }, t.addonName && !t.stock ? t.name + "  ·  " + t.addonName : t.name),
                        tagline ? h("div", { className: "SwoftyPicker_tagline" }, tagline) : null,
                        description ? h("div", { className: "ScenarioDLCSelection_focusInfoText SwoftyPicker_description" }, clip(description, DESCRIPTION_CHARS)) : null),
                    facts.length ? h("div", { className: classNames("SwoftyPicker_facts", { compact }) }, facts.map((f, i) => h("div", { key: i, className: "SwoftyPicker_fact" },
                        h("div", { className: "SwoftyPicker_factLabel" }, String(f.label)),
                        h("div", { className: "SwoftyPicker_factValue" }, String(f.value))))) : null);
            }
        }
        const Picker = m.Focusable.decorate(_Picker);

        class _TeamToggle extends preact.Component {
            render(props, state, context) {
                const { team, focused, toggled } = props;
                const modifiers = classNames(props.modifiers, context && context.theme, { notFocused: !focused }, { focused, toggled });
                return h(m.ButtonBehaviour.ButtonBehaviour, {
                    rootClassName: "TeamIconToggle_root SwoftyTeams_toggle", modifiers, focused, toggled, toggleable: true,
                    onSelect: props.onSelect, onToggle: props.onToggle, onHover: this.onHover, inputName: m.InputTypes.InputName.None,
                },
                    h("div", { className: classNames("TeamIconToggle_teamColorBackground", { focused, toggled }), style: { backgroundColor: team.colour || undefined } }),
                    h(m.TeamLogo.TeamLogo, { rootClassName: "TeamIconToggle_teamIcon", team: team.team, modifiers: classNames("frontendTeamIconButton", modifiers, { focused, toggled }, { hasTeamColorBackground: focused || toggled }) }),
                    toggled ? h("div", { className: "TeamIconToggle_toggleBorder" }) : null);
            }
            onHover = () => {
                m.Focus.set(this.props.focusKey, m.Focus.ChangeReason.Hover);
            };
        }
        const TeamToggle = m.Focusable.decorate(_TeamToggle);

        class _Teams extends preact.Component {
            constructor(props) {
                super(props);
                this.state = { index: Math.min(teamPick, Math.max(0, this.teams().length - 1)) };
                this.continueKey = Symbol("SwoftyTeams:Continue");
                this.strip = null;
                this.setStrip = (el) => { this.strip = el; };
                this.onWheel = (e) => wheel(this.strip, e);
                this.backKey = Symbol("SwoftyTeams:Back");
                this.onBack = () => {
                    career.set("stock", false);
                    m.Nav.goToPrevious();
                };
                this.onContinue = () => {
                    const type = career.current();
                    const team = this.teams()[this.state.index];
                    if (type && team)
                        proceedTeam(type, team);
                };
            }
            componentDidMount() {
                this.follow();
            }
            componentDidUpdate() {
                this.follow();
            }
            follow() {
                if (this.strip)
                    reveal(this.strip, this.strip.children[this.state.index]);
            }
            teams() {
                const t = career.current();
                return t && Array.isArray(t.teams) ? t.teams : [];
            }
            toggle(index) {
                if (index === this.state.index)
                    return;
                teamPick = index;
                this.setState({ index });
            }
            handleInput(e) {
                const cont = m.Focus.getFocusable(this.continueKey);
                if (cont && cont.handleInput(e))
                    return true;
                if (e && e.inputName === m.InputTypes.InputName.Select && e.button && e.button.isPressed()) {
                    this.onContinue();
                    return true;
                }
                const back = m.Focus.getFocusable(this.backKey);
                return !!(back && back.handleInput(e));
            }
            render(props, state) {
                const type = career.current();
                const teams = this.teams();
                const team = teams[Math.min(state.index, teams.length - 1)];
                return h(m.FDiv.FDiv, { rootClassName: "TeamSelectMenu_root SwoftyTeams_root", focusModulePriority: Priority.CareerSettings },
                    h(m.StandardBackground.StandardBackground, { modifiers: "LGradient noteamGradient" }),
                    h("div", { className: "TeamSelectMenu_content" },
                        h("div", { className: "TeamSelectMenu_infoContent" }, team ? this.panel(type, team) : null),
                        h("div", { className: "TeamSelectMenu_teams SwoftyTeams_row", ref: this.setStrip, onWheel: this.onWheel }, teams.map((t, i) => h(TeamToggle, {
                            key: t.team + ":" + i, team: t, toggled: i === state.index, defaultFocus: i === state.index,
                            onToggle: () => this.toggle(i), onSelect: () => this.toggle(i), onFocusChanged: (e) => { if (e && e.focused) this.toggle(i); },
                        })))),
                    h(m.Header.TeamManagementHeader, {
                        breadcrumbs: [{ label: m.Localisation.translate("[CHOOSE_TEAM]"), descr: text(type ? type.name : "") }],
                        onBack: this.onBack, alwaysShowBackButton: true, manualFocusKey: this.backKey, outcome: "back",
                    }),
                    h(m.ContinueButtonHeader.ContinueButtonHeader, null,
                        h(m.ContinueButton.ContinueButton, {
                            label: "[CONTINUE]", subLabel: "[SET_CAREER_SETTINGS]", alwaysShowInputIcon: true,
                            manualFocusKey: this.continueKey, onSelect: this.onContinue, focusable: false,
                        })));
            }
            panel(type, team) {
                const colour = team.colour || "#ffffff";
                return h("div", { className: "SwoftyTeams_panel", style: { "--swoftyTeamColour": colour } },
                    h("div", { className: "SwoftyTeams_panelWash", style: { backgroundImage: "linear-gradient(90deg, " + colour + "66, transparent 70%)" } }),
                    h("div", { className: "SwoftyTeams_emblem" }, h(m.TeamLogo.TeamLogoBig, { rootClassName: "SwoftyTeams_emblemLogo", team: team.team, modifiers: "careerSettingsBanner" })),
                    h("div", { className: "SwoftyTeams_text" },
                        h("div", { className: "SwoftyTeams_season" }, type ? type.name : ""),
                        h("div", { className: "SwoftyTeams_name" }, team.name),
                        h("div", { className: "SwoftyTeams_accent", style: { backgroundColor: colour } }),
                        h("div", { className: "SwoftyTeams_driversTitle" }, "Drivers"),
                        h("div", { className: "SwoftyTeams_drivers" }, (team.drivers || []).map((d, i) => h("div", { key: i, className: "SwoftyTeams_driver" },
                            h("div", { className: "SwoftyTeams_driverNumber" }, String(i + 1)),
                            h("div", { className: "SwoftyTeams_driverName" }, d))))));
            }
        }
        const Teams = m.Focusable.decorate(_Teams);

        class Building extends preact.Component {
            render(props) {
                const o = props.state;
                return h("div", { className: "SwoftyBuild_root" },
                    o.error ? null : h(m.FadeToBlack.FadeToBlack, { showFadeToBlack: true, focusable: false }),
                    h(m.Layer.Layer, { layerPriority: m.LayerPriority.VoltaLayerPriority.SavingNotification, blockPointerEvents: !!o.error },
                        o.error ? h("div", { className: "SwoftyBuild_black" }) : null,
                        h("div", { className: "SwoftyBuild_text" },
                            h("div", { className: classNames("SwoftyBuild_title", { failed: !!o.error }) }, o.title ? o.title : o.error ? "Could not build your " + o.year + " season" : "Building your " + o.year + " season"),
                            h("div", { className: "SwoftyBuild_step" }, o.error ? o.error : o.step),
                            o.error ? h(m.SimpleButton.SimpleButton, { rootClassName: "SwoftyBuild_button", modifiers: "border", label: text("Back to the menu"), onSelect: props.onClose, defaultFocus: true, alwaysShowInputIcon: true, inputName: m.InputTypes.InputName.Select }) : null)));
            }
        }

        class StockPopup extends preact.Component {
            render(props) {
                const o = props.state;
                return h(m.Dialog.ModalHorizontalDialogBox, {
                    showDialog: true,
                    status: m.DialogTypes.EDialogStatus.DialogNegative,
                    icon: "img/icons/crossOutline.svg",
                    title: o.title,
                    richDescription: o.error,
                    defaultButtons: m.Dialog.DefaultDialogButtons.Confirm,
                    onDefaultOK: props.onClose,
                    layerPriority: m.LayerPriority.VoltaLayerPriority.ImportantDialogBox,
                    focusModulePriority: m.Priority.VoltaModuleFocusPriority.ConfirmLoadSaveDialog,
                });
            }
        }

        class OverlayHost extends preact.Component {
            constructor(props) {
                super(props);
                this.state = { o: null };
                host = this;
            }
            render(props, state) {
                if (!state.o)
                    return null;
                if (state.o.popup && m.Dialog && m.Dialog.ModalHorizontalDialogBox && m.DialogTypes)
                    return h(StockPopup, { state: state.o, onClose: state.o.after ? continueOverlay : closeOverlay });
                return h(Building, { state: state.o, onClose: closeOverlay });
            }
        }

        class Notice extends preact.Component {
            constructor(props) {
                super(props);
                this.state = { n: null };
                noticeHost = this;
            }
            render(props, state) {
                const n = state.n;
                if (!n)
                    return null;
                const button = (label, onSelect) => h(m.SimpleButton.SimpleButton, { rootClassName: "SwoftyNotice_button", modifiers: "border", label: text(label), onSelect, alwaysShowInputIcon: true, inputName: m.InputTypes.InputName.Select });
                return h("div", { className: "SwoftyNotice_root" },
                    h("div", { className: "SwoftyNotice_title" }, n.title),
                    h("div", { className: "SwoftyNotice_text" }, n.message),
                    n.busy ? null : h("div", { className: "SwoftyNotice_buttons" }, (n.actions || []).map((a) => h("div", { key: a.id }, button(a.label, a.run)))));
            }
        }

        return { Picker, Teams, OverlayHost, Notice };

    }

    function ensureHost() {
        if (host && overlayRoot && overlayRoot.parentNode)
            return;
        overlayRoot = document.createElement("div");
        overlayRoot.className = "swofty-build-root";
        document.body.appendChild(overlayRoot);
        m.preact.render(h(overlay.OverlayHost, null), overlayRoot);
    }

    function ensureNotice() {
        if (noticeHost && noticeRoot && noticeRoot.parentNode)
            return;
        noticeRoot = document.createElement("div");
        noticeRoot.className = "swofty-notice-root";
        document.body.appendChild(noticeRoot);
        m.preact.render(h(overlay.Notice, null), noticeRoot);
    }

    let noticeEpoch = 0;

    function setNotice(state) {
        noticeEpoch++;
        if (!state && !noticeHost)
            return;
        ensureNotice();
        noticeHost.setState({ n: state ? Object.assign({}, state) : null });
    }

    let openingNotice = 0;

    // Says that a career is being opened while its season cars are awaited, unless another notice is up.
    function setOpening(on) {
        if (on && !(noticeHost && noticeHost.state.n)) {
            setNotice({ title: "Opening your career", message: "Getting the season's cars ready. This can take a few seconds.", busy: true });
            openingNotice = noticeEpoch;
        }
        else if (!on && openingNotice && openingNotice === noticeEpoch) {
            setNotice(null);
            openingNotice = 0;
        }
    }

    function startFailedNotice(info) {
        const stock = info.slot ? "the stock save " + info.slot : "the stock save the game just made";
        const act = (id, label, run) => ({ id, label, run });
        const busy = (message) => setNotice({ title: "Could not build your " + info.year + " season", message, busy: true });
        const again = (why) => (e) => {
            if (noticeEpoch !== why)
                return;
            startFailedNotice(Object.assign({}, info, { reason: info.reason + " " + String((e && e.message) || e) + "." }));
        };
        const dismiss = () => {
            setNotice(null);
            career.abandonStart().catch(() => null);
        };
        setNotice({
            title: info.title || "Could not build your " + info.year + " season",
            message: (info.title ? "Your " + info.year + " season was not started. " : "You are on " + stock + ", not your " + info.year + " season. ") + info.reason + (info.title ? " Nothing was loaded." : ""),
            actions: [
                act("retry", "Retry", () => { busy("Trying again."); const seen = noticeEpoch; career.retryStart().catch(again(seen)); }),
                act("resume", "Resume the stage", () => { busy("Resuming from the saved stage."); const seen = noticeEpoch; career.resumeStage().catch(again(seen)); }),
                act("discard", "Remove the stock save", () => {
                    busy("Backing up and removing " + stock + ".");
                    career.discardStock().then((r) => setNotice({
                        title: "Stock save removed",
                        message: "Removed " + (r.slot || "the stock save") + ". A backup of it is at " + r.backup + ".",
                        actions: [act("close", "Close", dismiss)],
                    }), (e) => startFailedNotice(Object.assign({}, info, { reason: info.reason + " Removing " + stock + " failed, nothing was removed: " + String((e && e.message) || e) + "." })));
                }),
                act("dismiss", "Dismiss and keep playing", dismiss),
            ],
        });
    }

    function setOverlay(state) {
        ensureHost();
        host.setState({ o: state ? Object.assign({}, host.state.o || {}, state) : null });
    }

    function continueOverlay() {
        const then = host && host.state.o && host.state.o.after;
        setOverlay(null);
        if (then)
            then();
    }

    function closeOverlay() {
        setOverlay(null);
        career.reset();
        m.Nav.set(m.Screens.ScreenID.MainMenu);
    }

    function resume() {
        if (!career.hasBridge())
            return;
        career.waitingStart().then((p) => {
            if (p && career.START_STAGES.indexOf(p.stage) >= 0 && career.isOpening()) {
                log.core.warn("career start: " + p.career + " waits after " + p.stage + ", but a career is being opened already; its hub goes back for it");
                return null;
            }
            const type = p && p.career ? career.find(p.career) : null;
            if (p && p.stage && !type)
                return career.dropStart("the season " + p.career + " isn't on in this game");
            if (!type || type.stock || !p.stage || p.stage === "created")
                return null;
            log.core.info("career start: resuming " + type.id + " after " + p.stage);
            career.set(type.id, true);
            flowTeam = typeof p.team === "number" ? p.team : null;
            const BORN = career.BORN;
            if (p.stage === BORN.LOAD || p.stage === BORN.LOADED || p.stage === BORN.FAILED) {
                career.set(type.id, false);
                if (p.stage === BORN.FAILED)
                    return null;
                return career.bornFailed(type, flowTeam, typeof p.slot === "string" ? p.slot : null, "the career did not open after the season was applied");
            }
            if (p.stage === "quit" || p.stage === "start" || p.stage === BORN.QUIT || p.stage === BORN.START) {
                const born = p.stage === BORN.QUIT || p.stage === BORN.START;
                return career.runStart(type, { team: flowTeam === null ? undefined : flowTeam, slot: typeof p.slot === "string" ? p.slot : null, since: typeof p.since === "number" ? p.since : undefined, why: p.why, from: 1, born }).catch(() => null);
            }
            if (p.stage === "load") {
                career.set(type.id, false);
                return career.pendingPut(null);
            }
            career.reset();
            return career.pendingPut(null);
        });
    }

    function hookNavigation() {
        const Nav = m.Nav;
        const ID = m.Screens.ScreenID;
        const set = Nav.set;
        Nav.set = function (id, props) {
            if (id === ID.FrontendCinematics && Nav.get() === ID.MainMenu && !career.isFlowing() && listed(false).length > 1) {
                dropPlay = true;
                return set.call(Nav, PICKER_ID, props);
            }
            if (id === ID.CreateASeason && Nav.get() === ID.MainMenu && !catMode && !career.isFlowing() && career.hasTypes() && listed(true).length > 1) {
                catMode = true;
                return set.call(Nav, PICKER_ID, props);
            }
            if (id === ID.MainMenu && Nav.get() === ID.NewGame && cameFromPicker && !career.isFlowing()) {
                cameFromPicker = false;
                return set.call(Nav, PICKER_ID, props);
            }
            if (id === ID.NewGame && career.isPending() && flowTeam !== null) {
                const team = flowTeam;
                m.Engine.sendEvent("ChangeTeam", team);
                const out = set.call(Nav, ID.NewGameSettings, props);
                Nav.popPrevScreen();
                return out;
            }
            return set.apply(Nav, arguments);
        };
        Nav.set.__swofty = true;
        Nav.onChange.add((change) => {
            if (change.screenID === ID.MainMenu && !career.isFlowing()) {
                catMode = false;
                flowTeam = null;
                cameFromPicker = false;
                career.dropLoad();
                career.reset();
                career.restoreLooks();
            }
            if (change.screenID === PICKER_ID && !career.isFlowing()) {
                flowTeam = null;
                career.dropLoad();
                career.set("stock", false);
            }
            if (change.screenID === ID.MainMenu || change.screenID === ID.Load)
                prefetchSlots(change.screenID === ID.MainMenu);
        });
        try {
            window.addEventListener("unload", () => { career.restoreLooks(); });
        }
        catch (e) { }
    }

    function blocked(title, message, then) {
        setOverlay({ title: text(title), error: text(message), year: 0, popup: true, after: then || null });
    }

    const OPENS_CAREER = ["LoadGame", "ContinueGame", "NewCareer", "StartScenario"];

    function heldByStart(Engine, self, args) {
        const name = args[0];
        if (OPENS_CAREER.indexOf(name) < 0 || career.isBypassing())
            return false;
        if (career.startState() === "clear") {
            career.opensCareer();
            if (name !== "NewCareer")
                career.forgetCreated();
            return false;
        }
        const event = Array.prototype.slice.call(args);
        career.startClear(event.join(" ")).then((clear) => {
            if (clear)
                Engine.sendEvent.apply(self, event);
        });
        return true;
    }

    // The menu takes input before the picker is installed. This holds what opens a career from the moment the core runs.
    function guard() {
        if (!career.hasTypes() || !career.hasBridge())
            return Promise.resolve(false);
        career.waitingStart();
        return game.load("common/core/Engine").then((Engine) => {
            if (!Engine || typeof Engine.sendEvent !== "function" || Engine.sendEvent.__swofty)
                return false;
            const send = Engine.sendEvent;
            Engine.sendEvent = function () {
                return heldByStart(Engine, this, arguments) ? undefined : send.apply(this, arguments);
            };
            return true;
        }).catch((e) => {
            log.core.error("the season start can't hold the menu", e);
            return false;
        });
    }

    function hookEngine() {
        const Engine = m.Engine;
        const send = Engine.sendEvent;
        Engine.sendEvent = function (name, arg) {
            try {
                if (heldByStart(Engine, this, arguments))
                    return undefined;
                if (name === "FrontendScreenChanged" && (arg === "CareerPicker" || arg === "CareerTeams"))
                    return undefined;
                if (name === "FrontendCinematicsPlay" && dropPlay) {
                    dropPlay = false;
                    return undefined;
                }
                if ((name === "LoadGame" || name === "ContinueGame") && career.hasTypes() && career.hasBridge() && !career.isBypassing()) {
                    career.load(name === "LoadGame" ? arg : null).catch(() => null);
                    return undefined;
                }
                if ((name === "NewCareer" || name === "StartScenario") && !career.isBypassing() && career.dropLoad(true) && name === "StartScenario") {
                    career.reset();
                    career.restoreLooks();
                }
                if (name === "NewCareer" && career.isPending() && !career.isFlowing() && !career.isBypassing()) {
                    const self = this;
                    const args = Array.prototype.slice.call(arguments);
                    const go = () => career.beginCreate(career.current(), flowTeam).then(() => {
                        if (flowTeam !== null)
                            send.call(self, "ChangeTeam", flowTeam);
                        return send.apply(self, args);
                    }, (e) => {
                        log.core.error("the new career was not started: " + (e && e.message));
                        blocked("New Career", String((e && e.message) || e));
                    });
                    const wrong = career.lookMismatch(career.current(), { creating: true });
                    if (wrong)
                        blocked(career.LOOK_TITLE, wrong, go);
                    else
                        go();
                    return undefined;
                }
                if (name === "NewCareer" && !career.isPending() && career.blocksStock()) {
                    blocked(career.STUCK_TITLE, career.STUCK_MESSAGE);
                    return undefined;
                }
            }
            catch (e) {
                log.core.error("the career hook for " + name + " failed", e);
            }
            const out = send.apply(this, arguments);
            return out;
        };
        Engine.sendEvent.__swofty = true;
    }

    const logoData = new Map();

    function logoUrl(type, team) {
        const rec = career.teamLogo(type, team);
        return rec ? uiRoot + "swofty/addons/" + rec.addon + "/" + rec.file : null;
    }

    function loadLogo(address) {
        if (logoData.has(address))
            return logoData.get(address);
        const entry = { data: null, promise: null };
        entry.promise = new Promise((resolve) => {
            try {
                const xhr = new XMLHttpRequest();
                xhr.open("GET", address, true);
                xhr.responseType = "arraybuffer";
                xhr.timeout = 8000;
                xhr.onload = () => {
                    try {
                        if (xhr.status === 200 && xhr.response) {
                            const bytes = new Uint8Array(xhr.response);
                            let text = "";
                            for (let i = 0; i < bytes.length; i += 8192)
                                text += String.fromCharCode.apply(null, bytes.subarray(i, i + 8192));
                            entry.data = btoa(text);
                        }
                    }
                    catch (e) { }
                    resolve(entry.data);
                };
                xhr.onerror = () => resolve(null);
                xhr.ontimeout = () => resolve(null);
                xhr.send();
            }
            catch (e) {
                resolve(null);
            }
        });
        logoData.set(address, entry);
        return entry;
    }

    function preloadLogos(info) {
        const type = info && !info.stock ? career.find(info.career) : null;
        if (!type || !Array.isArray(type.teams))
            return;
        for (const t of type.teams) {
            const address = logoUrl(type, t.team);
            if (address)
                loadLogo(address);
        }
    }

    function lookupSlot(slot) {
        return career.lookup(slot).then((info) => {
            preloadLogos(info);
            return info;
        });
    }

    function prefetchSlots(fresh) {
        if (!career.hasBridge())
            return;
        if (fresh)
            career.forget();
        for (const slot of career.slotNames())
            lookupSlot(slot);
        watchSlots();
    }

    let slotWatch = null;

    function watchSlots() {
        if (slotWatch)
            clearInterval(slotWatch);
        const until = Date.now() + SLOT_WATCH_MS;
        slotWatch = setInterval(() => {
            if (Date.now() > until) {
                clearInterval(slotWatch);
                slotWatch = null;
                return;
            }
            if (quiet.gate("the slot watch"))
                return;
            const names = career.slotNames();
            for (const slot of names) {
                if (!career.cached(slot))
                    lookupSlot(slot);
            }
        }, SLOT_WATCH_TICK_MS);
    }

    const SLOT_WATCH_MS = 60000;
    const SLOT_WATCH_TICK_MS = 500;
    function hookSaveList(util) {
        if (!util || util.decorateSaveSlotInfo.__swofty)
            return;
        const decorate = util.decorateSaveSlotInfo;
        const yearValue = util.getYearValue;
        util.decorateSaveSlotInfo = function (item) {
            const out = decorate.apply(this, arguments);
            try {
                const slot = m.DS.getValue(item.context, "slotName");
                const info = slot ? career.cached(slot) : null;
                if (info && !info.stock && info.year) {
                    let day = item.day;
                    if (info.day > 0) {
                        const at = new Date(Date.UTC(1899, 11, 30) + info.day * 86400000);
                        day = Array.isArray(day) ? day.slice() : [0, 0, 0, 0, 1, 1, 0];
                        day[4] = at.getUTCDate();
                        day[5] = at.getUTCMonth() + 1;
                        day[6] = at.getUTCFullYear();
                        item.day = day;
                    }
                    const year = day && day[6] >= 1950 ? day[6] : info.year;
                    item.season = Math.max(1, year - info.year + 1);
                    const type = career.find(info.career);
                    if (type && !item.__swoftyNamed) {
                        const row = Array.isArray(type.teams) ? type.teams.find((t) => Number(t.team) === Number(item.teamID)) : null;
                        const team = career.teamShort(type, item.teamID) || (row ? row.name : m.Localisation.translate(item.teamName || ""));
                        if (team)
                            item.teamName = team;
                        item.__swoftyNamed = true;
                    }
                    if (type && !item.__swoftyIcon) {
                        const address = logoUrl(type, item.teamID);
                        const entry = address ? loadLogo(address) : null;
                        if (entry && entry.data) {
                            item.customTeamLogo = entry.data;
                            item.__swoftyIcon = true;
                        }
                    }
                }
                else if (slot && !info) {
                    lookupSlot(slot);
                }
            }
            catch (e) { }
            return out;
        };
        util.decorateSaveSlotInfo.__swofty = true;
        const dateAndTime = util.getSaveDateAndTime;
        util.getSaveDateAndTime = function (context) {
            const out = dateAndTime.apply(this, arguments);
            try {
                const slot = m.DS.getValue(context, "slotName");
                const info = slot ? career.cached(slot) : null;
                const type = info && !info.stock ? career.find(info.career) : null;
                if (type && out)
                    return (info.progressive ? "Progressive " + info.progressive.start + " \u2192 " + info.year : type.name) + " \u00b7 " + m.Localisation.translate(out);
            }
            catch (e) { }
            return out;
        };
        util.getYearValue = function (data) {
            const year = data && data[6];
            return typeof year === "number" && year >= 1950 ? year : yearValue.apply(this, arguments);
        };
    }

    function addScreens() {
        const ID = m.Screens.ScreenID;
        ID[ID.CareerPicker = PICKER_ID] = "CareerPicker";
        ID[ID.CareerTeams = TEAMS_ID] = "CareerTeams";
        const c = define();
        overlay = { OverlayHost: c.OverlayHost };
        for (const [id, component] of [[PICKER_ID, c.Picker], [TEAMS_ID, c.Teams]]) {
            const entry = { id, parent: ID.None, component };
            m.FrontendData.screens.push(entry);
            m.FrontendData.screensLUT[id] = entry;
        }
    }

    function install(opts) {
        if (installed)
            return Promise.resolve(false);
        if (!career.hasTypes()) {
            if (career.hasBridge())
                career.dropStart("no season is on in this game");
            return Promise.resolve(false);
        }
        installed = true;
        uiRoot = opts.uiRoot;
        return game.loadAll(Object.values(MODULES)).then((loaded) => {
            const out = {};
            const missing = [];
            for (const name of Object.keys(MODULES)) {
                out[name] = loaded[MODULES[name]];
                if (!out[name] && !OPTIONAL.has(name))
                    missing.push(MODULES[name]);
            }
            if (missing.length) {
                log.core.error("the season picker needs the game's frontend components; missing: " + missing.join(", "));
                career.dropStart("this version of the game's menu can't put the season in");
                installed = false;
                return false;
            }
            m = out;
            h = m.preact.h;
            for (const css of STYLES) {
                try {
                    m.CSSUtil.loadCSS(css);
                }
                catch (e) { }
            }
            try {
                style.link(opts.base + "css/picker.css", "picker-css");
            }
            catch (e) {
                log.core.error("cannot load the picker's stylesheet", e);
            }
            addScreens();
            career.registerUi({ overlay: setOverlay, blocked, opening: setOpening, notice: (info) => (info ? startFailedNotice(info) : setNotice(null)) });
            hookNavigation();
            hookEngine();
            game.load("project/modules/loadSave/LoadSaveUtil").then(hookSaveList);
            resume();
            prefetchSlots(true);
            log.core.info("season picker installed: " + career.list().length + " career type(s) including stock");
            return true;
        });
    }

    function setCalls(overrides) {
        career.setCalls(overrides);
    }

    exports.install = install;
    exports.guard = guard;
    exports.setCalls = setCalls;
    exports.listed = listed;
    exports.reveal = reveal;
    exports.wheel = wheel;
    exports.PICKER_ID = PICKER_ID;
    exports.TEAMS_ID = TEAMS_ID;
    exports.state = () => ({ selected, teamPick, flowing: career.isFlowing(), flowTeam });
});
