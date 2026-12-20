"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

function fixture() {
    let ready = true;
    let unreadable = false;
    let value = 12;
    let next = 0;
    let attempts = 0;
    const active = new Map();
    const ds = {
        getValue() {
            if (unreadable)
                throw new Error("context unavailable");
            return value;
        },
        getPropertyListener(context, prop, callback) {
            const id = next++;
            active.set(id, callback);
            return id;
        },
        getContextChildrenListener(context, callback) {
            attempts++;
            if (!ready)
                throw new Error("store not ready");
            const id = next++;
            active.set(id, callback);
            return id;
        },
        releaseListener(id) {
            assert.ok(active.delete(id), "listener released exactly once");
        },
    };
    class DataStoreHelper {
        constructor() { this.listeners = []; }
        addPropertyListener(context, prop, callback) {
            this.listeners.push({ id: ds.getPropertyListener(context, prop, callback), context, prop, callback });
        }
        getAllPropertiesNow() {
            for (const l of this.listeners)
                l.callback(ds.getValue(l.context, l.prop));
        }
        clear() {
            for (const l of this.listeners)
                ds.releaseListener(l.id);
            this.listeners = [];
        }
    }
    const data = {};
    new Function("define", fs.readFileSync(path.join(__dirname, "../core/lib/data.js"), "utf8"))(
        (_, factory) => factory(null, data, { core: { error() {} } })
    );
    data.attach(ds, { DataStoreHelper });
    return {
        data,
        active,
        attempts: () => attempts,
        ready(v) { ready = v; },
        unreadable(v) { unreadable = v; },
        value(v) { value = v; },
        emit(kind, contexts) {
            for (const callback of active.values())
                callback(kind, contexts);
        },
    };
}

test("a child subscription that fails before the store is ready is retried, and listener id 0 is kept", () => {
    const f = fixture();
    f.ready(false);
    for (let i = 0; i < 70; i++)
        assert.deepEqual(f.data.children(["RaceSim", "RaceStandings"]), []);
    f.ready(true);
    assert.deepEqual(f.data.children(["RaceSim", "RaceStandings"]), []);
    assert.equal(f.active.size, 1);
    f.emit("Complete", [["RaceSim", "RaceStandings", "217"]]);
    assert.deepEqual(f.data.children(["RaceSim", "RaceStandings"]), ["217"]);
    f.emit("Added", [["RaceSim", "RaceStandings", "83"]]);
    f.emit("Removed", [["RaceSim", "RaceStandings", "217"]]);
    assert.deepEqual(f.data.children(["RaceSim", "RaceStandings"]), ["83"]);
    assert.equal(f.attempts(), 71);
});

test("a watch whose first read fails releases its listener and polls", () => {
    const f = fixture();
    f.unreadable(true);
    const seen = [];
    const watch = f.data.watch(["RaceSim"], "currentLap", (v) => seen.push(v));
    assert.equal(f.active.size, 0);
    f.unreadable(false);
    f.value(13);
    f.data.poll();
    assert.equal(seen.at(-1), 13);
    watch.remove();
    watch.remove();
    f.value(14);
    f.data.poll();
    assert.equal(seen.at(-1), 13);
});

test("a healthy watch releases its listener once on removal", () => {
    const f = fixture();
    const seen = [];
    const watch = f.data.watch(["RaceSim"], "currentLap", (v) => seen.push(v));
    assert.deepEqual(seen, [12]);
    assert.equal(f.active.size, 1);
    watch.remove();
    watch.remove();
    assert.equal(f.active.size, 0);
});
