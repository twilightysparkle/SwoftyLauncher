// The main menu's home panel, F1 25's in F1 Manager's style: who is signed in to Discord in Swofty Launcher, the
// launcher's version and player count, and the latest video as one of the main menu's own picture tiles, which RB (E)
// or a click opens in the browser through the launcher. The data is the registry's `home` (F1 25's home_menu.json,
// pictures in the pak) and, while Play runs, `bridge.home`, read again every minute, with its pictures served live.
// The poll, the open request and the live picture loads all go through the core's loopback queue (lib/http.js).
define(["require", "exports", "./log", "./quiet", "./http", "./game", "../std/strings"], function (require, exports, log, quiet, http, game, strings) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const POLL_MS = 60000;
    const OPEN_GAP_MS = 3000;
    const PICTURE_MS = 5000;
    const WATCH_INPUT = "UI_TabNext";
    const RIGHT_BOX = "MainMenu_rightBox";
    const BOTTOM_RIGHT = "MainMenu_bottomRightDisplay";
    const VIDEO_ICON = "/img/icons/resumeGameplay.svg";
    let preact = null;
    let Tile = null;
    let root = "";
    let saved = null;
    let live = null;
    let homeUrl = null;
    let openUrl = null;
    let timer = 0;
    let failing = false;
    let lastOpen = 0;
    let redraw = () => { };
    const pictures = { avatar: null, thumbnail: null };
    const loading = { avatar: null, thumbnail: null };

    function valid(home) {
        return home && typeof home === "object" && home.discord && typeof home.discord === "object" ? home : null;
    }

    function current() {
        return live || saved;
    }

    function resolve(path, against) {
        if (typeof path !== "string" || !path)
            return null;
        if (/^[a-z]+:\/\//i.test(path))
            return path;
        return against + path.replace(/^\/+/, "");
    }

    function pathOf(home, name) {
        if (!home)
            return null;
        return name === "avatar" ? home.discord && home.discord.avatar : home.video && home.video.thumbnail;
    }

    function candidates(name) {
        const list = [];
        const fresh = resolve(pathOf(live, name), homeUrl ? homeUrl.replace(/\/?$/, "/") : "");
        if (fresh)
            list.push(fresh);
        const packed = resolve(pathOf(saved, name), root);
        if (packed && list.indexOf(packed) < 0)
            list.push(packed);
        return list;
    }

    function pick(name) {
        const list = candidates(name);
        const wanted = list.join("\n");
        if (loading[name] === wanted)
            return;
        loading[name] = wanted;
        const next = (i) => {
            if (loading[name] !== wanted)
                return;
            if (i >= list.length) {
                if (pictures[name] !== null) {
                    pictures[name] = null;
                    redraw();
                }
                return;
            }
            load(list[i]).then(() => {
                if (loading[name] !== wanted)
                    return;
                if (pictures[name] !== list[i]) {
                    pictures[name] = list[i];
                    redraw();
                }
            }, () => next(i + 1));
        };
        next(0);
    }

    function load(url) {
        const once = () => new Promise((resolve, reject) => {
            const img = new Image();
            img.onload = () => resolve();
            img.onerror = () => reject(new Error("cannot load " + url));
            img.src = url;
        });
        return http.isLoopback(url) ? http.exclusive(once, null, PICTURE_MS) : once();
    }

    function pickAll() {
        pick("avatar");
        pick("thumbnail");
    }

    function poll() {
        clearTimeout(timer);
        if (quiet.gate("the home poll")) {
            timer = setTimeout(poll, POLL_MS);
            return;
        }
        http.request("GET", homeUrl, undefined, undefined, "home.poll").then((reply) => {
            if (reply.status === 200 && valid(reply.json)) {
                live = reply.json;
                failing = false;
                pickAll();
                redraw();
            }
            else if (reply.status !== 404) {
                throw http.failure(reply);
            }
        }).catch((err) => {
            if (err && err.dropped)
                return;
            if (!failing)
                log.core.warn("the launcher's home data is not available", err);
            failing = true;
        }).then(() => {
            timer = setTimeout(poll, POLL_MS);
        });
    }

    function watch() {
        const home = current();
        const url = home && home.video && home.video.url;
        if (!openUrl || !url || Date.now() - lastOpen < OPEN_GAP_MS)
            return false;
        lastOpen = Date.now();
        http.request("POST", openUrl, { url }).then((reply) => {
            if (reply.status === 200 || reply.status === 429)
                return;
            log.core.warn("the launcher did not open the video", http.failure(reply));
        }, (err) => log.core.warn("cannot reach the launcher to open the video", err));
        return true;
    }

    function grouped(n) {
        const digits = String(Math.floor(n));
        let out = "";
        for (let i = 0; i < digits.length; ++i) {
            if (i && (digits.length - i) % 3 === 0)
                out += ",";
            out += digits[i];
        }
        return out;
    }

    function metaLine(home) {
        const parts = [];
        if (typeof home.launcher_version === "string" && home.launcher_version)
            parts.push("Swofty Launcher " + home.launcher_version);
        else
            parts.push("Launched with Swofty Launcher");
        if (live && typeof live.online === "number" && live.online > 0)
            parts.push(grouped(live.online) + " currently playing");
        return parts.join("  ·  ");
    }

    function account(home) {
        const h = preact.h;
        const discord = home.discord;
        const signedIn = discord.signed_in === true;
        const name = signedIn ? (typeof discord.name === "string" && discord.name ? discord.name : "Discord") : "";
        const avatar = pictures.avatar
            ? h("img", { className: "swofty-home-avatar", src: pictures.avatar })
            : h("div", { className: "swofty-home-avatar " + (signedIn ? "initial" : "signedOut") }, signedIn ? name.charAt(0).toUpperCase() : "");
        return h("div", { key: "account", className: "swofty-home-account" },
            avatar,
            h("div", { className: "swofty-home-accent" }),
            h("div", { className: "swofty-home-who" },
                h("div", { className: "swofty-home-caption" }, signedIn ? "Signed in to Discord as" : "Discord"),
                h("div", { className: "swofty-home-name" }, signedIn ? name : "Not signed in"),
                h("div", { className: "swofty-home-meta" }, metaLine(home))));
    }

    function video(home, menu) {
        const v = home.video;
        if (!v || typeof v.title !== "string" || !pictures.thumbnail)
            return null;
        const h = preact.h;
        const canOpen = !!openUrl && typeof v.url === "string";
        const props = {
            key: "video",
            rootClassName: "swofty-home-video",
            label: strings.text(v.title),
            icon: VIDEO_ICON,
            texture: "'" + pictures.thumbnail + "'",
            outcome: "swoftyHomeVideo",
            modifiers: "noSlashes",
            focusable: false,
        };
        if (canOpen) {
            props.onSelect = watch;
            props.inputName = WATCH_INPUT;
            props.alwaysShowInputIcon = true;
            if (menu && menu._inputs && typeof menu._inputs.get === "function")
                props.manualFocusKey = menu._inputs.get("swoftyHomeVideo");
        }
        else {
            props.showInputIcon = false;
        }
        return h(Tile, props, h("div", { className: "swofty-home-videoCaption" }, canOpen ? "Latest video  ·  Watch" : "Latest video"));
    }

    function decorate(tree, menu, find) {
        const home = current();
        if (!home || !preact || !Tile)
            return;
        const box = find(tree, (attrs) => hasClass(attrs, RIGHT_BOX), 0);
        if (!box)
            return;
        const bottom = find(box, (attrs) => hasClass(attrs, BOTTOM_RIGHT), 0);
        const panel = (inFlow) => preact.h("div", { key: "swofty-home", className: inFlow ? "swofty-home inFlow" : "swofty-home" }, account(home), video(home, menu));
        if (bottom)
            bottom.children.unshift(panel(true));
        else
            box.children.push(panel(false));
    }

    function hasClass(attrs, name) {
        return typeof attrs.className === "string" && attrs.className.split(" ").indexOf(name) >= 0;
    }

    function install(options) {
        preact = options.preact;
        root = options.root;
        saved = valid(options.home);
        const bridge = options.bridge || {};
        homeUrl = http.loopback(bridge.home);
        openUrl = http.loopback(bridge.open);
        if (!saved && !homeUrl)
            return Promise.resolve(false);
        return game.load("project/modules/frontend/components/FrontendTextureButton").then((m) => {
            Tile = m && m.FrontendTextureButton;
            if (!Tile) {
                log.core.warn("the main menu's picture tile was not found: no home panel");
                return false;
            }
            redraw = options.redraw;
            options.decorate(decorate);
            pickAll();
            if (homeUrl)
                poll();
            return true;
        });
    }

    exports.install = install;
    exports.watch = watch;
    exports.current = current;
});
