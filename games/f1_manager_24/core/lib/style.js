// Stylesheets the core and addons add, and the rules that hide stock elements. Hide rules live in one <style>
// element the core rebuilds whenever a rule or the current screen changes, so addons never replace stock files.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const rules = [];
    let hideElement = null;
    let screen = null;
    let serial = 0;

    function head() {
        return document.head || document.getElementsByTagName("head")[0] || document.body;
    }

    function link(url, owner) {
        const element = document.createElement("link");
        element.setAttribute("rel", "stylesheet");
        element.setAttribute("type", "text/css");
        element.setAttribute("href", url);
        element.setAttribute("data-swofty", owner || "core");
        head().appendChild(element);
        return { element, remove() { if (element.parentNode) element.parentNode.removeChild(element); } };
    }

    function text(css, owner) {
        const element = document.createElement("style");
        element.setAttribute("type", "text/css");
        element.setAttribute("data-swofty", owner || "core");
        element.textContent = css;
        head().appendChild(element);
        return {
            element,
            set(next) { element.textContent = next; },
            remove() { if (element.parentNode) element.parentNode.removeChild(element); },
        };
    }

    function matches(rule) {
        if (!rule.screens)
            return true;
        return !!screen && rule.screens.indexOf(screen) >= 0;
    }

    function rebuild() {
        const css = rules.filter(matches).map((rule) => {
            const body = rule.mode === "visibility" ? "visibility: hidden !important;"
                : rule.mode === "opacity" ? "opacity: 0 !important; pointer-events: none !important;"
                    : "display: none !important;";
            return rule.selector + " { " + body + " }";
        }).join("\n");
        try {
            if (!hideElement)
                hideElement = text(css, "core-hide");
            else
                hideElement.set(css);
        }
        catch (e) {
            log.core.error("cannot update the hide rules", e);
        }
    }

    function hide(selector, options, owner) {
        if (typeof selector !== "string" || !selector.trim())
            throw new TypeError("hide(): the selector is not a string");
        const screens = options && options.screen ? [].concat(options.screen) : null;
        const rule = { id: ++serial, selector, mode: options && options.mode || "display", screens, owner: owner || "core" };
        rules.push(rule);
        rebuild();
        return {
            remove() {
                const i = rules.indexOf(rule);
                if (i >= 0) {
                    rules.splice(i, 1);
                    rebuild();
                }
            },
        };
    }

    function removeOwner(owner) {
        let changed = false;
        for (let i = rules.length - 1; i >= 0; --i) {
            if (rules[i].owner === owner) {
                rules.splice(i, 1);
                changed = true;
            }
        }
        if (changed)
            rebuild();
        const nodes = document.querySelectorAll("[data-swofty]");
        for (let i = 0; i < nodes.length; ++i) {
            if (nodes[i].getAttribute("data-swofty") === owner && nodes[i].parentNode)
                nodes[i].parentNode.removeChild(nodes[i]);
        }
    }

    function setScreen(id) {
        if (id === screen)
            return;
        screen = id;
        if (rules.some((r) => r.screens))
            rebuild();
    }

    exports.link = link;
    exports.text = text;
    exports.hide = hide;
    exports.removeOwner = removeOwner;
    exports.setScreen = setScreen;
    exports.rules = () => rules.map((r) => ({ selector: r.selector, mode: r.mode, screens: r.screens, owner: r.owner }));
});
