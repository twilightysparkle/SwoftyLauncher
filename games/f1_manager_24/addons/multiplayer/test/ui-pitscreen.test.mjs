import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { focusable, nativeModule } from "./native-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const h = (type, props, ...kids) => ({ nodeName: type, attributes: props || {}, children: kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false) });
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));
const all = (node, fn, out = []) => {
    if (fn(node))
        out.push(node);
    (node.children || []).forEach((k) => typeof k === "object" && all(k, fn, out));
    return out;
};
const HARD = 0, MEDIUM = 1, SOFT = 2, INTER = 3;

// The host's car 4 is on set 3 with 71% left; set 1 was driven to 40% and set 2 is gone.
const TOLD = { car: 4, set: 3, left: 71, sets: [[0, HARD, 100, 0], [1, MEDIUM, 40, 0], [2, SOFT, 100, 1], [3, SOFT, 88, 0], [4, INTER, 100, 0]] };

function world(tyres, me = "a") {
    const w = { mods: {}, chosen: [], seen: [], watchers: [] };
    // What the game's own copy has: every set as new, and the car on set 1.
    w.own = [HARD, MEDIUM, SOFT, SOFT, INTER].map((type, index) => ({ index, type, wear: 1, state: 0, lifeTimeLaps: 20 + index, lapTime: 90 }));
    class Button { render() { return h("i", {}); } }
    class TyreGrid {
        render(props) {
            return h("div", { className: "TyreGrid_root" }, h("div", { className: "TyreGrid_tyres" }, w.own.map((t) => h(Button, {
                isCurrent: t.index === 1, isReturned: false, disabled: t.state !== 0, onSelect: () => props.onSelect(t.index, t.type, t.wear), onFocusChanged: () => props.onFocus(t), ...t,
            }))));
        }
    }
    class PitOptionsTyres { render(_p, state) { w.state = state; return h("div", {}); } }
    class TyreComparisonGrid {
        render(props) {
            const row = (side, ...kids) => h("div", { className: "TyreComparisonGrid_row " + side }, ...kids);
            const value = (v) => h("div", { className: "TyreComparisonGrid_rowValue" }, String(v));
            const label = (v) => h("div", { className: "TyreComparisonGrid_rowLabel" }, v);
            return h("div", {},
                h("div", { className: "TyreComparisonGrid_current" }, label("Current"), row("current", label("Compound"), props.currentTyre.wear * 100), row("current", label("Laps"), value(props.currentTyre.lifeTimeLaps)), row("current", label("Lap time"), value(props.currentTyre.lapTime))),
                h("div", { className: "TyreComparisonGrid_focused" }, row("", value(props.focusedTyre.wear * 100)), row("positive", value(props.focusedTyre.lifeTimeLaps)), row("negative", value("+0.1"))));
        }
    }
    class TyreCompoundInfoPanel { render(_p, state) { w.panel = state; return h("div", {}); } }
    const RW = "project/modules/raceWeekend/";
    w.mods[RW + "strategy/TyreGrid"] = { TyreGrid };
    w.mods[RW + "pitOptions/PitOptionsTyres"] = { PitOptionsTyres: focusable(PitOptionsTyres, h) };
    w.mods["project/components/TyreComparisonGrid"] = { TyreComparisonGrid };
    w.mods[RW + "strategy/TyreCompoundsInfoPanel"] = { TyreCompoundInfoPanel };
    class PitOptionsComponents { render() { return h("div", { className: "PitOptionsComponents_root" }); } }
    class PitDetails { render(props) { return h("div", { className: "PitDetails_root" }, props.pitHelper.hasTyreIssue ? "stopped" : "open"); } }
    w.mods[RW + "pitOptions/PitDetails"] = { PitDetails: focusable(PitDetails, h) };
    class CarSetupFuelQualifying { render() { return h("div", { className: "CarSetupFuel_content" }); } }
    w.mods[RW + "pitOptions/PitOptionsComponents"] = { PitOptionsComponents: focusable(PitOptionsComponents, h) };
    w.mods[RW + "strategy/CarSetupFuel"] = { CarSetupFuelQualifying };
    w.live = { me, members: [{ id: "h", host: true }, { id: "a" }], race: { in_session: true, tyres } };
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(mp, "pitscreen.js"), "utf8"), { define: (_d, f) => { made = f(nativeModule()); } });
    w.module = made;
    w.warned = [];
    const std = { h, screen: { view: "RaceWeekend" }, race: { session: w.session = { kind: "race" } }, log: { warn: (...a) => w.warned.push(a.join(" ")) }, game: { require: async (id) => w.mods[id], data: { get: ([, , , set], prop) => prop === "newTyreSetID" ? w.ordered : w.own[set] && w.own[set][prop] } } };
    const store = { get: () => ({ live: w.live }), watch: (_s, fn) => { w.watchers.push(fn); return () => { w.watchers = []; }; } };
    w.stop = made.mount(std, store);
    const draw = (C, props, state) => { const c = new C(); c.props = props; c.state = state || {}; return c.render(props, state || {}); };
    w.grid = (car = 4) => all(draw(TyreGrid, { carID: car, onSelect: (...a) => w.chosen.push(a), onFocus: (t) => w.seen.push(t) }), (n) => n.nodeName === Button).map((n) => n.attributes);
    w.options = (helper, state) => { draw(PitOptionsTyres, { pitHelper: helper }, state); return w.state; };
    w.compare = (currentTyre, focusedTyre) => draw(TyreComparisonGrid, { currentTyre, focusedTyre });
    w.overview = (state) => { draw(TyreCompoundInfoPanel, { carID: 4 }, state); return w.panel; };
    w.parts = (props) => [...draw(PitOptionsComponents, props).children].map((n) => n.children[0]);
    w.confirm = (pitHelper) => draw(PitDetails, { pitHelper }).children[0];
    w.fuel = (additionalLapsOfFuel) => [...draw(CarSetupFuelQualifying, {}, { additionalLapsOfFuel }).children].map((n) => n.children[0]);
    return w;
}
class Helper {
    constructor(values) { Object.assign(this, { carID: 4, _currentTyreID: 1, _selectedTyreID: 1, _selectedTyreLapLife: 1 }, values); }
    get selectedTyreID() { return this._selectedTyreID; }
    get requiredTyreLapLife() { return 3; }
    get hasTyreIssue() { return this._selectedTyreLapLife < this.requiredTyreLapLife; }
}
const looks = (b) => [b.index, Math.round(b.wear * 100), b.isCurrent, b.isReturned, b.disabled];

test("the list has the host's sets: the one on the car, what is left of each and the ones that are gone", async () => {
    const w = world([TOLD]);
    await settle();
    assert.deepEqual(w.grid().map(looks), [[0, 100, false, false, false], [1, 40, false, false, false], [2, 100, false, true, true], [3, 71, true, false, false], [4, 100, false, false, false]]);
    w.grid()[1].onSelect();
    assert.deepEqual(w.chosen, [[1, MEDIUM, 0.4]], "a choice carries what the host has left of it");
    w.grid()[1].onFocusChanged();
    assert.deepEqual([w.seen[0].index, w.seen[0].wear, w.seen[0].estimated], [1, 0.4, true]);
    assert.deepEqual(w.own.map((t) => t.wear), [1, 1, 1, 1, 1], "the game's own sets are left alone");
    assert.deepEqual(w.warned, []);
});

test("another car, the host, an older host and a session that is over keep the game's own list", async () => {
    const own = [[0, 100, false, false, false], [1, 100, true, false, false], [2, 100, false, false, false], [3, 100, false, false, false], [4, 100, false, false, false]];
    const w = world([TOLD]);
    await settle();
    assert.deepEqual(w.grid(5).map(looks), own);
    w.live.race.in_session = false;
    assert.deepEqual(w.grid().map(looks), own);
    w.live.race.in_session = true;
    w.live.me = "h";
    assert.deepEqual(w.grid().map(looks), own);
    w.live.me = "a";
    delete w.live.race.tyres;
    assert.deepEqual(w.grid().map(looks), own);
    w.live.race.tyres = [TOLD];
    assert.equal(w.grid()[3].isCurrent, true);
    w.stop();
    assert.deepEqual(w.grid().map(looks), own, "and so does the page without the room");
});

test("a host's core that only says the set on the car changes that one alone", async () => {
    const w = world([{ car: 4, set: 3, left: 71, sets: null }]);
    await settle();
    assert.deepEqual(w.grid().map(looks), [[0, 100, false, false, false], [1, 100, false, false, false], [2, 100, false, false, false], [3, 71, true, false, false], [4, 100, false, false, false]]);
    assert.equal(w.overview({ currentTyreCompound: MEDIUM, compoundsAvailable: [1, 2, 3, 4, 5] }).compoundsAvailable[0], 1);
});

test("a set of another compound than the page has is not mixed up with it", async () => {
    const w = world([{ ...TOLD, sets: [[0, HARD, 100, 0], [1, SOFT, 40, 0]] }]);
    await settle();
    assert.equal(w.grid()[1].wear, 1);
});

test("the pit screen counts a change from the set the host has on the car, and keeps what the player chose", async () => {
    const w = world([TOLD]);
    await settle();
    const helper = { carID: 4, _currentTyreID: 1, _selectedTyreID: 1, _selectedTyreType: MEDIUM };
    const shown = w.options(helper, { currentTyre: w.own[1], focusedTyre: w.own[1], nextTyre: w.own[0] });
    assert.deepEqual([helper._currentTyreID, helper._selectedTyreID, helper._selectedTyreType], [3, 3, SOFT]);
    assert.deepEqual([shown.currentTyre.index, shown.currentTyre.type, shown.currentTyre.wear], [3, SOFT, 0.71]);
    assert.equal(shown.focusedTyre, shown.currentTyre, "the comparison knows that nothing else is looked at");
    const chosen = { carID: 4, _currentTyreID: 1, _selectedTyreID: 4, _selectedTyreType: INTER };
    w.options(chosen, {});
    assert.deepEqual([chosen._currentTyreID, chosen._selectedTyreID, chosen._selectedTyreType], [3, 4, INTER]);
    assert.deepEqual(w.warned, []);
});

test("laps and lap times worked out for other tyres are not shown as the host's", async () => {
    const w = world([TOLD]);
    await settle();
    const values = (vnode) => all(vnode, (n) => String(n.attributes && n.attributes.className) === "TyreComparisonGrid_rowValue").map((n) => n.children[0]);
    const own = { index: 0, type: HARD, wear: 1, lifeTimeLaps: 20, lapTime: 90 };
    assert.deepEqual(values(w.compare(own, { ...own, index: 4 })), ["20", "90", "100", "20", "+0.1"]);
    const worn = { ...own, index: 1, wear: 0.4, estimated: true };
    assert.deepEqual(values(w.compare(own, worn)), ["20", "90", "40", "Not known", "Not known"]);
    assert.deepEqual(values(w.compare(worn, own)), ["Not known", "Not known", "100", "Not known", "Not known"]);
    assert.equal(all(w.compare(own, worn), (n) => /positive|negative/.test(n.attributes && n.attributes.className)).length, 0);
});

test("the overview counts the sets the car still has new", async () => {
    const w = world([TOLD]);
    await settle();
    const shown = w.overview({ currentTyreCompound: MEDIUM, currentTyreCondition: 1 });
    assert.deepEqual(plain([shown.compoundsAvailable, shown.compoundsTotal]), [[1, 0, 0, 1, 0], [1, 1, 2, 1, 0]]);
    assert.deepEqual([shown.currentTyreCompound, shown.currentTyreCondition], [SOFT, 0.71]);
});

test("Confirm is stopped for a worn set only where the host's laps of it are known", async () => {
    const w = world([TOLD]);
    await settle();
    const stopped = (set, wear, lifeTimeLaps) => {
        Object.assign(w.own[set], { wear, lifeTimeLaps });
        return w.confirm(new Helper({ _selectedTyreID: set, _currentTyreID: 3 }));
    };
    assert.equal(stopped(1, 0.4, 2), "stopped", "the same wear, so the same laps");
    assert.equal(stopped(1, 0.4, 3), "open", "the laps of the selected set count, not those read for another one");
    assert.equal(stopped(1, 0.05, 1), "open", "the host has more left of it");
    w.live.me = "h";
    assert.equal(stopped(1, 0.05, 1), "stopped", "outside a guest's page the game's own word stands");
    w.live.me = "a";
    w.live.race.tyres = undefined;
    assert.equal(stopped(1, 0.4, 1), "open", "a host that tells no sets");
    const helper = new Helper({ _selectedTyreID: 1 });
    w.options(helper, {});
    assert.equal(helper.hasTyreIssue, false, "and its tyre row is not red either");
    assert.deepEqual(w.warned, []);
});

test("a guest reads beside the parts that the host's game can't replace them, but not in a race", async () => {
    const w = world([TOLD]);
    await settle();
    assert.deepEqual(w.parts({ isExpanded: true }), []);
    w.session.kind = "qualifying";
    assert.deepEqual(w.parts({ isExpanded: true }), ["The host's game can't replace parts on your car yet. If there are spare ones, it fits them when the session ends."]);
    assert.deepEqual(w.parts({ isExpanded: false }), []);
    w.live.me = "h";
    assert.deepEqual(w.parts({ isExpanded: true }), []);
    assert.deepEqual(w.warned, []);
});

test("more than three laps of fuel on top of a qualifying run get a hint", async () => {
    const w = world([TOLD]);
    await settle();
    assert.deepEqual([w.fuel(0), w.fuel(3), w.fuel(undefined)], [[], [], []]);
    assert.deepEqual(w.fuel(4), ["This run takes fuel for 4 laps more than it needs. The weight makes the car slower."]);
    w.live.me = "h";
    assert.deepEqual(w.fuel(5), []);
});

test("a stop called for the set the guest's own game has on the car stays the choice", async () => {
    const w = world([TOLD]);
    await settle();
    const chosen = (pitStopState, ordered) => {
        w.ordered = ordered;
        const helper = new Helper({ playerCar: 1, pitStopState, _tyreConfigTime: 0, _replaceTyresTime: 2.4 });
        w.options(helper, {});
        return [helper._currentTyreID, helper._selectedTyreID, helper._tyreConfigTime];
    };
    assert.deepEqual(chosen(w.module.model.REQUESTED, 1), [3, 1, 2.4]);
    assert.deepEqual(chosen(w.module.model.REQUESTED, -1), [3, 3, 0]);
    assert.deepEqual(chosen(undefined, 1), [3, 3, 0]);
});
