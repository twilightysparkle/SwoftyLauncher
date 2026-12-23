import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/deals.js"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));
const HOUR = 3600 * 1000;

function load() {
    const h = (type, props, ...children) => ({ type, props: props || {}, children: children.flat(9) });
    const words = (keys) => (p) => h("div", { ref: p.elRef, onClick: p.onSelect }, ...keys.map((k) => p[k]), ...(p.children || []));
    const kit = {
        h,
        cls: (...a) => a.filter((x) => typeof x === "string").join(" "),
        teamVar: (t) => "var(--team" + t + ")",
        users: 0,
        use() { kit.users++; return () => { kit.users--; }; },
        ready: () => Promise.resolve(true),
        Title: words(["over", "text", "sub"]), Text: words([]), PlayerName: words(["name"]), TeamMark: words([]), Rule: words([]),
        Row: (p) => h("div", { ref: p.elRef, onClick: p.disabled ? undefined : p.onSelect }, p.title, p.note, p.stateText),
        Panel: words(["title", "sub"]), InfoPanel: words(["title"]), SubTitle: words(["text"]), Value: words(["label", "value"]), Driver: words(["name", "note"]),
        Table: (p) => h("div", {}, p.rows.map((r) => h("div", { onClick: r.disabled ? undefined : r.onSelect }, p.columns.map((c) => r.cells[c.id])))),
        toasts: [], toast(title, o) { kit.toasts.push([title, o.text]); return true; },
        Button: (p) => h("button", { onClick: p.disabled ? undefined : p.onSelect, label: p.label }, p.label)
    };
    const motion = { played: [], enter(el, kind) { motion.played.push(kind); }, stop() { } };
    let factory = null;
    vm.runInNewContext(source, { define: (_d, f) => { factory = f; }, Date, Promise });
    return { mod: factory(kit, motion), kit, motion, h };
}

function deal(extra) {
    return Object.assign({ id: 1, kind: "loan", from: "a", to: "b", by: "a", status: "offered", revision: 0, note: "", agreed: ["a"],
        terms: { kind: "loan", staff: 7, weeks: 4, wage_share: 60, fee: 2000000 } }, extra || {});
}

function room(deals, topics, me = "b") {
    return { room: { team_names: { 1: "Ferrari", 2: "McLaren" } }, link: { state: "up" }, topics: topics || [],
        live: { me, deals, members: [{ id: "a", name: "Alex", team: 1 }, { id: "b", name: "Sam", team: 2 }] } };
}

const { mod } = load();
const m = mod.model;
const ctx = (state) => m.ctxOf(state, { driver: (id) => ({ 7: "Oliver Bearman", 8: "Lando Norris" })[id] });
const look = (d, topics, me, pending, now) => {
    const s = room([d], topics, me);
    return m.view(m.book(s)[0], s, ctx(s), pending || null, now || 0);
};

test("no room or no deals gives an empty book, and other players' deals stay out", () => {
    assert.equal(m.book(null).length, 0);
    assert.equal(m.book({ room: null, live: null }).length, 0);
    assert.equal(m.book(room(undefined)).length, 0);
    assert.equal(m.book(room([deal({ from: "x", to: "y" })])).length, 0);
});

test("the room's book wins over an older topic", () => {
    const s = room([deal({ status: "declined" })], [{ topic: "deals.offer", at: 5, body: deal() }]);
    assert.equal(m.book(s)[0].status, "declined");
    assert.equal(m.book(room([], [{ topic: "deals.offer", at: 5, body: deal() }]))[0].at, 5);
    assert.equal(m.book(room([], [{ topic: "deals.book", body: { deals: [] } }])).length, 0);
});

test("the player's own team stands on the left and the driver with the team that gives", () => {
    const v = look(deal());
    assert.equal(v.left.teamName, "McLaren");
    assert.equal(v.left.driver, null);
    assert.equal(v.right.driver, "Oliver Bearman");
    const s = look(deal({ kind: "swap", terms: { give: 7, get: 8, cash: 0 } }));
    assert.equal(s.left.driver, "Lando Norris");
    assert.equal(s.right.driver, "Oliver Bearman");
});

test("every kind has its terms in words, with who pays", () => {
    const l = look(deal()).lines;
    assert.deepEqual(plain(l.map((x) => x.value)), ["4", "$2,000,000", "60%"]);
    assert.match(l[1].note, /McLaren pays Ferrari/);
    const swap = (cash) => look(deal({ kind: "swap", terms: { give: 7, get: 8, cash, effective_season: 2025 } })).lines;
    assert.match(swap(5)[0].note, /^Ferrari pays McLaren/);
    assert.match(swap(-5)[0].note, /^McLaren pays Ferrari/);
    assert.equal(swap(0)[1].value, "Season 2025");
    assert.match(look(deal({ kind: "engine_supply", terms: { season: 2025, fee_per_race: 9 } })).lines[1].note, /every race weekend/);
    assert.equal(look(deal({ kind: "design", terms: { design: 12, fee: 0 } })).lines[1].value, "Nothing");
    assert.equal(look(deal({ kind: "hire", terms: { staff: 7, salary: 100 } })).lines[1].value, "$100");
    assert.equal(look(deal({ kind: "reserve_loan", terms: { staff: 7, fee: 1 } })).lines[2].value, "100%");
    assert.equal(look(deal({ kind: "new_kind", terms: {} })).kind, "Deal");
});

test("both sides say what they give, and the list says which way it goes", () => {
    const v = look(deal());
    assert.equal(v.right.gives, "Oliver Bearman");
    assert.equal(v.left.gives, "$2,000,000 and 60% of the salary");
    const s = look(deal({ kind: "swap", terms: { give: 7, get: 8, cash: -5 } }));
    assert.equal(s.left.gives, "Lando Norris and $5");
    assert.equal(s.right.gives, "Oliver Bearman");
    const d = deal({ kind: "design", terms: { design: 12, fee: 0 } });
    assert.equal(look(d).left.gives, "Nothing");
    const state = room([d]);
    assert.equal(m.listNote(d, ctx(state)), "Design copy with Alex, Ferrari to McLaren");
    assert.equal(m.subject(d, ctx(state)).title, "Part design 12");
});

test("only the side that was asked can answer, the other can take it back", () => {
    assert.deepEqual(plain(look(deal()).can), { accept: true, decline: true, counter: true, withdraw: false });
    assert.deepEqual(plain(look(deal(), [], "a").can), { accept: false, decline: false, counter: false, withdraw: true });
    assert.deepEqual(plain(look(deal({ by: "b", revision: 1 })).can), { accept: false, decline: false, counter: false, withdraw: true });
    assert.ok(Object.values(look(deal({ status: "ready" })).can).every((x) => !x));
});

test("a sent answer is never shown as a result", () => {
    const v = look(deal(), [], "b", { answer: "accept", revision: 0 });
    assert.equal(v.phase.key, "sending");
    assert.equal(v.result, false);
    assert.equal(v.can.accept, false);
    assert.equal(look(deal(), [], "b", { answer: "accept", revision: 0, late: true }).can.accept, true);
});

test("accepted says the change is still to come, done only when applied", () => {
    const ready = look(deal({ status: "ready" })).phase;
    assert.equal(ready.word, "Accepted");
    assert.match(ready.line, /when the day moves on/);
    assert.match(look(deal({ status: "ready", kind: "engine_supply", terms: { season: 2026 } })).phase.line, /season 2026/);
    assert.equal(look(deal({ status: "applied" })).phase.word, "Deal done");
});

test("declined, taken back, expired and impossible each say why", () => {
    const no = [{ topic: "deals.decline", at: 1, body: deal({ status: "declined" }) }];
    assert.match(look(deal({ status: "declined" }), no, "a").phase.line, /^Sam said no/);
    assert.equal(look(deal({ status: "declined" }), no, "b").phase.word, "Taken back");
    assert.equal(look(deal({ status: "declined", closed_by: "b" })).phase.line, "You said no. Nothing changed.");
    assert.match(look(deal({ status: "declined" })).phase.line, /turned down or taken back/);
    assert.match(look(deal({ status: "expired" })).phase.line, /3 days/);
    const refused = (reason, summary) => look(deal({ status: "refused" }), [{ topic: "deals.applied", at: 1, body: { id: 1, status: "refused", reason, summary } }]).phase;
    assert.equal(refused("lineup").word, "No longer possible");
    assert.match(refused("lineup").line, /two race drivers/);
    assert.match(refused("else", "the team is full").line, /^The team is full\./);
    assert.match(look(deal({ status: "refused" })).phase.line, /could not make this deal/);
});

test("the time left comes from the offer, and is not made up without it", () => {
    const at = 1000 * HOUR;
    const t = (h) => look(deal(), [{ topic: "deals.offer", at, body: deal() }], "b", null, at + h * HOUR).time;
    assert.equal(t(1).text, "2 days left to answer");
    assert.equal(t(47).text, "25 hours left to answer");
    assert.equal(t(71).text, "1 hour left to answer");
    assert.match(t(71.5).text, /^Less than an hour/);
    assert.match(t(80).text, /^Time is up/);
    assert.equal(look(deal()).time.part, null);
    assert.equal(look(deal({ revision: 1, by: "a" }), [{ topic: "deals.offer", at, body: deal() }]).time.part, null, "an old offer's time is not the new one's");
    assert.equal(look(deal({ expires_at: 7200 }), [], "b", null, HOUR).time.text, "1 hour left to answer");
});

test("changing the terms stays inside the room's limits", () => {
    const d = deal();
    assert.equal(m.nudge(d, d.terms, "weeks", 1).weeks, 5);
    assert.equal(m.nudge(d, { weeks: 1 }, "weeks", -1).weeks, 1);
    assert.equal(m.nudge(d, { wage_share: 98 }, "wage_share", 1).wage_share, 100);
    assert.equal(m.nudge(d, { fee: 0 }, "fee", -1).fee, 0);
    assert.equal(m.nudge(deal({ kind: "swap" }), { cash: 0 }, "cash", -1).cash, -100000);
    assert.equal(m.nudge(d, d.terms, "staff", 1), d.terms);
    assert.equal(d.terms.weeks, 4);
});

// The game's own data: every value comes at once and stays.
function shelf(values, watches) {
    const watch = (value, fn) => {
        const w = { remove() { watches.splice(watches.indexOf(w), 1); } };
        watches.push(w);
        if (value !== undefined)
            fn(value);
        return w;
    };
    return {
        get: (at, prop, or) => (values[at.join("/")] || {})[prop] ?? or,
        watch: (at, prop, fn) => watch((values[at.join("/")] || {})[prop], fn),
        watchChildren: (at, fn) => watch(values[at.join("/")], fn)
    };
}

const GAME = {
    "Teams/TeamsList/1": { driver1ID: 7, driver2ID: 9, reserveDriverID: 10 },
    "Teams/TeamsList/2": { driver1ID: 8, driver2ID: 11, reserveDriverID: 0 },
    "Staff/7": { fullName: "Oliver Bearman", hasSuperLicense: true, retired: false },
    "Staff/8": { fullName: "Lando Norris" }, "Staff/9": { fullName: "Carl Nine", hasSuperLicense: false },
    "Staff/10": { fullName: "Rita Ten" }, "Staff/11": { fullName: "Eli Eleven" },
    "Parts/Types/4/Designs": ["31", "32", "33"],
    "Parts/Types/4/Designs/31": { name: "Front wing 1", designed: true, validThisSeason: 1 },
    "Parts/Types/4/Designs/32": { name: "Front wing 2", designed: false },
    "Parts/Types/4/Designs/33": { name: "Old wing", designed: true, validThisSeason: 0, validNextSeason: 0 },
    "Parts/Types/0/Designs": ["1"], "Parts/Types/0/Designs/1": { name: "Engine 1", designed: true }
};

function maker(extra) {
    const state = room([]);
    state.live.day = { date: "2027-03-08" };
    Object.assign(state.live, extra || {});
    return state;
}

function stage(state, data, extra) {
    const env = load();
    const mounts = [];
    const timers = [];
    const sent = [];
    const watches = [];
    let hear = null;
    let watcher = null;
    let reply = () => Promise.resolve({ ok: true, reason: null });
    const timer = (list, ms, fn) => { const t = { ms, fn, remove() { const i = list.indexOf(t); if (i >= 0) list.splice(i, 1); } }; list.push(t); return t; };
    const std = {
        screen: { view: "TeamManagement" }, h: env.h, every: (ms, fn) => timer(timers, ms, fn), after: (ms, fn) => timer(timers, ms, fn),
        ui: { mount(area, C, props) {
            const e = { area, C, props, update(p) { Object.assign(e.props, p); }, remove() { const i = mounts.indexOf(e); if (i >= 0) mounts.splice(i, 1); } };
            mounts.push(e);
            return e;
        } },
        game: { require: () => Promise.reject(new Error("not here")), data: data ? shelf(data, watches) : { get: (_c, _p, d) => d } }
    };
    Object.assign(std.game, extra && extra.game);
    if (extra) std.preact = extra.preact;
    const store = { get: () => state, watch(sel, fn) { watcher = () => fn(sel(state)); return () => { watcher = null; }; },
        on(_name, fn) { hear = fn; return () => { hear = null; }; } };
    const act = { topic(a) { sent.push(plain(a)); return reply(a); } };
    const expand = (node, out) => {
        if (node === null || node === undefined || typeof node === "boolean") return;
        if (typeof node !== "object") { out.text.push(String(node)); return; }
        if (typeof node.type === "function") { expand(node.type(Object.assign({}, node.props, { children: node.children })), out); return; }
        if (typeof node.props.ref === "function") node.props.ref(out.els[out.n] || (out.els[out.n] = {}));
        out.n++;
        if (node.props.label) out.buttons[node.props.label] = node.props.onClick;
        else if (node.props.onClick) {
            out.clicks.push(node.props.onClick);
            const title = node.children.filter((x) => typeof x === "string")[0];
            if (title) out.rows[title] = node.props.onClick;
        }
        node.children.forEach((c) => expand(c, out));
    };
    const draw = (area) => {
        const e = mounts.find((x) => x.area === area);
        if (!e) return null;
        const out = { text: [], buttons: {}, rows: {}, clicks: [], n: 0, els: e.els || (e.els = []) };
        expand(e.C(e.props), out);
        out.text = out.text.join(" | ");
        return out;
    };
    const undo = env.mod.mount(std, store, act);
    return { env, mounts, timers, sent, draw, undo, set(next) { state = next; if (watcher) watcher(); }, reply(fn) { reply = fn; }, watched: () => !!watcher || !!hear || watches.length > 0, watches, tell(n, old) { hear(n, { old: !!old }); } };
}

const settle = () => new Promise((r) => setTimeout(r, 0));

test("accepting asks first, waits for the room and only then says accepted", async () => {
    const s = stage(room([deal()]));
    assert.match(s.draw("hub.bottom-right").text, /Alex has an offer/);
    s.draw("hub.bottom-right").clicks[0]();
    assert.equal(s.draw("hub.bottom-right"), null);
    s.draw("hub").buttons.Accept();
    assert.equal(s.sent.length, 0);
    assert.match(s.draw("hub").text, /Accept this deal\?/);
    s.draw("hub").buttons.Confirm();
    assert.deepEqual(s.sent, [{ topic: "deals.accept", body: { id: 1 } }]);
    await settle();
    assert.match(s.draw("hub").text, /Sending your yes/);
    assert.doesNotMatch(s.draw("hub").text, /Accepted|Deal done/);
    s.set(room([deal({ status: "ready" })]));
    assert.match(s.draw("hub").text, /Accepted/);
    assert.ok(s.env.motion.played.includes("order-confirmed"));
    const before = s.env.motion.played.length;
    s.draw("hub");
    assert.equal(s.env.motion.played.length, before, "drawing again plays nothing");
    s.undo();
});

test("a refused answer says why and can be sent again", async () => {
    const s = stage(room([deal()]));
    s.reply(() => Promise.resolve({ ok: false, reason: "the deal is expired" }));
    s.env.mod.open(1);
    s.draw("hub").buttons.Decline();
    s.draw("hub").buttons.Confirm();
    await settle();
    assert.match(s.draw("hub").text, /the deal is expired/);
    assert.ok(s.draw("hub").buttons.Decline);
    s.undo();
});

test("a room that stays silent gives the buttons back", async () => {
    const s = stage(room([deal()]));
    s.env.mod.open(1);
    s.draw("hub").buttons.Accept();
    s.draw("hub").buttons.Confirm();
    await settle();
    s.timers.find((t) => t.ms === 15000).fn();
    assert.match(s.draw("hub").text, /hasn't confirmed it yet/);
    assert.ok(s.draw("hub").buttons.Accept);
    s.undo();
});

test("an offer that changes under an open question closes the question", () => {
    const s = stage(room([deal()]));
    s.env.mod.open(1);
    s.draw("hub").buttons.Accept();
    const old = s.draw("hub").buttons.Confirm;
    s.set(room([deal({ status: "expired" })]));
    old();
    assert.equal(s.sent.length, 0);
    assert.match(s.draw("hub").text, /Expired/);
    s.undo();
});

test("new terms go out as a counter with the whole set", async () => {
    const s = stage(room([deal()]));
    s.env.mod.open(1);
    s.draw("hub").buttons["Change the terms"]();
    assert.equal(s.draw("hub").buttons["Send these terms"], undefined);
    s.draw("hub").buttons.More();
    s.draw("hub").buttons["Send these terms"]();
    s.draw("hub").buttons.Confirm();
    assert.equal(s.sent[0].topic, "deals.counter");
    assert.deepEqual(s.sent[0].body.terms, { kind: "loan", staff: 7, weeks: 4, wage_share: 65, fee: 2000000 });
    await settle();
    s.set(room([deal({ by: "b", revision: 1 })]));
    assert.match(s.draw("hub").text, /Waiting for Alex/);
    assert.match(s.draw("hub").text, /days left/);
    s.undo();
});

test("the list has open and past deals, and a result shows on the hub once", () => {
    const s = stage(room([deal({ by: "b" }), deal({ id: 2, status: "expired" })]));
    s.env.mod.open();
    const text = s.draw("hub").text;
    assert.match(text, /1 open, 1 past/);
    s.draw("hub").buttons.Close();
    assert.match(s.draw("hub.bottom-right").text, /1 open/);
    s.set(room([deal({ by: "b", status: "applied" }), deal({ id: 2, status: "expired" })]));
    assert.match(s.draw("hub.bottom-right").text, /Deal done/);
    s.draw("hub.bottom-right").clicks[0]();
    s.draw("hub").buttons["All deals"]();
    s.draw("hub").buttons.Close();
    assert.match(s.draw("hub.bottom-right").text, /Make an offer/);
    s.undo();
});

test("without the room's book the topics alone bring an offer and its yes", async () => {
    const offer = { id: 1, topic: "deals.offer", at: 5, body: deal() };
    const s = stage(room(undefined, [offer]));
    s.env.mod.open(1);
    s.draw("hub").buttons.Accept();
    s.draw("hub").buttons.Confirm();
    await settle();
    s.draw("hub").buttons["All deals"]();
    s.draw("hub").buttons.Close();
    assert.doesNotMatch(s.draw("hub.bottom-right").text, /has an offer/, "an answer on its way is not asked for again");
    s.set(room(undefined, [offer, { id: 2, topic: "deals.agreed", at: 6, body: deal({ status: "ready" }) }]));
    assert.match(s.draw("hub.bottom-right").text, /Accepted/);
    s.undo();
});

test("a lost link stops every answer", () => {
    const state = room([deal()]);
    state.link = { state: "down" };
    const s = stage(state);
    s.env.mod.open(1);
    assert.equal(s.draw("hub").buttons.Accept, undefined);
    assert.match(s.draw("hub").text, /reconnecting/);
    s.undo();
});

test("leaving the room removes everything", async () => {
    const s = stage(room([deal()]));
    s.env.mod.open(1);
    s.draw("hub").buttons.Accept();
    s.draw("hub").buttons.Confirm();
    await settle();
    s.undo();
    s.undo();
    assert.equal(s.mounts.length, 0);
    assert.equal(s.timers.length, 0);
    assert.equal(s.watched(), false);
    assert.equal(s.env.kit.users, 0);
    assert.equal(s.env.mod.open(1), false);
});

test("the room's limits decide who can start an offer, with a reason", () => {
    const why = (change, deals) => { const s = maker(); change(s); return m.startProblem(s, deals || []); };
    assert.equal(why(() => { }), null);
    assert.match(why((s) => { s.live.members[1].spectator = true; }), /only watch/);
    assert.match(why((s) => { s.live.members[1].team = -1; }), /need a team/);
    assert.match(why((s) => { s.link = { state: "down" }; }), /reconnecting/);
    const five = [1, 2, 3, 4, 5].map((id) => deal({ id, by: "b" }));
    assert.match(why(() => { }, five), /already have 5/);
    assert.equal(why(() => { }, five.slice(1)), null);
    assert.equal(why(() => { }, five.map((d) => Object.assign({}, d, { by: "a" }))), null, "offers by the other side don't count");
    const members = [{ id: "b", name: "Sam", team: 2 }, { id: "c", name: "C", team: 3, connected: false }, { id: "d", name: "D", spectator: true, team: -1 }, { id: "e", name: "E", team: null }];
    assert.deepEqual(plain(m.partners(maker({ members })).map((p) => p.why)), ["Not in the room right now", "Only watches", "Has no team yet"]);
});

test("hires stay off until the room says they are on", () => {
    const hire = (s) => m.offerKinds(s).find((k) => k.kind === "hire").why;
    assert.match(hire(maker()), /off in this career/);
    assert.equal(hire(maker({ hire_on: true })), null);
    assert.deepEqual(plain(m.offerKinds(maker()).map((k) => k.kind)), ["loan", "reserve_loan", "swap", "hire"], "no design copy, no engine supply");
});

test("a design copy or engine supply that comes in says it isn't available yet and can only be declined", async () => {
    for (const [kind, terms] of [["design", { design: 12, fee: 5 }], ["engine_supply", { season: 2027, fee_per_race: 9 }], ["new_kind", {}]]) {
        const d = deal({ kind, terms });
        const v = look(d);
        assert.deepEqual(plain(v.can), { accept: false, decline: true, counter: false, withdraw: false }, kind);
        assert.equal(v.phase.line, "This kind of offer isn't available yet.");
        assert.deepEqual(plain(look(d, [], "a").can), { accept: false, decline: false, counter: false, withdraw: true });
        const s = stage(room([d]));
        s.env.mod.open(1);
        const page = s.draw("hub");
        assert.match(page.text, /This kind of offer isn't available yet/);
        assert.equal(page.buttons.Accept, undefined);
        assert.equal(page.buttons["Change the terms"], undefined);
        page.buttons.Decline();
        s.draw("hub").buttons.Confirm();
        await settle();
        assert.deepEqual(plain(s.sent.map((x) => x.topic)), ["deals.decline"]);
        s.undo();
    }
});

test("a design has to be finished and allowed", () => {
    assert.match(m.designProblem({ done: false }), /finished/);
    assert.match(m.designProblem({ done: true, now: 0, next: 0 }), /allowed/);
    assert.equal(m.designProblem({ done: true, now: 1, next: 0 }), null);
});

test("a driver who can't go says why, and what the game doesn't tell stops nothing", () => {
    const why = (kind, d, reserve, deals) => m.driverProblem(kind, Object.assign({ staff: 7, race: true }, d), { reserve }, deals || []);
    assert.equal(why("loan", {}, undefined), null);
    assert.match(why("loan", {}, false), /no reserve/);
    assert.equal(why("swap", {}, false), null);
    assert.match(why("reserve_loan", {}, true), /race driver/);
    assert.match(why("loan", { licence: false }, true), /licence/);
    assert.match(why("loan", { retired: true }, true), /retired/);
    assert.match(why("swap", {}, true, [deal({ status: "applied" })]), /on loan/);
    assert.equal(why("swap", {}, true, [deal({ status: "ended" })]), null);
});

test("the offer carries the fields the room reads", () => {
    const body = (make) => plain(m.offerBody(Object.assign({ who: "a" }, make, { terms: m.firstTerms(make, 2027) }), 5));
    assert.deepEqual(body({ kind: "loan", side: "get", staff: 7 }), { ref: 5, with: "a", kind: "loan", side: "get", terms: { staff: 7, weeks: 3, wage_share: 100, fee: 0 } });
    assert.deepEqual(body({ kind: "reserve_loan", side: "give", staff: 7 }).terms, { staff: 7, fee: 0 });
    assert.deepEqual(body({ kind: "swap", give: 8, get: 7 }).terms, { give: 8, get: 7, cash: 0 });
    assert.deepEqual(body({ kind: "design", design: 31 }).terms, { design: 31, fee: 1000000 });
    assert.deepEqual(body({ kind: "engine_supply" }).terms, { season: 2027, fee_per_race: 200000 });
    assert.deepEqual(body({ kind: "hire", staff: 7, salary: 5 }).terms, { staff: 7, salary: 5 });
    const draft = m.draftOf({ who: "a", kind: "swap", side: "give", terms: { give: 8, get: 7, cash: 0, effective_season: null } }, "b", 2027);
    const later = m.nudge(draft, draft.terms, "effective_season", 1);
    assert.equal(later.effective_season, 2028);
    assert.equal(m.nudge(draft, later, "effective_season", 1).effective_season, 2028);
    assert.equal(m.nudge(draft, later, "effective_season", -1).effective_season, null);
});

test("the room's refusal is read from its notice", () => {
    const n = (reason, extra) => m.refusal(Object.assign({ kind: "order_refused", text: "The host's game refused your deals.offer order: " + reason }, extra));
    assert.deepEqual(plain(n("you have 5 open deals; withdraw one first")), { topic: "deals.offer", text: "You already have 5 open offers. Take one back first." });
    assert.match(n("that manager isn't in the room").text, /isn't in the room any more/);
    assert.equal(n("something new").text, "Something new.");
    assert.equal(m.refusal({ kind: "order_refused", text: "The host's game refused your pit order: no" }), null);
    assert.equal(m.refusal({ kind: "deal", text: "x" }), null);
    assert.equal(n("x", { command: "pit", reason: "no" }), null);
    assert.equal(n("x", { command: "deals.accept", reason: "the deal is expired" }).topic, "deals.accept");
});

function toLook(s) {
    s.env.mod.open();
    s.draw("hub").buttons["Make an offer"]();
    s.draw("hub").rows.Alex();
    s.draw("hub").rows["Driver loan"]();
    s.draw("hub").rows["Oliver Bearman"]();
    s.draw("hub").buttons.More();
    s.draw("hub").buttons["Look it over"]();
}

test("an offer goes from player to terms to a last look, and is sent only when the room has it", async () => {
    const s = stage(maker(), GAME);
    s.draw("hub.bottom-right").clicks[0]();
    s.draw("hub").buttons["Make an offer"]();
    s.draw("hub").rows.Alex();
    assert.equal(s.draw("hub").rows["Driver hire"], undefined);
    s.draw("hub").rows["Driver loan"]();
    const what = s.draw("hub");
    assert.equal(what.rows["Carl Nine"], undefined);
    assert.equal(what.rows["Lando Norris"], undefined, "no reserve behind this race driver");
    assert.match(what.text, /no super licence/);
    what.rows["Oliver Bearman"]();
    s.draw("hub").buttons.More();
    s.draw("hub").buttons["Look it over"]();
    assert.match(s.draw("hub").text, /Not sent yet/);
    assert.equal(s.sent.length, 0);
    s.draw("hub").buttons["Send this offer"]();
    const body = s.sent[0].body;
    assert.equal(s.sent[0].topic, "deals.offer");
    assert.deepEqual([body.with, body.kind, body.side, body.terms.staff, body.terms.weeks], ["a", "loan", "get", 7, 3]);
    await settle();
    assert.match(s.draw("hub").text, /Sending your offer/);
    assert.doesNotMatch(s.draw("hub").text, /They have your offer/);
    assert.equal(s.draw("hub").buttons["Send this offer"], undefined);
    const got = deal({ id: 4, by: "b", terms: body.terms });
    const next = maker({ deals: [got] });
    next.topics = [{ id: 9, topic: "deals.offered", at: 1, body: Object.assign({ ref: body.ref }, got) }];
    s.set(next);
    assert.match(s.draw("hub").text, /Waiting for Alex/);
    assert.match(s.draw("hub").text, /They have your offer/);
    s.undo();
    assert.equal(s.watched(), false);
    assert.equal(s.timers.length, 0);
});

test("a refused offer keeps its terms and says why, also after the page was closed", async () => {
    const s = stage(maker(), GAME);
    const no = { id: 3, kind: "order_refused", text: "The host's game refused your deals.offer order: the room has too many open deals; answer some first" };
    toLook(s);
    s.draw("hub").buttons["Send this offer"]();
    await settle();
    s.tell(no, true);
    assert.match(s.draw("hub").text, /Sending your offer/, "an old notice is not the answer");
    s.tell(no);
    assert.match(s.draw("hub").text, /too many open deals/);
    assert.match(s.draw("hub").text, /Not sent yet/);
    s.draw("hub").buttons["Send this offer"]();
    s.draw("hub").buttons["All deals"]();
    assert.equal(s.draw("hub").buttons["Make an offer"], undefined, "one at a time");
    s.draw("hub").buttons.Close();
    s.tell(no);
    assert.match(s.draw("hub.bottom-right").text, /Offer to Alex.*Not sent/);
    s.draw("hub.bottom-right").clicks[0]();
    assert.match(s.draw("hub").text, /too many open deals/);
    assert.ok(s.draw("hub").buttons["Send this offer"]);
    s.undo();
});

test("a room that never answers an offer doesn't make it sent", async () => {
    const s = stage(maker(), GAME);
    toLook(s);
    s.draw("hub").buttons["Send this offer"]();
    await settle();
    s.timers.find((t) => t.ms === 15000).fn();
    assert.match(s.draw("hub").text, /hasn't confirmed it/);
    assert.ok(s.draw("hub").buttons["Send this offer"]);
    s.draw("hub").buttons["All deals"]();
    assert.ok(s.draw("hub").buttons["Make an offer"], "silence doesn't block the next offer");
    s.tell({ kind: "order_refused", text: "as before", command: "deals.offer", reason: "that manager isn't in the room" });
    assert.match(s.draw("hub").text, /isn't in the room any more/);
    s.draw("hub").buttons["Open the unsent offer"]();
    assert.match(s.draw("hub").text, /Not sent yet/);
    s.undo();
});

test("a player who leaves while the offer is made gets no offer", () => {
    const s = stage(maker(), GAME);
    toLook(s);
    const gone = maker();
    gone.live.members[0].connected = false;
    s.set(gone);
    s.draw("hub").buttons["Send this offer"]();
    assert.equal(s.sent.length, 0);
    assert.match(s.draw("hub").text, /Not in the room right now/);
    s.undo();
});

test("a swap takes one driver from each side, and designs and engines are no choice", () => {
    const s = stage(maker(), GAME);
    s.env.mod.open();
    s.draw("hub").buttons["Make an offer"]();
    s.draw("hub").rows.Alex();
    s.draw("hub").rows["Driver swap"]();
    assert.equal(s.draw("hub").buttons["Set the terms"], undefined);
    s.draw("hub").rows["Lando Norris"]();
    assert.equal(s.draw("hub").buttons["Set the terms"], undefined);
    s.draw("hub").rows["Oliver Bearman"]();
    s.draw("hub").buttons["Set the terms"]();
    s.draw("hub").buttons["Look it over"]();
    assert.match(s.draw("hub").text, /Lando Norris for Oliver Bearman/);
    s.draw("hub").buttons["Drop it"]();
    s.draw("hub").buttons["Make an offer"]();
    s.draw("hub").rows.Alex();
    assert.equal(s.draw("hub").rows["Design copy"], undefined);
    assert.equal(s.draw("hub").rows["Engine supply"], undefined);
    s.draw("hub").rows["Driver loan"]();
    const d = s.draw("hub");
    assert.ok(s.watches.length > 0);
    d.buttons.Back();
    s.draw("hub").buttons.Back();
    s.draw("hub").buttons.Back();
    s.draw("hub").buttons.Close();
    assert.equal(s.watches.length, 0, "closing lets go of the game's data");
    s.undo();
});

test("a refused yes says why at once", async () => {
    const s = stage(room([deal()]));
    s.env.mod.open(1);
    s.draw("hub").buttons.Accept();
    s.draw("hub").buttons.Confirm();
    await settle();
    s.tell({ kind: "order_refused", text: "The host's game refused your deals.accept order: the deal is expired" });
    assert.match(s.draw("hub").text, /The deal is expired/);
    assert.ok(s.draw("hub").buttons.Accept);
    s.undo();
});

function hubScreens() {
    const went = [];
    const heard = [];
    const Data = { screens: [], screensLUT: {} };
    const Nav = { onChange: { add(f) { heard.push(f); }, remove(f) { heard.splice(heard.indexOf(f), 1); }, dispatch(r) { went.push(r.screenID); heard.slice().forEach((f) => f(r)); } },
        get: () => 1, set(id) { if (id !== 1) Nav.onChange.dispatch({ screenID: id }); } };
    const known = { "project/utils/TeamManagementNavigation": Nav, "project/data/TeamManagementData": Data };
    return { went, heard, Data, Nav, extra: { game: { peek: (id) => known[id] || null }, preact: { Component: class { forceUpdate() { } } } } };
}

test("deals are a screen of the hub without a tab, and leaving gives everything back", () => {
    const g = hubScreens();
    const set = g.Nav.set;
    const s = stage(room([deal()]), null, g.extra);
    const entry = g.Data.screensLUT[9002];
    assert.equal(entry.isMenu, false);
    assert.equal(entry.parent, 0, "the game keeps Continue and the tabs on such a screen");
    s.env.mod.open(1);
    assert.equal(s.mounts.length, 0, "nothing lies over the hub");
    assert.deepEqual(g.went, [9002]);
    g.Nav.set(1);
    assert.deepEqual(g.went, [9002, 1], "the way back to the screen before works");
    s.env.mod.open(1);
    s.undo();
    assert.deepEqual(g.went, [9002, 1, 9002, 1]);
    assert.equal(g.Nav.set, set);
    assert.equal(g.heard.length, 0);
    assert.equal(g.Data.screens.length, 0);
    assert.equal(g.Data.screensLUT[9002], undefined);
});

test("an offer and its result are each told once with the game's toast", () => {
    const g = hubScreens();
    const s = stage(room([deal()]), null, g.extra);
    s.set(room([deal()]));
    assert.equal(s.env.kit.toasts.length, 1);
    assert.match(s.env.kit.toasts[0].join(" "), /Alex has an offer.*Driver loan/);
    s.set(room([deal({ status: "expired" })]));
    s.set(room([deal({ status: "expired" })]));
    assert.equal(s.env.kit.toasts.length, 2);
    assert.match(s.env.kit.toasts[1].join(" "), /Expired/);
    assert.equal(s.mounts.length, 0);
    s.undo();
});

// The game's own message box, as far as the page sees it. It stays until it is told that its closing has ended.
async function boxed(state) {
    const box = { props: null };
    const DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    const s = stage(state, null, { game: { require: (id) => id === DIALOG
        ? Promise.resolve({ DefaultDialogButtons: { ConfirmCancel: 1 }, ModalHorizontalDialogBox: (p) => { box.props = p; return null; } }) : Promise.reject(new Error("not here")) } });
    await settle();
    s.env.mod.open(1);
    s.look = () => { box.props = null; const page = s.draw("hub"); return { page, box: box.props }; };
    s.guards = () => s.timers.filter((t) => t.ms === 1000);
    return s;
}

test("the game's message box is taken out a second after the answer, whatever its animation says", async () => {
    for (const [press, sent] of [["onDefaultOK", 1], ["onDefaultCancel", 0]]) {
        const s = await boxed(room([deal()]));
        s.look().page.buttons.Accept();
        const open = s.look().box;
        assert.equal(open.showDialog, true);
        assert.equal(s.guards().length, 0, "an open question has no time limit");
        open[press]();
        open.onDefaultOK();
        open.onDefaultCancel();
        assert.equal(s.look().box.showDialog, false, "it closes with its own animation first");
        assert.equal(s.guards().length, 1);
        s.guards()[0].fn();
        assert.equal(s.look().box, null);
        assert.equal(s.sent.length, sent, press);
        s.undo();
    }
});

test("a box that closed by itself, or a new question, is left alone by the timer of the one before", async () => {
    const s = await boxed(room([deal()]));
    s.look().page.buttons.Accept();
    s.look().box.onDefaultCancel();
    s.look().box.onCloseAnimationFinished();
    assert.equal(s.look().box, null);
    const old = s.guards()[0];
    s.look().page.buttons.Decline();
    old.fn();
    const next = s.look().box;
    assert.deepEqual([next.showDialog, next.title, next.description], [true, "Decline this deal?", "The offer ends and nothing changes."]);
    s.set(room([deal({ status: "expired" })]));
    s.guards().slice(-1)[0].fn();
    assert.equal(s.look().box, null, "an offer that went away under the question takes it along");
    s.undo();
});

test("after a question that was cancelled the focus goes to the button that asked it", async () => {
    const s = await boxed(room([deal()]));
    const drawn = s.env.kit.Button;
    let first = [];
    s.env.kit.Button = (p) => { if (p.defaultFocus) first.push(p.label); return drawn(p); };
    const lead = () => { first = []; s.look(); return first; };
    assert.deepEqual(lead(), ["Accept"]);
    for (const label of ["Decline", "Accept"]) {
        s.look().page.buttons[label]();
        s.look().box.onDefaultCancel();
        s.look().box.onCloseAnimationFinished();
        assert.deepEqual(lead(), [label]);
    }
    s.look().page.buttons.Decline();
    s.look().box.onDefaultCancel();
    s.env.mod.open(1);
    assert.deepEqual(lead(), ["Accept"], "a deal opened anew starts at its first button");
    s.undo();
});
