// The ways into the SWOFTY menu, added by wrapping stock renders in memory so they are the game's own buttons with
// their focus, controller and mouse behaviour: a SWOFTY button in the main menu's row of small buttons (next to
// Options and Credits), and a SWOFTY button after Settings in the game's options menu (Home, race weekend, race),
// which then shows the SWOFTY menu in that menu's place the way it shows Settings. If the main menu's row can't be
// found, a SWOFTY button sits in the menu's bottom-right slot instead. Other core parts add to the same main menu
// render through decorate(fn), such as the home panel.
define(["require", "exports", "./log", "./game"], function (require, exports, log, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const LABEL_KEY = "[SWOFTY_MENU]";
    const ROW_CLASS = "MainMenu_hBox spacing10";
    const OPTIONS_LIST_CLASS = "OptionsMenu_list";
    const OPTIONS_BUTTON_CLASS = "OptionsMenu_button";
    const SETTINGS_LABEL = "[OPTIONS_SETTINGS]";
    const SCREEN = "swofty";
    let injected = false;
    let fallback = null;
    let fallbackTimer = 0;
    let deps = null;
    const decorators = [];

    function find(vnode, test, depth) {
        if (!vnode || typeof vnode !== "object" || depth > 40)
            return null;
        const attrs = vnode.attributes;
        if (attrs && test(attrs) && Array.isArray(vnode.children))
            return vnode;
        const children = vnode.children;
        if (!Array.isArray(children))
            return null;
        for (const child of children) {
            const hit = find(child, test, depth + 1);
            if (hit)
                return hit;
        }
        return null;
    }

    function findRow(vnode) {
        return find(vnode, (attrs) => attrs.className === ROW_CLASS, 0);
    }

    const extra = [];

    function addEntry(entry, owner) {
        const item = { label: String(entry.label || ""), icon: entry.icon || null, onSelect: entry.onSelect, owner: owner || "core", key: "swofty-entry-" + extra.length };
        extra.push(item);
        refreshMainMenu();
        return {
            remove() {
                const i = extra.indexOf(item);
                if (i >= 0) {
                    extra.splice(i, 1);
                    refreshMainMenu();
                }
            },
        };
    }

    function removeOwner(owner) {
        for (let i = extra.length - 1; i >= 0; --i) {
            if (extra[i].owner === owner)
                extra.splice(i, 1);
        }
        refreshMainMenu();
    }

    function select(item) {
        try {
            item.onSelect();
        }
        catch (e) {
            log.scoped(item.owner).error("menu entry failed", e);
        }
    }

    function inner(Wrapper) {
        try {
            const vnode = Wrapper.prototype.render.call({ _focusKey: Symbol("swofty-probe") }, {}, {});
            if (vnode && typeof vnode.nodeName === "function")
                return vnode.nodeName;
        }
        catch (e) {
            log.core.warn("cannot unwrap MainMenu", e);
        }
        return null;
    }

    function patchMainMenu(MainMenuModule, MenuButtonModule, menu, base) {
        const Wrapper = MainMenuModule && MainMenuModule.MainMenu;
        const MenuButton = MenuButtonModule && MenuButtonModule.MenuButton;
        const Inner = Wrapper && inner(Wrapper);
        if (!Inner || !MenuButton || typeof Inner.prototype.render !== "function") {
            log.core.warn("MainMenu or MenuButton not found: using the fallback SWOFTY button");
            return false;
        }
        if (Inner.prototype.render.__swofty) {
            deps.Inner = Inner;
            return true;
        }
        const original = Inner.prototype.render;
        const icon = base + "img/swofty.svg";
        const patched = function () {
            const tree = original.apply(this, arguments);
            try {
                const row = findRow(tree);
                if (row) {
                    row.children.push(deps.preact.h(MenuButton, {
                        key: "swofty",
                        label: LABEL_KEY,
                        icon,
                        onSelect: () => menu.open(),
                        outcome: "swoftyMenuButton",
                        modifiers: "smallIconAndText noIconBottomMargin swofty",
                    }));
                    for (const item of extra) {
                        row.children.push(deps.preact.h(MenuButton, {
                            key: item.key,
                            label: item.label,
                            icon: item.icon || icon,
                            onSelect: () => select(item),
                            outcome: "swoftyMenuButton",
                            modifiers: "smallIconAndText noIconBottomMargin swofty",
                        }));
                    }
                    if (!injected)
                        log.core.info("SWOFTY button added to the main menu");
                    injected = true;
                }
            }
            catch (e) {
                log.core.error("cannot add the SWOFTY button", e);
            }
            for (const decorator of decorators) {
                try {
                    decorator(tree, this, find);
                }
                catch (e) {
                    log.core.error("a main menu addition failed", e);
                }
            }
            return tree;
        };
        patched.__swofty = true;
        Inner.prototype.render = patched;
        deps.Inner = Inner;
        return true;
    }

    function isOptionsButton(child) {
        const attrs = child && child.attributes;
        return !!(attrs && typeof attrs.rootClassName === "string" && attrs.rootClassName.split(" ")[0] === OPTIONS_BUTTON_CLASS);
    }

    function addOptionsButton(tree, props, SimpleButton, icon) {
        const list = find(tree, (attrs) => attrs.rootClassName === OPTIONS_LIST_CLASS, 0);
        if (!list || typeof props.onSwoftySelect !== "function")
            return false;
        const at = list.children.findIndex((c) => isOptionsButton(c) && c.attributes.label === SETTINGS_LABEL);
        if (at < 0)
            return false;
        list.children.splice(at + 1, 0, deps.preact.h(SimpleButton, {
            key: "swofty",
            rootClassName: OPTIONS_BUTTON_CLASS,
            modifiers: "height-50",
            labelModifiers: "uppercase",
            icon,
            label: LABEL_KEY,
            defaultFocus: props.previousSelectedMenu === SCREEN,
            onSelect: props.onSwoftySelect,
            outcome: "swoftyMenuButton",
        }));
        let pos = 1;
        for (const child of list.children) {
            if (isOptionsButton(child))
                child.attributes.rootClassName = OPTIONS_BUTTON_CLASS + " pos" + (pos++);
        }
        return true;
    }

    function patchOptions(OptionsModule, OptionsMenuModule, SimpleButtonModule, menu, base) {
        const Options = OptionsModule && OptionsModule.Options;
        const Wrapper = OptionsMenuModule && OptionsMenuModule.OptionsMenu;
        const Inner = Wrapper && inner(Wrapper);
        const SimpleButton = SimpleButtonModule && SimpleButtonModule.SimpleButton;
        if (!Options || !Inner || !SimpleButton || typeof Options.prototype.render !== "function" || typeof Inner.prototype.render !== "function") {
            log.core.warn("the game's options menu was not found: no SWOFTY button in it");
            return false;
        }
        const icon = base + "img/swofty.svg";
        if (!Options.prototype.render.__swofty) {
            const original = Options.prototype.render;
            const patched = function (props, state) {
                if (state && state.selectedMenu === SCREEN) {
                    const page = menu.element({ onGoBack: this.onSelectDefault });
                    if (page)
                        return page;
                }
                const tree = original.apply(this, arguments);
                if (tree && tree.nodeName === Wrapper && tree.attributes) {
                    tree.attributes.onSwoftySelect = () => {
                        this.setState({ selectedMenu: SCREEN, previousSelectedMenu: this.state.selectedMenu });
                        try {
                            OptionsModule.onOptionsScreenChange.dispatch(SCREEN);
                        }
                        catch (e) { }
                    };
                }
                return tree;
            };
            patched.__swofty = true;
            Options.prototype.render = patched;
        }
        if (!Inner.prototype.render.__swofty) {
            const original = Inner.prototype.render;
            let added = false;
            const patched = function () {
                const tree = original.apply(this, arguments);
                try {
                    if (addOptionsButton(tree, this.props || {}, SimpleButton, icon) && !added) {
                        added = true;
                        log.core.info("SWOFTY button added to the options menu");
                    }
                }
                catch (e) {
                    log.core.error("cannot add the SWOFTY button to the options menu", e);
                }
                return tree;
            };
            patched.__swofty = true;
            Inner.prototype.render = patched;
        }
        return true;
    }

    function installOptions(modules, menu, base) {
        if (!deps)
            deps = { preact: modules.preact, menu, slots: null };
        if (deps.options)
            return deps.options;
        deps.options = Promise.all([
            game.load("project/modules/options/Options"),
            game.load("project/modules/options/OptionsMenu"),
            game.load("project/components/SimpleButton"),
        ]).then((loaded) => patchOptions(loaded[0], loaded[1], loaded[2], menu, base));
        return deps.options;
    }

    function refreshMainMenu() {
        try {
            const root = document.querySelector(".MainMenu_root");
            const target = deps && deps.Inner;
            let component = root && root._component;
            let refreshed = false;
            for (let depth = 0; component && depth < 10; ++depth, component = component._component) {
                if (target && !(component instanceof target))
                    continue;
                if (typeof component.forceUpdate === "function") {
                    component.forceUpdate();
                    refreshed = true;
                }
                break;
            }
            if (!refreshed && root && root._component && typeof root._component.forceUpdate === "function")
                root._component.forceUpdate();
        }
        catch (e) {
            log.core.warn("cannot refresh the main menu", e);
        }
    }

    function mountFallback() {
        if (fallback || injected || !deps)
            return;
        const preact = deps.preact;
        const Entry = () => preact.h("div", { className: "swofty-entry", onClick: () => deps.menu.open() }, "SWOFTY");
        fallback = deps.slots.mount("menu.bottom-right", Entry, {}, {}, "core");
        log.core.warn("the main menu row was not found: SWOFTY button in the bottom-right corner instead");
    }

    function prepare(modules, menu, base) {
        if (deps && deps.main)
            return deps.main;
        if (!deps)
            deps = { preact: modules.preact, menu, slots: null };
        deps.main = Promise.all([
            game.load("project/modules/frontend/components/MainMenu"),
            game.load("project/components/MenuButton"),
        ]).then((loaded) => {
            deps.patched = patchMainMenu(loaded[0], loaded[1], menu, base);
        });
        return deps.main;
    }

    function install(modules, menu, slots, view, base) {
        const options = installOptions(modules, menu, base);
        if (view !== "Frontend")
            return options;
        return Promise.all([options, prepare(modules, menu, base)]).then(() => {
            deps.slots = slots;
            if (!deps.patched) {
                mountFallback();
                return;
            }
            refreshMainMenu();
        });
    }

    function setScreen(id) {
        if (!deps || !deps.slots || injected || fallback)
            return;
        clearTimeout(fallbackTimer);
        if (id === "mainmenu") {
            refreshMainMenu();
            fallbackTimer = setTimeout(() => { if (!injected) mountFallback(); }, 3000);
        }
    }

    function decorate(fn) {
        decorators.push(fn);
        refreshMainMenu();
    }

    exports.prepare = prepare;
    exports.decorate = decorate;
    exports.refreshMainMenu = refreshMainMenu;
    exports.addEntry = addEntry;
    exports.removeOwner = removeOwner;
    exports.LABEL_KEY = LABEL_KEY;
    exports.install = install;
    exports.setScreen = setScreen;
    exports.injected = () => injected;
});
