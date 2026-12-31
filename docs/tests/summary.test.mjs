import assert from "node:assert/strict";
import { test } from "node:test";
import { shortSummary } from "../.vitepress/theme/addons/summary.js";

test("a long Markdown description used as the summary becomes its first paragraph", () => {
  const text =
    "**Experience F1 25 from inside the helmet.** A realistic helmet interior frames your view of the track, complete with driver-specific padding colours and visor tints. Dirt, oil and insects build up on your visor as you race.\n\n## From a clean visor to the final lap\n\nStart with a clear visor.";
  const short = shortSummary(text, text);
  assert.equal(
    short,
    "Experience F1 25 from inside the helmet. A realistic helmet interior frames your view of the track, complete with driver-specific padding colours and visor tints. Dirt, oil and insects build up on…",
  );
  assert.ok(short.length <= 201);
});

test("headings on the same line end the paragraph", () => {
  assert.equal(shortSummary("**Visor.** Clear it. ## From a clean visor **More**"), "Visor. Clear it.");
});

test("a single # in running text stays", () => {
  assert.equal(shortSummary("Livery for car # 16 and # 1."), "Livery for car # 16 and # 1.");
});

test("links, code and images leave only their words", () => {
  assert.equal(
    shortSummary("![logo](https://x.test/a.png) Made for the [VRC project](https://x.test/p) with `T`."),
    "Made for the VRC project with T.",
  );
});

test("a paragraph wins over a heading or a list before it", () => {
  assert.equal(shortSummary("## Title\n\n- one\n- two\n\nThe text."), "The text.");
});

test("a summary that is only a list gives its first item", () => {
  assert.equal(shortSummary("- **One** thing\n- another"), "One thing");
});

test("a summary that is only a heading gives the heading", () => {
  assert.equal(shortSummary("## Visor effects"), "Visor effects");
});

test("without a summary the description gives the line", () => {
  assert.equal(shortSummary("", "# Name\n\nWhat it does."), "What it does.");
  assert.equal(shortSummary(undefined, undefined), "");
  assert.equal(shortSummary("  \n", ""), "");
});

test("umlauts are kept and the cut is at a word", () => {
  assert.equal(shortSummary("Schöne Grüße über Straßen", "", 15), "Schöne Grüße…");
});

test("text without spaces is cut between characters, never inside one", () => {
  assert.equal(shortSummary("赛车头盔面罩效果", "", 4), "赛车头盔…");
  assert.equal(shortSummary("𠮷𠮷𠮷𠮷𠮷", "", 3), "𠮷𠮷𠮷…");
});
