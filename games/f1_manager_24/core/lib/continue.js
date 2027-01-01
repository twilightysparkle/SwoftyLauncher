// What the dashboard's Continue button asks for, in the log: one line when it changes and one for every press, so a
// report of a button that does nothing says what the game was waiting for. Reads only.
define(["require", "exports", "./log", "./game"], function (require, exports, log, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const BUTTON = "project/components/ContinueButton";
    const TYPES = "project/data/AdvanceTypesData";

    let m = null;
    let last = null;

    // The stock ContinueButton is used on other screens too; the dashboard's is the one the tutorial points at.
    function dashboard(props) {
        const steps = props && props.tutorialStepItems;
        return !!(steps && steps[0] && steps[0].tutorialArea === "continueButton");
    }

    function screen() {
        try {
            const name = m.screens.ScreenID[m.navigation.get()];
            return typeof name === "string" ? name : "unknown";
        }
        catch (e) {
            return "unknown";
        }
    }

    function day() {
        try {
            const value = m.DS.getValue(["Calendar"], "currentDay");
            return typeof value === "number" ? value : "unknown";
        }
        catch (e) {
            return "unknown";
        }
    }

    function read(button, props, state) {
        const type = props.advanceType;
        const greyed = !!(props.disabled || (state && state.disabled));
        const name = typeof m.names[type] === "string" ? m.names[type] : "unknown";
        return {
            key: type + "|" + greyed,
            text: "asks " + name + " (" + type + "), " + (greyed ? "greyed" : "enabled") + ", screen " + screen() + ", day " + day(),
        };
    }

    function changed(button, props, state) {
        if (!dashboard(props))
            return;
        const now = read(button, props, state);
        if (now.key === last)
            return;
        last = now.key;
        log.core.info("Continue button: " + now.text);
    }

    function pressed(button) {
        if (dashboard(button.props))
            log.core.info("Continue pressed: " + read(button, button.props, button.state).text);
    }

    function wrap(proto, name, note) {
        const own = proto[name];
        proto[name] = function (props, state) {
            try {
                note(this, props, state);
            }
            catch (e) {
                log.core.debug("the Continue button could not be read", e);
            }
            return own.apply(this, arguments);
        };
    }

    // Wraps the button's render and press once. False, with nothing said, on a build without these names.
    function watch(found) {
        const proto = found.Button && found.Button.prototype;
        if (!proto || !found.names || typeof proto.render !== "function" || typeof proto.performSelect !== "function")
            return false;
        if (proto.__swoftyContinue)
            return true;
        m = found;
        last = null;
        proto.__swoftyContinue = true;
        wrap(proto, "render", (button, props, state) => changed(button, props || button.props, state || button.state));
        wrap(proto, "performSelect", pressed);
        return true;
    }

    function install(context) {
        return game.loadAll([BUTTON, TYPES]).then((loaded) => watch({
            Button: loaded[BUTTON] && loaded[BUTTON]._ContinueButton,
            names: loaded[TYPES] && loaded[TYPES].AdvanceType,
            DS: context.modules.DataStore,
            navigation: context.modules.TeamManagementNavigation,
            screens: context.modules.TeamScreens,
        }));
    }

    exports.install = install;
    exports.watch = watch;
});
