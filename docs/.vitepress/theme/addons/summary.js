import { parse } from "../publish/markdown.js";

const flat = (blocks) => blocks.flatMap((b) => (b.type === "columns" ? b.columns.flatMap(flat) : [b]));

const plain = (block) =>
  (block.spans ?? []).map((s) => s.text).join("").replace(/\s+/gu, " ").trim().split(/ #{2,6} /u)[0];

function firstParagraph(text) {
  const blocks = flat(parse(text ?? "")).filter(plain);
  const block = blocks.find((b) => b.type === "p") ?? blocks[0];
  return block ? plain(block) : "";
}

function cut(text, limit) {
  const chars = Array.from(text);
  if (chars.length <= limit) return text;
  const head = chars.slice(0, limit + 1).join("");
  const space = head.lastIndexOf(" ");
  const kept = space >= limit / 2 ? head.slice(0, space) : chars.slice(0, limit).join("");
  return `${kept.replace(/[\s,;:.\-–—]+$/u, "")}…`;
}

// The one line an addon is introduced with: the first paragraph of its summary, else of its description, without
// Markdown, cut at a word.
export const shortSummary = (summary, description, limit = 200) =>
  cut(firstParagraph(summary) || firstParagraph(description), limit);
