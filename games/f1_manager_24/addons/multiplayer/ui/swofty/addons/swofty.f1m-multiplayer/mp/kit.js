define(["./note"], function (Note) {
    "use strict";

    var PREACT = "common/lib/preact";
    var BUTTON = "project/components/SimpleButton";
    var PRESS = "common/components/ButtonBehaviour";
    var FOCUS = "common/components/Focusable";
    var LOGO = "project/components/TeamLogo";
    var TABLE = "project/components/dataTable/DSCollectionFocusableRow";
    var STYLES = "common/util/CSSUtil";
    var PANELS = "project/components/PanelWithFocusableChildren";
    var PARTS = [
        [PANELS, "PanelWithFocusAppearance"],
        [PANELS, "PanelWithFocusableChildren"],
        [TABLE, "DSCollectionRowBase"],
        ["common/components/Tab", "Tab"],
        ["project/components/TabBarWithInputIcons", "TabBarWithInputIcons"],
        ["project/components/ButtonTile", "ButtonTile"],
        ["project/components/IconButton", "IconButton"],
        ["project/modules/raceWeekend/SmallNavButton", "SmallNavButton"],
        ["project/components/BackButton", "BackButton"],
        ["project/components/BreadcrumbBar", "BreadcrumbBar"],
        ["project/components/InfoPanel", "InfoPanel"],
        ["project/components/InfoPanelSubTitle", "InfoPanelSubTitle"],
        ["project/components/IconLabel", "IconLabel"],
        ["project/components/LineDivider", "LineDivider"],
        ["project/components/TeamLabel", "TeamLabel"],
        ["project/components/StaffBanner", "StaffBannerSkin"],
        ["project/modules/dialogsModule/components/HorizontalDialogBox", "ModalHorizontalDialogBox"],
        ["project/utils/NotificationsService", "show"]
    ];
    var SHEETS = [
        "project/components/standings/TeamManagementStandings",
        "project/components/DSCollectionTable",
        "project/components/NavTab",
        "project/components/raceWeekend/notifications/RaceControlNotification"
    ];
    var WIDTHS = ["flex", "width0", "width1", "width2", "width3", "width4", "width5", "width6", "width7", "width8", "width9"];
    var VALUES = { ready: "positiveValue", waiting: "highlightValue", live: "highlightValue", warning: "warningValue", lost: "negativeValue", idle: "faded" };
    var TOASTS = { waiting: 0, live: 1, idle: 1, text: 1, ready: 2, warning: 0, lost: 3 };
    var DARK = "#15151E";
    var LIGHT = "#F7F4F1";
    var READABLE = 4.5;
    var CUSTOM_TEAM = 32;
    var STYLES_KEPT = 400;
    var STOCK = {
        1: "#E8002D", 2: "#FF8000", 3: "#3671C6", 4: "#27F4D2", 5: "#0093CC",
        6: "#64C4FF", 7: "#B6BABD", 8: "#6692FF", 9: "#52E252", 10: "#229971"
    };
    var TONES = ["ready", "waiting", "live", "warning", "lost", "idle", "text"];
    var STATE_ICONS = { ready: "checkmark", waiting: "timer", live: "resumeRace", warning: "warningTriangle", lost: "cross" };
    var ICONS = {
        ready: "checkmark", waiting: "timer", live: "resumeRace", warning: "warningTriangle", lost: "cross",
        host: "steeringWheel", player: "person", chat: "speechBubble", trade: "swap", report: "investigation",
        penalty: "penalty", flag: "flag", locked: "lock", day: "calendar", race: "sessionRace", podium: "podium",
        pause: "pause", watch: "eye", info: "info", next: "continueArrow", mail: "inbox", leave: "quit"
    };
    var TITLE_SIZES = ["hero", "xl", "l", "m", "s"];
    var TITLE_VH = { hero: 3.334, xl: 2.963, l: 2.223, m: 2.037, s: 1.852 };
    var TITLE_LINES = 2;
    var WORD_GAP = 0.26;
    var WIDTH_SAFE = 0.97;
    var LETTERS = [[0.3, ",.'!:"], [0.36, "I-"], [0.66, "1237LJ5"], [0.72, "CEFSZ689"], [0.78, "ABDGKPRTVXY04"], [0.86, "HOQU"], [0.94, "N"], [1.17, "MW"]];
    var TEXT_SIZES = ["l", "m", "s", "xs"];
    var MARK_SIZES = ["s", "m", "l", "xl", "full"];

    // The game loads letters for its own language only. These are its other files, loaded when a text needs them; the
    // stylesheets name them after the game's font. Cyrillic first, because the Japanese files have those letters too.
    var SCRIPTS = [
        { letters: /[\u0370-\u052F]/, end: "Ru", files: ["RU/Formula1_CyrGrk-Display-Regular.otf", "RU/Formula1_CyrGrk-Display-Bold_web.otf", "RU/NotoSans-Regular.ttf"] },
        { letters: /[\u3000-\u30FF\u31F0-\u31FF\u3400-\u9FFF\uFF00-\uFFEF]/, end: "Jp", files: ["JP/NotoSansJP-Bold.otf", "JP/NotoSansJP-Black.otf", "JP/NotoSansJP-Regular.otf"] }
    ];
    var FACES = ["MpF1", "MpDisplay", "MpParagraph"];
    var FOREIGN = /[\u0370-\u052F\u3000-\u9FFF\uFF00-\uFFEF]/;

    var current = null;
    var faces = {};
    var uses = 0;
    var sheet = null;
    var game = {};
    var loading = null;
    var turn = 0;
    var elements = [];
    var early = [];
    var Host = null;
    var colours = {};
    var styles = {};
    var styleCount = 0;

    function cls() {
        var out = [];
        for (var i = 0; i < arguments.length; i++) {
            var a = arguments[i];
            if (!a)
                continue;
            if (Array.isArray(a)) {
                var inner = cls.apply(null, a);
                if (inner)
                    out.push(inner);
            }
            else if (typeof a === "object")
                Object.keys(a).forEach(function (k) { if (a[k]) out.push(k); });
            else
                out.push(String(a));
        }
        return out.join(" ");
    }

    function names(list, max) {
        var all = (list || []).map(function (n) { return String(n || "Player"); });
        var most = Math.max(1, max || 3);
        var shown = all.length > most ? all.slice(0, Math.max(1, most - 1)).concat(all.length - Math.max(1, most - 1) + " more") : all;
        if (shown.length < 2)
            return shown.join("");
        return shown.slice(0, -1).join(", ") + " and " + shown[shown.length - 1];
    }

    function nameTail(who) {
        return [who && who.me ? "(you)" : "", who && who.host ? "\u00b7 Host" : ""].filter(Boolean).join(" ");
    }

    function oneOf(list, value, otherwise) {
        return list.indexOf(value) >= 0 ? value : otherwise;
    }

    function steady() {
        var style = Object.assign.apply(null, [{}].concat(Array.prototype.slice.call(arguments)));
        var key = JSON.stringify(style);
        if (key === "{}")
            return undefined;
        if (styles[key])
            return styles[key];
        if (styleCount >= STYLES_KEPT) {
            styles = {};
            styleCount = 0;
        }
        styleCount += 1;
        return styles[key] = style;
    }

    // The style of a part's outer element: the same object while the part is up, another one for the next part. The game's
    // Preact clears that element's style when a part goes, gives the element to the next part of its kind and writes only
    // a style that is another object. part is the component that draws.
    function rootStyle(part, style) {
        if (!style || !part || typeof part.setState !== "function")
            return style;
        if (part.styleFrom !== style) {
            part.styleFrom = style;
            part.styleOwn = Object.assign({}, style);
        }
        return part.styleOwn;
    }

    function toneOf(value) {
        return oneOf(TONES, value, null);
    }

    function isTeam(team) {
        return typeof team === "number" && team > 0 && team % 1 === 0;
    }

    function rgb(hex) {
        var m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(String(hex === null || hex === undefined ? "" : hex).trim());
        if (!m)
            return null;
        var s = m[1].length === 3 ? m[1].replace(/./g, "$&$&") : m[1];
        return [0, 2, 4].map(function (i) { return parseInt(s.substr(i, 2), 16); });
    }

    function toHex(c) {
        return "#" + c.map(function (v) { return ("0" + Math.round(v).toString(16)).slice(-2); }).join("").toUpperCase();
    }

    function luminance(c) {
        var l = c.map(function (v) {
            var s = v / 255;
            return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
    }

    function contrast(a, b) {
        var ca = rgb(a);
        var cb = rgb(b);
        if (!ca || !cb)
            return 1;
        var la = luminance(ca);
        var lb = luminance(cb);
        return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
    }

    function readable(hex, on) {
        var c = rgb(hex);
        if (!c)
            return LIGHT;
        var back = on || DARK;
        var up = contrast(LIGHT, back) >= contrast(DARK, back);
        var goal = up ? 255 : 0;
        for (var t = 0; t < 1; t += 0.05) {
            var tried = toHex(c.map(function (v) { return v + (goal - v) * t; }));
            if (contrast(tried, back) >= READABLE)
                return tried;
        }
        return up ? "#FFFFFF" : "#000000";
    }

    function inkOn(hex) {
        return contrast(DARK, hex) >= contrast(LIGHT, hex) ? DARK : LIGHT;
    }

    function shades(hex) {
        var c = rgb(hex);
        var fill = c ? toHex(c) : LIGHT;
        return { fill: fill, text: readable(fill), ink: inkOn(fill) };
    }

    function liveHex(team) {
        try {
            var body = typeof document !== "undefined" && document.body;
            var value = body && body.style.getPropertyValue("--team" + team);
            return rgb(value) ? value : null;
        }
        catch (e) {
            return null;
        }
    }

    function teamColour(team) {
        var hex = isTeam(team) ? liveHex(team) || STOCK[team] || LIGHT : LIGHT;
        return colours[hex] || (colours[hex] = shades(hex));
    }

    function teamVar(team) {
        return isTeam(team) && (STOCK[team] || team === CUSTOM_TEAM) ? "var(--team" + team + ")" : "var(--mp-idle)";
    }

    function peek(path) {
        try {
            var r = typeof globalThis !== "undefined" ? globalThis.require : null;
            return typeof r === "function" && r.defined && r.defined(path) ? r(path) : null;
        }
        catch (e) {
            return null;
        }
    }

    function read(text) {
        if (typeof text !== "string" || !FOREIGN.test(text) || !current || !current.game || typeof current.game.cssText !== "function")
            return;
        SCRIPTS.forEach(function (script) {
            if (faces[script.end] || !script.letters.test(text))
                return;
            try {
                faces[script.end] = current.game.cssText(script.files.map(function (file, i) {
                    return "@font-face { font-family: " + FACES[i] + script.end + "; src: url(\"fonts/" + file + "\"); }";
                }).join("\n")) || {};
            }
            catch (e) {
                faces[script.end] = {};
            }
        });
    }

    function readAll(list) {
        for (var i = 0; i < list.length; i++)
            if (Array.isArray(list[i]))
                readAll(list[i]);
            else
                read(list[i]);
    }

    // The game's Preact doesn't draw a component again whose props are equal, so a part drawn before the game's
    // components were there gets one changed prop when they are.
    function h(type, attributes) {
        var args = Array.prototype.slice.call(arguments);
        readAll(args.slice(2));
        if (elements.indexOf(type) >= 0)
            args[1] = Object.assign({}, attributes, { kitTurn: turn });
        var preact = current && current.h ? current : peek(PREACT);
        return preact ? preact.h.apply(null, args) : null;
    }

    // A part drawn before the game's components were there draws itself again when they are, whatever its screen does.
    function host(Component) {
        if (Host && Host.of === Component)
            return Host;
        Host = class MultiplayerPart extends Component {
            componentDidMount() {
                if (this.drawn !== turn)
                    this.forceUpdate();
                early.push(this);
            }
            componentWillUnmount() {
                early = early.filter(function (one) { return one !== this; }, this);
            }
            render(props) {
                this.drawn = turn;
                return props.draw.call(this, Object.assign({}, props.given));
            }
        };
        Host.of = Component;
        return Host;
    }

    function live(draw) {
        return function (props) {
            var preact = current && current.preact;
            return preact && preact.Component ? h(host(preact.Component), { draw: draw, given: props }) : draw.call(this, props);
        };
    }

    function redraw() {
        early.slice().forEach(function (one) {
            if (one.drawn !== turn && early.indexOf(one) >= 0)
                one.forceUpdate();
        });
    }

    function pickRow() {
        return game.decorate(class MultiplayerRow extends game.ButtonBehaviour {
            render(props, state) {
                var on = !!(props.focused || props.toggled || state && state.hover && !props.disabled);
                var root = super.render(props.paint ? Object.assign({}, props, { modifiers: cls(props.modifiers, on && "focused"), children: props.paint(on) }) : props, state);
                root.attributes.style = rootStyle(this, props.look);
                root.attributes.ref = props.elRef;
                return root;
            }
        });
    }

    function load(std) {
        if (loading)
            return loading;
        var take = function (path, name) {
            return std.game.require(path).then(function (m) {
                game[name] = m && typeof m[name] === "function" ? m[name] : null;
                return m;
            }).then(null, function () { game[name] = null; });
        };
        if (!std.game || typeof std.game.require !== "function")
            return Promise.resolve(false);
        loading = Promise.all([
            take(BUTTON, "SimpleButton"),
            take(LOGO, "TeamLogoSmall"),
            take(PRESS, "ButtonBehaviour"),
            take(FOCUS, "decorate"),
            std.game.require(STYLES).then(function (m) {
                SHEETS.forEach(function (path) { m.loadCSS(path); });
            }).then(null, function () { game.unstyled = true; })
        ].concat(PARTS.map(function (part) { return take(part[0], part[1]); }))).then(function (all) {
            turn += 1;
            game.logos = game.TeamLogoSmall ? all[1] : null;
            try {
                game.PickRow = game.ButtonBehaviour && game.decorate ? game.PickRow || pickRow() : null;
            }
            catch (e) {
                game.PickRow = null;
            }
            var whole = !!(game.SimpleButton && game.logos && game.PickRow);
            if (!whole)
                loading = null;
            redraw();
            return whole;
        });
        return loading;
    }

    function use(std) {
        if (!std)
            throw new TypeError("Kit.use(std): std is missing");
        current = std;
        uses += 1;
        if (!sheet && typeof std.css === "function")
            sheet = std.css("mp/kit.css");
        load(std);
        var done = false;
        return function () {
            if (done)
                return;
            done = true;
            uses -= 1;
            if (uses > 0)
                return;
            uses = 0;
            if (sheet && typeof sheet.remove === "function")
                sheet.remove();
            sheet = null;
            Object.keys(faces).forEach(function (end) {
                if (faces[end] && typeof faces[end].remove === "function")
                    faces[end].remove();
            });
            faces = {};
        };
    }

    function ready() {
        return current ? load(current) : Promise.resolve(false);
    }

    function colourStyle(props) {
        return steady(isTeam(props.team) && props.tinted ? { color: teamColour(props.team).text } : null, props.style);
    }

    function part(name, look, props, label, inner) {
        if (game[name])
            return h(game[name], props, inner);
        if (game[name] === null)
            return null;
        return h("div", {
            className: cls(look, props.rootClassName, props.modifiers, { disabled: props.disabled, toggled: props.toggled }),
            onClick: props.disabled ? undefined : props.onSelect
        }, label, inner);
    }

    function iconPath(name) {
        return name ? "img/icons/" + (ICONS[name] || name) + ".svg" : undefined;
    }

    function pressed(props) {
        return typeof props.onSelect === "function" && !props.disabled ? function () { props.onSelect(props.userData); } : undefined;
    }

    function pads(props) {
        return { focusable: !!props.focus, focusOnHover: !!props.focus, defaultFocus: !!props.defaultFocus, outcome: props.outcome || "open" };
    }

    function Header(props) {
        var crumbs = [props.text, props.sub].filter(Boolean).map(function (label) { return { label: label }; });
        var bar = part("BreadcrumbBar", "BreadcrumbBar_root", { breadcrumbs: crumbs, hasAccentVisual: true, modifiers: props.modifiers }, crumbs.map(function (c) { return c.label; }).join(" / "));
        return h("div", { className: cls("mp-header", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            props.onBack ? h(Back, { onSelect: props.onBack, focus: props.focus }) : null, bar);
    }

    function Back(props) {
        return h("div", { className: "mp-press" }, part("BackButton", "BackButton_root", Object.assign(pads(props), { onSelect: pressed(props), outcome: "back" })));
    }

    function PanelHead(props) {
        if (!props.title && !props.end && !props.onBack && !props.onClose)
            return null;
        return h("div", { className: "TeamManagementStandings_header" },
            props.onBack ? h("div", { className: "mp-panel-back" }, h(Back, { onSelect: props.onBack, focus: props.focus })) : null,
            h("div", { className: "TeamManagementStandings_headerText" },
                props.title ? h("div", { className: "TeamManagementStandings_headerTop" }, props.title) : null,
                props.sub ? h("div", { className: "TeamManagementStandings_headerBottom" }, props.sub) : null),
            props.end || props.onClose ? h("div", { className: "mp-panel-end" }, props.end,
                props.onClose ? h(IconButton, { icon: "cross", onSelect: props.onClose, focus: props.focus, outcome: "close" }) : null) : null);
    }

    function Panel(props) {
        var body = part(props.focus ? "PanelWithFocusableChildren" : "PanelWithFocusAppearance", "PanelWithFocusableChildren_root", {
            rootClassName: "mp-panel-frame",
            modifiers: cls(props.light && "altBackground", props.modifiers)
        }, null, [h(PanelHead, Object.assign({}, props, { children: undefined }))].concat(props.children));
        return h("div", { className: cls("mp-panel", props.className), style: rootStyle(this, steady(props.width ? { width: props.width } : null, props.style)), ref: props.elRef }, body);
    }

    function InfoPanel(props) {
        var body = part("InfoPanel", "InfoPanel_root", {
            title: props.title ? gameText(props.title) : undefined, subTitle: props.sub ? gameText(props.sub) : undefined,
            description: props.text ? richText(props.text) : undefined, modifiers: cls("noAnimate", props.modifiers)
        }, game.InfoPanel ? null : [props.title, props.sub, props.text].filter(Boolean).map(function (t) { return h("div", null, t); }), props.children);
        return h("div", { className: cls("mp-panel", props.className), style: rootStyle(this, steady(props.width ? { width: props.width } : null, props.style)), ref: props.elRef }, body);
    }

    function SubTitle(props) {
        return part("InfoPanelSubTitle", "InfoPanelSubTitle_root", {
            label: gameText(props.text), icon: iconPath(props.icon), rootClassName: props.className, modifiers: cls("unfocusablePanel", props.modifiers)
        }, props.text, props.children);
    }

    function Value(props) {
        var tone = toneOf(props.tone);
        return part("IconLabel", "IconLabel_root", {
            icon: iconPath(props.icon), label: gameText(props.label), sublabel: props.note ? gameText(props.note) : undefined,
            value: props.value === undefined || props.value === null ? undefined : gameText(props.value),
            teamID: isTeam(props.team) ? props.team : undefined, rootClassName: props.className, modifiers: props.modifiers,
            valueModifiers: VALUES[tone]
        }, [props.label, props.note, props.value].filter(function (t) { return t !== undefined && t !== null; }).map(function (t) { return h("div", null, t); }), props.children);
    }

    function Divider(props) {
        return part("LineDivider", "LineDivider_root", { rootClassName: props.className, modifiers: props.modifiers });
    }

    function TeamLabel(props) {
        return isTeam(props.team) ? part("TeamLabel", "TeamLabel_root", {
            teamID: props.team, longTeamName: !!props.long, showIcon: props.logo !== false, showColour: !!props.line, rootClassName: props.className, modifiers: props.modifiers
        }) : null;
    }

    function Driver(props) {
        return part("StaffBannerSkin", "StaffBanner_root", {
            staffID: typeof props.staff === "number" ? props.staff : -1, teamID: isTeam(props.team) ? props.team : -1, staffName: props.name ? gameText(props.name) : "",
            label: gameText(props.note), showAnimation: false, rootClassName: props.className,
            modifiers: cls("reverseLabels bold borderTopRight tall", props.modifiers)
        }, [props.name, props.note].filter(Boolean).map(function (t) { return h("div", null, t); }), props.children);
    }

    function Count(props) {
        var n = Number(props.value) || 0;
        return n > 0 && !game.unstyled ? h("div", { className: cls("NavTab_notification", props.className) },
            h("div", { className: "NavTab_notificationContent" }, h("div", { className: "NavTab_notificationValue" }, n > 99 ? "99" : String(n)))) : null;
    }

    function IconButton(props) {
        var name = props.view ? "SmallNavButton" : "IconButton";
        return h("div", { className: cls("mp-press", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            part(name, "IconButton_root", Object.assign(pads(props), {
                icon: iconPath(props.icon), toggled: !!props.selected, disabled: !!props.disabled, onSelect: pressed(props), modifiers: props.modifiers
            }), null, h(Count, { value: props.count })));
    }

    function Tile(props) {
        var filled = [].concat(props.children || []).length > 0;
        var line = isTeam(props.team) ? h("div", { className: "mp-tile-team", style: steady({ backgroundColor: teamVar(props.team) }) }) : null;
        return h("div", { className: cls("mp-press", "mp-tile", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            part("ButtonTile", "ButtonTile_root", Object.assign(pads(props), {
                rootClassName: "mp-tile-root", contentClass: "mp-tile-content", label: filled && props.label ? gameText(props.label) : undefined,
                toggled: !!props.selected, disabled: !!props.disabled, onSelect: pressed(props), modifiers: props.modifiers
            }), filled && !game.ButtonTile ? props.label : null, [line].concat(filled ? props.children : h("div", { className: "mp-tile-label" }, props.label))));
    }

    function Tabs(props) {
        var tabs = props.tabs || [];
        var at = tabs.findIndex(function (t) { return t.id === props.selected; });
        var pick = function (id) { if (id !== props.selected && typeof props.onChange === "function") props.onChange(id); };
        if (game.Tab === null)
            return null;
        return h("div", { className: cls("mp-press", "mp-tabs", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            part("TabBarWithInputIcons", "TabBar_root", { toggledIndex: at, onChange: pick, focusable: !!props.focus, hideIcons: !props.focus }, null, tabs.map(function (t) {
                return part("Tab", "Tab_root", {
                    key: String(t.id), tabID: t.id, label: gameText(t.label), icon: iconPath(t.icon), disabled: !!t.disabled, notificationIcon: !!t.news,
                    toggled: t.id === props.selected, focusable: !!props.focus, focusOnHover: !!props.focus, onSelect: game.Tab ? undefined : function () { pick(t.id); }
                }, t.label);
            })));
    }

    function cellLook(column, i, count) {
        return cls(oneOf(WIDTHS, column.width, "flex"), column.center && "center", i === 0 && "firstColumn", i === count - 1 && "lastColumn");
    }

    function Table(props) {
        if (game.unstyled || game.DSCollectionRowBase === null)
            return null;
        var columns = props.columns || [];
        var draw = function (row) {
            return function (on) {
                return columns.map(function (c, i) {
                    var value = row.cells ? row.cells[c.id] : null;
                    var tone = toneOf(row.tones && row.tones[c.id]);
                    var inner = c.team && isTeam(value) ? h(TeamLabel, { team: value, modifiers: cls("header-18 large", on && "focused", !on && "noIconBackground") })
                        : value === undefined || value === null || value === "" ? "-" : value;
                    return h("div", { key: c.id, className: cls("DSCollectionTable_cell", cellLook(c, i, columns.length), c.strong && "points", c.dim && !on && "faded", !on && tone && VALUES[tone], on && "focused") }, inner);
                });
            };
        };
        return h("div", { className: cls("DSCollectionTable_root", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            props.head === false ? null : h("div", { className: "DSCollectionTable_header" }, columns.map(function (c, i) {
                return h("div", { key: c.id, className: cls("DSCollectionTable_headerCell", cellLook(c, i, columns.length)) }, c.label || "");
            })),
            h("div", { className: "DSCollectionTable_rows" }, (props.rows || []).map(function (row) {
                var on = !!row.selected;
                var act = row.onSelect || props.onSelect;
                var pick = typeof act === "function" && !row.disabled ? function () { act(row.id); } : undefined;
                var look = cls({ highlightedRow: row.mine && !on, focused: on, faded: row.disabled });
                var paint = draw(row);
                if (pick && game.PickRow)
                    return h(game.PickRow, {
                        key: String(row.id), rootClassName: "DSCollectionTable_row mp-press", modifiers: look, paint: function (lit) { return [
                            h("div", { key: "bar", className: cls("DSCollectionTable_rowLeftBar", look) }), lit ? h("div", { key: "stripes", className: "DSCollectionTable_focusStripes" }) : null
                        ].concat(paint(lit)); },
                        toggled: on, onSelect: pick, focusable: !!props.focus, defaultFocus: !!row.defaultFocus, outcome: "open"
                    });
                var inner = [on ? h("div", { key: "stripes", className: "DSCollectionTable_focusStripes" }) : null].concat(paint(on));
                return game.DSCollectionRowBase ? h(game.DSCollectionRowBase, { key: String(row.id), modifiers: look }, inner)
                    : h("div", { key: String(row.id), className: cls("DSCollectionTable_row", look), onClick: pick }, inner);
            })));
    }

    function MessageBox(props) {
        read(props.text);
        var buttons = (props.buttons || []).map(function (b) {
            return { label: gameText(b.label), icon: iconPath(b.icon), onSelect: b.onSelect, modifiers: "mp-names" };
        });
        return h("div", { className: "mp-box" }, part("ModalHorizontalDialogBox", "DialogHorizontalBox_contentRoot", {
            showDialog: props.show !== false, title: props.title ? richText(props.title) : undefined, description: props.text, icon: iconPath(props.icon), defaultButtons: buttons,
            modifiers: cls("whiteText mp-names", props.modifiers), onCloseAnimationFinished: props.onClosed
        }, game.ModalHorizontalDialogBox || props.show === false ? null : [props.title, props.text].map(function (t) { return h("div", null, t); }).concat((props.buttons || []).map(function (b) { return h(Button, Object.assign({}, b)); })), props.children));
    }

    function toast(title, options) {
        var o = options || {};
        if (!game.show)
            return false;
        read(String(title));
        read(o.text);
        try {
            var tone = TOASTS[toneOf(o.tone) || "text"];
            if (!o.text)
                game.show(Note.title(title, true), tone, iconPath(o.icon));
            else
                Note.pieces(title, o.text).forEach(function (part) {
                    game.show(Note.title(title), tone, iconPath(o.icon), undefined, Note.description({ h: h, preact: current && current.preact || peek(PREACT) }, part));
                });
            return true;
        }
        catch (e) {
            return false;
        }
    }

    function Banner(props) {
        if (game.unstyled)
            return null;
        var tone = toneOf(props.tone) || "text";
        var progress = markStyle(props);
        return h("div", { className: cls("RaceControlNotification_root", "mp-banner", "mp-banner-" + tone, props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            h("div", { className: "RaceControlNotification_glassBorder" }),
            h("div", { className: "RaceControlNotification_container" },
                props.text ? h("div", { className: "RaceControlNotification_right" },
                    h("div", { className: "RaceControlNotification_rightBackgroundColor" }),
                    h("div", { className: "RaceControlNotification_rightBackground" }),
                    h("div", { className: "RaceControlNotification_label" }, props.text)) : null,
                h("div", { className: "RaceControlNotification_left" },
                    props.icon ? h(Icon, { name: props.icon, tone: tone, className: "mp-banner-icon" }) : null,
                    h("div", { className: "RaceControlNotification_titleContainer" }, h("div", { className: "RaceControlNotification_title" }, props.title)))),
            progress ? h(Rule, { className: "mp-banner-rule", tone: tone, value: props.value, at: props.at, of: props.of, markRef: props.markRef }) : null);
    }

    function Icon(props) {
        var name = ICONS[props.name] || props.name;
        if (!/^[A-Za-z0-9_-]+$/.test(String(name || "")))
            return null;
        var tone = toneOf(props.tone) || "text";
        return h("div", {
            className: cls("mp-icon", "mp-icon-" + oneOf(TITLE_SIZES, props.size, "s"), "mp-icon-" + tone, props.className),
            style: rootStyle(this, steady({ backgroundImage: "url(img/icons/" + name + ".svg)" }, props.style)),
            ref: props.elRef
        });
    }

    function State(props) {
        var tone = toneOf(props.tone) || "idle";
        return h("div", { className: cls("mp-state", "mp-tone-" + tone, props.className), ref: props.elRef },
            props.icon ? h(Icon, { name: props.icon === true ? STATE_ICONS[tone] : props.icon, tone: tone }) : null,
            h("div", { className: "mp-state-word" }, props.text === undefined ? props.children : props.text));
    }

    function Text(props) {
        return h("div", {
            className: cls("mp-text", "mp-text-" + oneOf(TEXT_SIZES, props.size, "m"), toneOf(props.tone) && "mp-tone-" + props.tone, props.dim && "mp-dim", props.className),
            style: rootStyle(this, colourStyle(props)), ref: props.elRef
        }, props.children);
    }

    function titleParts(text) {
        var line = Array.isArray(text) ? text.length === 1 ? text[0] : null : text;
        if (typeof line !== "string")
            return null;
        var m = /^(.+) (and [^,]+)$/.exec(line);
        return (m ? m[1] : line).split(/\s+/).filter(Boolean).concat(m ? [m[2]] : []);
    }

    function letterWidth(letter) {
        for (var i = 0; i < LETTERS.length; i++)
            if (LETTERS[i][1].indexOf(letter) >= 0)
                return LETTERS[i][0];
        return letter === " " ? WORD_GAP : letter.charCodeAt(0) > 0x2E7F ? 1 : 0.86;
    }

    function wordWidth(word) {
        return word.toUpperCase().split("").reduce(function (sum, letter) { return sum + letterWidth(letter); }, 0);
    }

    function lineCount(parts, room) {
        var lines = 1;
        var used = 0;
        parts.forEach(function (part) {
            var wide = wordWidth(part);
            if (used && used + WORD_GAP + wide > room) {
                lines += 1;
                used = 0;
            }
            used += (used ? WORD_GAP : 0) + wide;
            if (used > room) {
                lines += Math.ceil(used / room) - 1;
                used = used % room;
            }
        });
        return lines;
    }

    function fitTitle(text, size, width) {
        var parts = titleParts(text);
        var at = TITLE_SIZES.indexOf(size);
        if (!parts || !(width > 0))
            return size;
        while (at < TITLE_SIZES.length - 1 && lineCount(parts, width * WIDTH_SAFE / TITLE_VH[TITLE_SIZES[at]]) > TITLE_LINES)
            at += 1;
        return TITLE_SIZES[at];
    }

    function Title(props) {
        var text = props.text === undefined ? props.children : props.text;
        var size = fitTitle(text, oneOf(TITLE_SIZES, props.size, "l"), props.width);
        var parts = titleParts(text);
        if (parts && !/^and ./.test(parts[parts.length - 1]))
            parts = null;
        return h("div", { className: cls("mp-title", "mp-title-" + size, props.align === "center" && "mp-title-center", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            props.over ? h("div", { className: "mp-title-over" }, props.over) : null,
            h("div", { className: cls("mp-title-text", parts && "mp-title-parts", toneOf(props.tone) && "mp-tone-" + props.tone), style: colourStyle({ team: props.team, tinted: true }) },
                parts ? parts.map(function (part, i) { return h("div", { key: i, className: "mp-title-part" }, part); }) : text),
            props.sub ? h("div", { className: "mp-title-sub" }, props.sub) : null);
    }

    function TeamMark(props) {
        var size = oneOf(MARK_SIZES, props.size, "m");
        var logos = game.logos;
        var Logo = !logos || !isTeam(props.team) ? null
            : size === "full" ? logos.TeamLogoBig || logos.TeamLogo
                : size === "l" || size === "xl" ? logos.TeamLogo || logos.TeamLogoSmall
                    : logos.TeamLogoSmall;
        return h("div", { className: cls("mp-mark", "mp-mark-" + size, props.dim && "mp-dim", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            Logo ? h(Logo, { team: props.team, rootClassName: "mp-mark-logo", modifiers: props.onTeam ? "hasTeamColorBackground" : undefined }) : null);
    }

    function PlayerName(props) {
        var size = oneOf(TITLE_SIZES, props.size, "m");
        return h("div", { className: cls("mp-name", "mp-name-" + size, props.me && "mp-name-me", props.away && "mp-name-away", props.className), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            props.mark && isTeam(props.team) ? h(TeamMark, { team: props.team, size: size === "s" ? "s" : "m" }) : null,
            h("div", { className: "mp-name-text", style: colourStyle({ team: props.team, tinted: props.tinted }) }, props.name || "Player"),
            props.me || props.host ? h("div", { className: "mp-name-tail" }, nameTail(props)) : null);
    }

    function fraction(value) {
        var n = Number(value);
        return isFinite(n) ? Math.min(1, Math.max(0, n)) : 0;
    }

    function markStyle(props) {
        if (typeof props.of === "number" && props.of > 0) {
            var at = Math.min(props.of - 1, Math.max(0, Number(props.at) || 0));
            return { width: 100 / props.of + "%", transform: "translateX(" + at * 100 + "%)" };
        }
        if (props.value !== undefined && props.value !== null)
            return { width: "100%", transform: (props.upright ? "scaleY(" : "scaleX(") + fraction(props.value) + ")" };
        return null;
    }

    function Rule(props) {
        var mark = markStyle(props);
        var colour = isTeam(props.team) ? { backgroundColor: teamVar(props.team) } : {};
        var tone = toneOf(props.tone);
        return h("div", {
            className: cls("mp-rule", props.upright && "mp-rule-upright", props.strong && "mp-rule-strong", mark && "mp-rule-track", !mark && tone && "mp-fill-" + tone, props.className),
            style: rootStyle(this, steady(mark ? null : colour, props.style)), ref: props.elRef
        }, mark ? h("div", {
            className: cls("mp-rule-mark", props.of ? "mp-rule-moves" : "mp-rule-fills", "mp-fill-" + (tone || "text")),
            style: steady(colour, mark), ref: props.markRef
        }) : null);
    }

    function halt(e) {
        if (e && typeof e.stopPropagation === "function")
            e.stopPropagation();
    }

    function Row(props) {
        var can = typeof props.onSelect === "function" && !props.disabled;
        var tone = toneOf(props.state);
        var look = cls("mp-row", "mp-row-" + oneOf(["l", "m", "s"], props.size, "m"), can && "mp-row-can", props.selected && "mp-row-selected", props.mine && "mp-row-mine", props.dim && "mp-dim", props.disabled && "mp-row-disabled", props.className);
        var style = steady(props.style);
        var pick = can ? function () { props.onSelect(props.userData); } : undefined;
        var type = can && game.PickRow ? game.PickRow : "div";
        return h(type, type === "div" ? { className: look, style: rootStyle(this, style), ref: props.elRef, onClick: pick } : {
            rootClassName: look, look: style, elRef: props.elRef, onSelect: pick,
            focusable: !!props.focus, defaultFocus: !!props.defaultFocus, outcome: props.outcome || "open"
        },
            isTeam(props.team) ? h("div", { className: "mp-row-edge", style: steady({ backgroundColor: teamVar(props.team) }) }) : null,
            props.lead !== undefined && props.lead !== null ? h("div", { className: "mp-row-lead" }, props.lead) : null,
            h("div", { className: "mp-row-main" },
                props.title !== undefined ? h("div", { className: "mp-row-title" }, props.title) : null,
                props.note ? h("div", { className: "mp-row-note" }, props.note) : null,
                props.children),
            props.stateText ? h(State, { tone: tone, text: props.stateText, icon: props.stateIcon }) : null,
            props.end !== undefined && props.end !== null ? h("div", { className: "mp-row-end", onMouseDown: can ? halt : undefined, onClick: can ? halt : undefined }, props.end) : null);
    }

    function gameText(label) {
        var text = String(label === undefined || label === null ? "" : label);
        read(text);
        return !text || /^\[[A-Z0-9_]+(:.*)?\]$/.test(text) ? text : "[STRING_LITERAL:Value=|" + text.replace(/\|/g, "/") + "|]";
    }

    function richText(text) {
        read(text);
        return String(text === undefined || text === null ? "" : text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/^\[/, "&#91;");
    }

    function Button(props) {
        var size = oneOf(["m", "l"], props.size, "m");
        var press = function () { if (!props.disabled && typeof props.onSelect === "function") props.onSelect(props.userData); };
        var label = props.label === undefined ? [].concat(props.children || []).join("") : props.label;
        var icon = iconPath(props.icon);
        var look = cls("mp-button", props.className);
        var body = game.SimpleButton ? h(game.SimpleButton, {
            rootClassName: look, label: gameText(label), icon: icon, disabled: !!props.disabled, toggled: !!(props.toggled || props.selected),
            modifiers: cls(size === "l" && "height-60", props.modifiers), onSelect: press,
            focusable: !!props.focus, focusOnHover: !!props.focus, defaultFocus: !!props.defaultFocus,
            outcome: props.outcome || "open",
            shortcutControlContextID: props.controlContext, inputName: props.inputName
        }) : h("div", { className: cls("SimpleButton_root", look, { disabled: props.disabled, toggled: props.toggled, "height-60": size === "l" }), onClick: press },
            icon ? h(Icon, { name: props.icon }) : null,
            h("div", { className: cls("SimpleButton_label", { disabled: props.disabled, toggled: props.toggled }) }, label));
        return h("div", { className: cls("mp-button-wrap", props.wide && "mp-button-wide"), style: rootStyle(this, steady(props.style)), ref: props.elRef },
            body,
            props.disabled && props.why ? h("div", { className: "mp-button-why" }, props.why) : null);
    }

    elements = [Title, Text, State, Row, PlayerName, TeamMark, Rule, Button, Icon, Header, Back, PanelHead, Panel, InfoPanel, SubTitle, Value, Divider,
        Table, Tabs, Tile, IconButton, Count, MessageBox, Banner, TeamLabel, Driver];

    return {
        use: use,
        ready: ready,
        h: h,
        cls: cls,
        names: names,
        nameTail: nameTail,
        Title: Title,
        Text: Text,
        State: State,
        Row: live(Row),
        PlayerName: live(PlayerName),
        TeamMark: live(TeamMark),
        Rule: Rule,
        Button: live(Button),
        Icon: Icon,
        Header: live(Header),
        Panel: live(Panel),
        InfoPanel: live(InfoPanel),
        SubTitle: live(SubTitle),
        Value: live(Value),
        Divider: live(Divider),
        Table: live(Table),
        Tabs: live(Tabs),
        Tile: live(Tile),
        IconButton: live(IconButton),
        Count: live(Count),
        MessageBox: live(MessageBox),
        toast: toast,
        Banner: Banner,
        TeamLabel: live(TeamLabel),
        Driver: live(Driver),
        TONES: TONES,
        ICONS: ICONS,
        teamColour: teamColour,
        teamVar: teamVar,
        model: { shades: shades, contrast: contrast, readable: readable, inkOn: inkOn, markStyle: markStyle, gameText: gameText, richText: richText, titleParts: titleParts, fitTitle: fitTitle }
    };
});
