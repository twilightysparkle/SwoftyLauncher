import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const dir = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const one = (title, said) => assert.deepEqual([...Note.pieces(title, said)], [said], title + ": " + said);
const LONG = "Alexander-Maximilian Featherston";

test("a text as wide as in the game's own bar takes the rows it took there", () => {
    one("Your career changed", "The host's game kept its own staff from your day, because the host changed");
    assert.equal(Note.pieces("Your career changed", "The host's game kept its own staff from your day, because the host changed the same staff. Look at your staff.").length, 2);
});

test("our own sentences fit whole beside their titles", () => {
    const parts = "Fit first: front wing on car 2 and 5 more.";
    for (const [title, said] of [
        ["The host's career is loading", "Set up your cars when it is in your game"],
        ["The host's career is loading", "It replaces what you changed here"],
        ["The room is waiting for you", "Finish here, go back and press the start button."],
        ["The room is waiting for you", parts],
        ["Order your pit stops", "Your cars don't make their planned stops by themselves."],
        [Note.about(LONG, " is due to stop next lap"), "No stop is ordered yet. Order it now."],
        ["Stewards' decision", LONG + ": 10 second penalty"],
        [LONG + " has new terms", "Driver loan. Open Deals on the room page."],
        ["Set-up", "You can't change the set-up during a session yet. Set the car up before the session starts."],
    ]) {
        assert.equal(Note.title(title), title);
        one(title, said);
    }
});

test("a long text is told whole, by sentences where they fit, and nothing is wider than two rows", () => {
    const said = "The host has been gone for 5 minutes, so Continue works in your game again. When the host is back, their career replaces the days you play alone. If the host opens the room again, join it with its new code.";
    const all = [...Note.pieces("The host", said)];
    assert.equal(all.join(" "), said);
    assert.equal(all[0], "The host has been gone for 5 minutes, so Continue works in your game again.");
    for (const part of all)
        assert.equal(Note.clip("The host", part), part);
    assert.deepEqual([...Note.pieces("The host", "")], []);
});

test("a cut is at the end of a word and says so, also for one endless word", () => {
    const cut = Note.clip("The room is waiting for you", "word, ".repeat(80));
    assert.match(cut, /^(word, )+word…$/);
    assert.match(Note.clip("The room", "x".repeat(400)), /^x+…$/);
    assert.match(Note.pieces("The room", "https://example.com/" + "x".repeat(400) + " Look at it.")[0], /…$/);
});

test("a title keeps what happened to a player with the longest name", () => {
    assert.equal(LONG.length, 32);
    for (const title of [LONG + " runs Aston Martin", LONG + " lost the connection", LONG + " has new terms"])
        assert.equal(Note.title(title), title);
    assert.equal(Note.about("Max Verstappen", " is due to stop next lap"), "Max Verstappen is due to stop next lap");
    assert.match(Note.about(LONG, " is due to stop next lap"), /^Alexander-.*… is due to stop next lap$/);
    assert.match(Note.name("W".repeat(32)), /^W+…$/);
    assert.ok(Note.fits(Note.name("W".repeat(32)) + " lost the connection"));
});

// Bars as the game's Preact makes them: an element is in its bar only after its ref was called, and the elements of a bar
// that is gone are used again for the next one, with what was set on them.
function bars() {
    const el = (className) => ({ className, parentElement: null, style: {}, kids: [], get firstElementChild() { return this.kids[0]; }, get nextElementSibling() { const all = this.parentElement.kids; return all[all.indexOf(this) + 1] || null; } });
    const put = (into, ...kids) => { into.kids = kids; kids.forEach((k) => { k.parentElement = into; }); return into; };
    const [outside, root, content, title, footer, body, icon, line] = ["NotificationContainer_inner", "Notification_root Yellow", "Notification_content Yellow", "Notification_title Yellow", "Notification_footer Yellow", "Notification_footer_body Yellow", "Notification_footer_iconContainer Yellow", "Notification_description Yellow"].map(el);
    put(root, put(content, title, footer));
    const styles = () => [outside, root, content, title, footer, body, icon, line].map((n) => Object.fromEntries(Object.entries(n.style).filter(([, v]) => v !== "")));
    let mounted = null;
    return {
        styles,
        show(vnode) {
            const one = typeof vnode === "object" && typeof vnode.type === "function" ? new vnode.type() : null;
            const drawn = one ? one.render(vnode.props) : vnode;
            const made = el("");
            if (drawn.props?.ref) drawn.props.ref(made);
            put(outside, root);
            put(footer, put(body, put(line, made)), icon);
            if (one) { one.base = made; one.componentDidMount(); }
            mounted = one;
            return drawn;
        },
        end() {
            root.parentElement = null;
            root.style = {};
            if (mounted) mounted.componentWillUnmount();
            mounted = null;
        }
    };
}
const std = { h: (type, props, said) => ({ type, props, said }), preact: { Component: class {} } };

test("our text opens the bar around it, and the game's next notification in the same elements has nothing of it", () => {
    const b = bars();
    const none = b.styles();
    for (let i = 0; i < 2; i++) {
        const drawn = b.show(Note.description(std, "Hello.").description);
        assert.deepEqual([drawn.type, drawn.said, drawn.props.style.color], ["div", "Hello.", "#F7F4F1"]);
        assert.equal(Number.parseFloat(drawn.props.style.lineHeight).toFixed(4), (2.7777777778 / 2).toFixed(4));
        assert.deepEqual(b.styles(), [{}, { maxHeight: "12rem" }, {}, { boxSizing: "border-box", maxWidth: "25.5555555556rem" }, {}, { paddingRight: "1.1111111111rem" }, { display: "none" }, {}]);
        b.end();
        b.show("The game's own text");
        assert.deepEqual(b.styles(), none);
        b.end();
    }
});

test("each notification brings a new style object, or the game's Preact leaves the element it uses again without one", () => {
    const drawn = () => { const v = Note.description(std, "Hello.").description; return new v.type().render(v.props).props.style; };
    assert.deepEqual({ ...drawn() }, { ...drawn() });
    assert.notEqual(drawn(), drawn());
});

test("a text still shows where the game's parts are missing", () => {
    assert.equal(Note.description({}, "Hello.").description, "Hello.");
    assert.equal(Note.description({ h: std.h }, "Hello.").description.props.style.color, "#F7F4F1");
});

test("every toast of ours goes through the one piece that makes it readable", () => {
    for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".js") && f !== "note.js"))
        assert.doesNotMatch(fs.readFileSync(path.join(dir, file), "utf8"), /(undefined,|description:|\?) \{ description:/, file);
});
