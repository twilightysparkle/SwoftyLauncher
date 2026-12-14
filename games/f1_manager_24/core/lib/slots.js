// Named slots in a layer above the game's UI. Each mount renders into its own container with its own Preact root,
// so one addon's render error never breaks another's, and is unmounted while its slot's screen is not showing.
define(["require", "exports", "./log", "./guard"], function (require, exports, log, guard) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const AREAS = ["", "top-left", "top", "top-right", "left", "center", "right", "bottom-left", "bottom", "bottom-right"];
    const SCREENS = { screen: null, weekend: ["weekend"], menu: ["mainmenu"], hub: ["hub"] };
    const VIEWS = { raceweekend: "RaceWeekend" };
    const SLOTS = {};
    for (const base of Object.keys(SCREENS)) {
        for (const area of AREAS)
            SLOTS[area ? base + "." + area : base] = { screens: SCREENS[base], view: null, area: area || "full" };
    }
    for (const base of Object.keys(VIEWS)) {
        for (const area of AREAS)
            SLOTS[area ? base + "." + area : base] = { screens: null, view: VIEWS[base], area: area || "full" };
    }

    let preact = null;
    let Holder = null;
    let root = null;
    let ready = false;
    let screen = null;
    let view = null;
    let serial = 0;
    const slotElements = {};
    const mounts = [];

    function isPreact10(p) {
        return typeof p.Fragment !== "undefined" || typeof p.createContext === "function";
    }

    function attach(p) {
        preact = p;
        Holder = class extends preact.Component {
            constructor(props) {
                super(props);
                this.state = { props: props.initial, failed: false };
                props.entry.holder = this;
            }
            componentWillUnmount() {
                if (this.props.entry.holder === this)
                    this.props.entry.holder = null;
            }
            render() {
                const entry = this.props.entry;
                try {
                    return preact.h(guard.guardType(preact, entry.component, entry.owner), this.state.props || {});
                }
                catch (e) {
                    log.scoped(entry.owner).error("slot " + entry.slot + " failed to render", e);
                    return null;
                }
            }
        };
    }

    function ensureRoot() {
        if (!ready || !document.body)
            return null;
        if (root && root.parentNode)
            return root;
        root = document.createElement("div");
        root.className = "swofty-root";
        root.setAttribute("data-swofty", "root");
        for (const name of Object.keys(SLOTS)) {
            const element = document.createElement("div");
            element.className = "swofty-slot swofty-area-" + SLOTS[name].area;
            element.setAttribute("data-slot", name);
            element.style.display = "none";
            slotElements[name] = element;
            root.appendChild(element);
        }
        document.body.appendChild(root);
        refresh();
        return root;
    }

    function visible(name) {
        const def = SLOTS[name];
        if (def.view)
            return view === def.view;
        return !def.screens || (!!screen && def.screens.indexOf(screen) >= 0);
    }

    function render(entry) {
        if (entry.container || !preact)
            return;
        const container = document.createElement("div");
        container.className = "swofty-mount";
        container.setAttribute("data-owner", entry.owner);
        slotElements[entry.slot].appendChild(container);
        entry.container = container;
        try {
            entry.rootNode = preact.render(preact.h(Holder, { entry, initial: entry.props }), container);
        }
        catch (e) {
            log.scoped(entry.owner).error("slot " + entry.slot + " failed to render", e);
            unrender(entry);
        }
    }

    function unrender(entry) {
        const container = entry.container;
        if (!container)
            return;
        entry.container = null;
        try {
            if (isPreact10(preact))
                preact.render(null, container);
            else if (entry.rootNode)
                preact.render(preact.h("i", null), container, entry.rootNode);
        }
        catch (e) {
            log.scoped(entry.owner).warn("slot " + entry.slot + " failed to unmount", e);
        }
        entry.rootNode = null;
        entry.holder = null;
        if (container.parentNode)
            container.parentNode.removeChild(container);
    }

    function refresh() {
        if (!root)
            return;
        for (const name of Object.keys(SLOTS)) {
            const on = visible(name);
            const hasMounts = mounts.some((m) => m.slot === name);
            slotElements[name].style.display = on && hasMounts ? "" : "none";
        }
        for (const entry of mounts) {
            if (visible(entry.slot))
                render(entry);
            else if (!entry.keep)
                unrender(entry);
        }
    }

    function mount(slot, component, props, options, owner) {
        if (!SLOTS[slot])
            throw new Error("mount(): there is no slot " + slot + "; slots are " + Object.keys(SLOTS).join(", "));
        if (typeof component !== "function")
            throw new TypeError("mount(" + slot + "): the component is not a function or class");
        ensureRoot();
        const entry = {
            id: ++serial,
            slot,
            component,
            props: props || {},
            keep: !!(options && options.keep),
            owner: owner || "core",
            container: null,
            rootNode: null,
            holder: null,
        };
        mounts.push(entry);
        refresh();
        return {
            update(next) {
                entry.props = Object.assign({}, entry.props, next || {});
                if (entry.holder)
                    entry.holder.setState({ props: entry.props });
            },
            remove() {
                const i = mounts.indexOf(entry);
                if (i < 0)
                    return;
                mounts.splice(i, 1);
                unrender(entry);
                refresh();
            },
            get element() { return entry.container; },
        };
    }

    function removeOwner(owner) {
        for (let i = mounts.length - 1; i >= 0; --i) {
            if (mounts[i].owner === owner) {
                unrender(mounts[i]);
                mounts.splice(i, 1);
            }
        }
        refresh();
    }

    function setReady() {
        ready = true;
        ensureRoot();
        refresh();
    }

    function setScreen(id) {
        if (id === screen)
            return;
        screen = id;
        refresh();
    }

    exports.attach = attach;
    exports.ensureRoot = ensureRoot;
    exports.setReady = setReady;
    exports.mount = mount;
    exports.removeOwner = removeOwner;
    exports.setScreen = setScreen;
    exports.setView = (v) => {
        view = v || null;
        refresh();
    };
    exports.names = () => Object.keys(SLOTS);
    exports.root = () => ensureRoot();
    exports.isPreact10 = () => !!preact && isPreact10(preact);
    exports.mounts = () => mounts.map((m) => ({ slot: m.slot, owner: m.owner, shown: !!m.container }));
});
