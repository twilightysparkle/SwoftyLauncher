// The text of the room's notifications in the game's own bar. The game gives such a text a colour it doesn't define and
// room for little more than one row beside an empty icon. Only our own texts change that: the game's stay as they are.
define([], function () {
    "use strict";

    // What the game sets, in thousandths of its rem: the bar is 45.6 rem wide, a field 2.8 rem high.
    var ROOM = 37444;
    var BAR = 39600;
    var TITLE = 23333;
    var ROWS = 2;
    var TITLE_SIZE = 10;
    var TEXT_SIZE = 11.112;
    // For letters a little wider than the ones listed.
    var SAFE = 1.04;
    var CUT = "\u2026";
    var Text = null;
    // The widths of the characters from the space to the tilde, in hundredths of the font size.
    var TEXT_WIDTHS = [22, 25, 37, 56, 56, 56, 69, 21, 26, 26, 42, 56, 22, 44, 22, 41, 56, 56, 56, 56, 56, 56, 56, 56, 56, 56, 22, 25, 56, 56, 56, 45, 98, 60, 62, 54, 64, 55, 53, 62, 68, 25, 29, 57, 48, 84, 68, 66, 59, 66, 62, 54, 53, 64, 58, 89, 56, 54, 54, 33, 44, 33, 56, 63, 24, 50, 53, 44, 53, 50, 33, 51, 54, 22, 22, 48, 23, 84, 54, 53, 53, 53, 35, 46, 35, 53, 48, 76, 45, 48, 46, 35, 23, 35, 56];
    var TITLE_WIDTHS = [23, 32, 52, 83, 74, 85, 79, 30, 43, 43, 52, 58, 28, 36, 31, 37, 80, 60, 66, 66, 78, 66, 72, 65, 71, 72, 31, 29, 44, 44, 44, 60, 83, 84, 75, 68, 80, 71, 68, 80, 85, 33, 59, 77, 65, 113, 94, 83, 74, 83, 76, 70, 76, 82, 77, 117, 79, 75, 68, 42, 37, 42, 71, 43, 71];

    function clean(v) {
        return String(v === null || v === undefined ? "" : v).replace(/\s+/g, " ").trim();
    }

    function measure(said, widths, size, other) {
        var sum = 0;
        for (var i = 0; i < said.length; i++)
            sum += widths[said.charCodeAt(i) - 32] || (said.charCodeAt(i) > 0x2fff ? 100 : other);
        return sum * size * SAFE;
    }

    function textWidth(said) {
        return measure(said, TEXT_WIDTHS, TEXT_SIZE, 72);
    }

    // The game draws titles in capitals.
    function titleWidth(said) {
        return measure(said.toUpperCase(), TITLE_WIDTHS, TITLE_SIZE, 88);
    }

    // How many of the words fit into the rows. A word wider than a row takes as many as it needs.
    function fitting(words, wide, rows, width) {
        var row = 1;
        var used = 0;
        for (var i = 0; i < words.length; i++) {
            var w = width(words[i]);
            var gap = used ? width(" ") : 0;
            if (used && used + gap + w > wide) {
                row += 1;
                used = 0;
                gap = 0;
            }
            if (w > wide) {
                row += Math.ceil(w / wide) - 1;
                w = w % wide;
            }
            used += gap + w;
            if (row > rows)
                return i;
        }
        return words.length;
    }

    // At the end of a word, or inside the first one when that alone is too long.
    function cut(said, wide, rows, width) {
        var words = clean(said).split(" ");
        if (fitting(words, wide, rows, width) === words.length)
            return words.join(" ");
        for (var n = words.length - 1; n > 0; n--) {
            var kept = words.slice(0, n);
            kept[n - 1] = kept[n - 1].replace(/[,;:.]+$/, "") + CUT;
            if (fitting(kept, wide, rows, width) === n)
                return kept.join(" ");
        }
        var letters = Array.from(words[0]);
        while (letters.length > 1 && fitting([letters.join("") + CUT], wide, rows, width) < 1)
            letters.pop();
        return letters.join("") + CUT;
    }

    function title(said, alone) {
        return cut(said, alone ? BAR : TITLE, ROWS, titleWidth);
    }

    function name(said) {
        return cut(said, TITLE * 0.7, 1, titleWidth);
    }

    function fits(said) {
        return title(said) === clean(said);
    }

    // A long name makes way for what the title says about it.
    function about(who, words) {
        return fits(who + words) ? who + words : name(who) + words;
    }

    function wideOf(head) {
        return ROOM - Math.min(TITLE, titleWidth(title(head)));
    }

    function clip(head, said) {
        return cut(said, wideOf(head), ROWS, textWidth);
    }

    // A long text in pieces for one notification each, by whole sentences where they fit.
    function pieces(head, said) {
        var wide = wideOf(head);
        var left = clean(said).split(" ").filter(Boolean);
        var out = [];
        while (left.length) {
            var n = Math.max(1, fitting(left, wide, ROWS, textWidth));
            if (n < left.length)
                for (var i = n; i > n / 3; i--)
                    if (/[.;!?]$/.test(left[i - 1])) {
                        n = i;
                        break;
                    }
            out.push(cut(left.splice(0, n).join(" "), wide, ROWS, textWidth));
        }
        return out;
    }

    // The bar around our text: its height is free for larger letters, and the place of the icon it doesn't have is the text's.
    // Returns what it changed.
    function open(el) {
        var changed = [];
        function set(node, key, value) {
            if (!node)
                return;
            node.style[key] = value;
            changed.push(function () { node.style[key] = ""; });
        }
        for (var up = el; up; up = up.parentElement) {
            var has = " " + (up.className || "") + " ";
            if (has.indexOf(" Notification_footer_body ") >= 0) {
                set(up, "paddingRight", "1.1111111111rem");
                set(up.nextElementSibling, "display", "none");
            }
            else if (has.indexOf(" Notification_content ") >= 0) {
                set(up.firstElementChild, "boxSizing", "border-box");
                set(up.firstElementChild, "maxWidth", "25.5555555556rem");
            }
            else if (has.indexOf(" Notification_root ") >= 0) {
                set(up, "maxHeight", "12rem");
                break;
            }
        }
        return changed;
    }

    // Two of these rows are as high as the icon's field, so the bar keeps the game's height. A new object each time: the game's
    // Preact clears an element's styles before it uses it again, and sets only an object it hasn't had there.
    function style() {
        return { color: "#F7F4F1", lineHeight: "1.3888888889rem" };
    }

    // The game's Preact calls a ref before the element is in its bar, so only a mounted component finds the bar. It also uses
    // the elements of a bar that is gone for the next one, which may be the game's: what we changed goes back.
    function textIn(Component) {
        if (Text && Text.of === Component)
            return Text;
        Text = class RoomNoteText extends Component {
            componentDidMount() {
                this.changed = open(this.base);
            }
            componentWillUnmount() {
                (this.changed || []).forEach(function (undo) { undo(); });
                this.changed = [];
            }
            render(props) {
                return props.draw("div", { style: style() }, props.said);
            }
        };
        Text.of = Component;
        return Text;
    }

    // What the game's show() takes as its description. std has the game's h and preact.
    function description(std, said) {
        if (!said || !std || typeof std.h !== "function")
            return { description: said };
        var preact = std.preact;
        return { description: preact && preact.Component ? std.h(textIn(preact.Component), { draw: std.h, said: said }) : std.h("div", { style: style() }, said) };
    }

    return { title: title, name: name, fits: fits, about: about, clip: clip, pieces: pieces, description: description };
});
