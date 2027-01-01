"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load(lines) {
    const exports = {};
    const log = { core: { info: (line) => lines.push(line), debug() {}, warn() {}, error() {} } };
    const define = (deps, factory) => factory(null, exports, log, {});
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "lib", "continue.js"), "utf8"))(define);
    return exports;
}

function button() {
    class Button {
        constructor(props) {
            this.props = props;
            this.state = {};
        }
        render() {
            return "drawn";
        }
        performSelect() {
            return "selected";
        }
    }
    return Button;
}

const dashboard = { tutorialStepItems: [{ tutorialArea: "continueButton" }] };
const game = (Button, extra) => Object.assign({
    Button,
    names: { 3: "TeamManagementContinue", 15: "ToSponsorPackageSelection" },
    DS: { getValue: () => 46076 },
    navigation: { get: () => 1 },
    screens: { ScreenID: { 1: "Dashboard" } },
}, extra);

test("a line when the button changes and one for every press", () => {
    const lines = [];
    const Button = button();
    const log = load(lines);
    assert.strictEqual(log.watch(game(Button)), true);
    assert.strictEqual(log.watch(game(Button)), true);
    const b = new Button({ ...dashboard, advanceType: 15 });
    assert.strictEqual(b.render(b.props, b.state), "drawn");
    b.render(b.props, b.state);
    assert.deepStrictEqual(lines, ["Continue button: asks ToSponsorPackageSelection (15), enabled, screen Dashboard, day 46076"]);
    b.props = { ...b.props, disabled: true };
    b.render(b.props, b.state);
    assert.strictEqual(b.performSelect(), "selected");
    b.performSelect();
    const greyed = "asks ToSponsorPackageSelection (15), greyed, screen Dashboard, day 46076";
    assert.deepStrictEqual(lines.slice(1), ["Continue button: " + greyed, "Continue pressed: " + greyed, "Continue pressed: " + greyed]);
});

test("other buttons say nothing", () => {
    const lines = [];
    const Button = button();
    load(lines).watch(game(Button));
    const b = new Button({ advanceType: 3 });
    b.render(b.props, b.state);
    b.performSelect();
    assert.deepStrictEqual(lines, []);
});

test("a build without these names is left as it is", () => {
    const lines = [];
    const log = load(lines);
    assert.strictEqual(log.watch(game(undefined)), false);
    assert.strictEqual(log.watch(game(class {})), false);
    const Button = button();
    const render = Button.prototype.render;
    assert.strictEqual(log.watch(game(Button, { names: undefined })), false);
    assert.strictEqual(Button.prototype.render, render);
    assert.deepStrictEqual(lines, []);
});

test("what cannot be read is named unknown and the press still goes through", () => {
    const lines = [];
    const Button = button();
    load(lines).watch(game(Button, { DS: undefined, screens: undefined }));
    const b = new Button({ ...dashboard, advanceType: 99 });
    assert.strictEqual(b.performSelect(), "selected");
    assert.deepStrictEqual(lines, ["Continue pressed: asks unknown (99), enabled, screen unknown, day unknown"]);
});
