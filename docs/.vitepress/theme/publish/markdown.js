// A port of the Markdown subset the launcher renders (apps/launcher/src/news/markdown.rs in
// SwoftyLauncher): headings, paragraphs, lists, quotes, code, rules, pipe tables, `::: columns`
// blocks, and inline bold, italics, code and links. HTML and images are dropped, and only https:,
// mailto: and site-relative links are kept, so the preview shows what players see.

export const SITE = "https://f1.swofty.net";

export const MAX_COLUMNS = 32;

const SPACE = /\s/u;
const ALNUM = /[\p{L}\p{N}]/u;
const PUNCT = /[!-/:-@[-`{-~]/;

export function safeUrl(raw) {
  const url = raw.trim();
  if (!url || /[\s\u0000-\u001f\u007f-\u009f]/u.test(url)) return null;
  const lower = url.toLowerCase();
  if ((lower.startsWith("https://") && url.length > 8) || (lower.startsWith("mailto:") && url.length > 7)) {
    return url;
  }
  if (url.startsWith("/") && !url.startsWith("//")) {
    const found = url.search(/[#?]/);
    const at = found < 0 ? url.length : found;
    let path = url.slice(0, at);
    if (path.endsWith(".md")) path = path.slice(0, -3);
    return SITE + path + url.slice(at);
  }
  return null;
}

function heading(line) {
  let level = 0;
  while (line[level] === "#") level++;
  const rest = line.slice(level);
  if (level < 1 || level > 6 || !(rest === "" || rest.startsWith(" "))) return null;
  return { level, title: rest.trim().replace(/#+$/, "").trimEnd() };
}

function rule(line) {
  const marks = line.replace(/\s/gu, "");
  return marks.length >= 3 && ["-", "*", "_"].some((m) => [...marks].every((c) => c === m));
}

function listItem(line) {
  if ("-*+".includes(line[0] ?? "x") && line[1] === " ") return { number: null, rest: line.slice(1).trimStart() };
  let digits = 0;
  while (line[digits] >= "0" && line[digits] <= "9") digits++;
  const after = line.slice(digits);
  if (!(after.startsWith(".") || after.startsWith(")"))) return null;
  const rest = after.slice(1);
  if (digits === 0 || digits > 9 || !rest.startsWith(" ")) return null;
  return { number: Number.parseInt(line.slice(0, digits), 10), rest: rest.trimStart() };
}

function html(line) {
  return line.startsWith("<") && /^[A-Za-z/!]/.test(line.slice(1));
}

function fenceStart(line) {
  return line.startsWith("```") || line.startsWith("~~~");
}

function blockStart(line) {
  return (
    fenceStart(line) ||
    line.startsWith(":::") ||
    line.startsWith(">") ||
    html(line) ||
    heading(line) !== null ||
    rule(line) ||
    listItem(line) !== null
  );
}

function hasPipe(line) {
  for (let i = 0; i < line.length; i++) {
    if (line[i] === "\\") i++;
    else if (line[i] === "|") return true;
  }
  return false;
}

function cells(line) {
  let text = line.trim();
  if (text.startsWith("|")) text = text.slice(1);
  const out = [];
  let cell = "";
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "\\") {
      const next = text[i + 1];
      if (next === "|") {
        cell += "|";
        i++;
      } else if (next !== undefined) {
        cell += c + next;
        i++;
      } else {
        cell += c;
      }
    } else if (c === "|") {
      out.push(cell.trim());
      cell = "";
    } else {
      cell += c;
    }
  }
  if (cell.trim()) out.push(cell.trim());
  return out;
}

function delimiter(line) {
  if (!hasPipe(line)) return null;
  const list = cells(line);
  if (!list.length) return null;
  const align = [];
  for (const cell of list) {
    const left = cell.startsWith(":");
    let dashes = left ? cell.slice(1) : cell;
    const right = dashes.endsWith(":");
    if (right) dashes = dashes.slice(0, -1);
    if (!/^-+$/.test(dashes)) return null;
    align.push(left && right ? "center" : left ? "left" : right ? "right" : null);
  }
  return align;
}

function tableHead(line, next) {
  if (!hasPipe(line) || next === undefined) return null;
  const align = delimiter(next.trim());
  if (!align) return null;
  const head = cells(line);
  if (head.length !== align.length || head.length > MAX_COLUMNS) return null;
  return { type: "table", align, head: head.map((c) => inline(c)), rows: [] };
}

function tableRow(line, width) {
  const row = cells(line)
    .slice(0, width)
    .map((c) => inline(c));
  while (row.length < width) row.push([]);
  return row;
}

function looseRow(line) {
  const list = cells(line).filter((c) => c);
  return list.every((c) => /^[-:]*$/.test(c)) ? null : list.join(" · ");
}

function containerName(line) {
  const rest = line.replace(/^:+/, "").trim().replace(/^\{+/, "").replace(/^\.+/, "");
  return (rest.split(/[\s}]/u)[0] ?? "").replace(/[A-Z]/g, (c) => c.toLowerCase());
}

export function parse(text) {
  let lines = (text ?? "").split("\n").map((l) => l.replace(/\r$/, ""));
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  if (lines[0]?.trim() === "---") {
    const end = lines.findIndex((l, i) => i > 0 && l.trim() === "---");
    lines = end < 0 ? [] : lines.slice(end + 1);
  }
  const blocks = [];
  const stack = [];
  let pending = null;
  let fence = null;
  let table = null;
  let columns = null;
  let inColumn = false;
  const emit = (block) => {
    if (!columns) {
      blocks.push(block);
    } else if (inColumn && columns.length) {
      columns[columns.length - 1].push(block);
    } else {
      columns.push([block]);
      inColumn = true;
    }
  };
  const flush = () => {
    if (pending) {
      const done = pending;
      pending = null;
      if (done.type === "p") emit({ type: "p", spans: inline(done.text) });
      else if (done.type === "li")
        emit({ type: "li", depth: done.depth, number: done.number, spans: inline(done.text) });
      else emit({ type: "quote", spans: inline(done.text) });
    }
    if (table) {
      const done = table;
      table = null;
      emit(done);
    }
  };
  const append = (line) => {
    if (!pending) return false;
    pending.text += ` ${line}`;
    return true;
  };
  const closeColumns = () => {
    inColumn = false;
    const list = (columns ?? []).filter((c) => c.length);
    columns = null;
    if (list.length === 1) blocks.push(...list[0]);
    else if (list.length) blocks.push({ type: "columns", columns: list });
  };
  const container = (line) => {
    flush();
    const name = containerName(line);
    if (!name) {
      const top = stack.pop();
      if (top === "column") inColumn = false;
      else if (top === "columns") closeColumns();
    } else if (name === "columns" && !columns) {
      columns = [];
      inColumn = false;
      stack.push("columns");
    } else if (name === "column" && stack[stack.length - 1] === "columns") {
      columns.push([]);
      inColumn = true;
      stack.push("column");
    } else {
      stack.push("other");
    }
  };
  for (let index = 0; index < lines.length; index++) {
    const raw = lines[index];
    const line = raw.trim();
    if (fence) {
      if (line.startsWith(fence.marker)) {
        const code = fence.code;
        fence = null;
        emit({ type: "code", text: code });
      } else {
        fence.code += (fence.code ? "\n" : "") + raw.trimEnd();
      }
      continue;
    }
    if (table) {
      if (line && !blockStart(line)) {
        table.rows.push(tableRow(line, table.align.length));
        continue;
      }
      flush();
    }
    if (fenceStart(line)) {
      flush();
      fence = { marker: line.slice(0, 3), code: "" };
      continue;
    }
    if (line.startsWith(":::")) {
      container(line);
      continue;
    }
    if (!line || html(line)) {
      flush();
      continue;
    }
    const head = heading(line);
    const item = head ? null : listItem(line);
    if (head) {
      flush();
      emit({ type: "h", level: head.level, spans: inline(head.title) });
    } else if (rule(line)) {
      flush();
      emit({ type: "hr" });
    } else if (item) {
      flush();
      const indent = raw.length - raw.trimStart().length;
      pending = { type: "li", depth: Math.min(Math.floor(indent / 2), 3), number: item.number, text: item.rest };
    } else if (line.startsWith(">")) {
      const rest = line.slice(1).trim();
      if (pending?.type !== "quote") {
        flush();
        pending = { type: "quote", text: rest };
      } else {
        append(rest);
      }
    } else {
      const found = tableHead(line, lines[index + 1]);
      if (found) {
        flush();
        index++;
        table = found;
      } else if (line.startsWith("|")) {
        flush();
        const row = looseRow(line);
        if (row !== null) emit({ type: "p", spans: inline(row) });
      } else if (!append(line)) {
        pending = { type: "p", text: line };
      }
    }
  }
  flush();
  if (fence) emit({ type: "code", text: fence.code });
  if (columns) closeColumns();
  return blocks;
}

function push(out, text, style, code) {
  if (!text) return;
  const last = out[out.length - 1];
  if (
    last &&
    last.strong === style.strong &&
    last.emphasis === style.emphasis &&
    last.code === code &&
    last.link === style.link
  ) {
    last.text += text;
    return;
  }
  out.push({ text, strong: style.strong, emphasis: style.emphasis, code, link: style.link });
}

function closing(rest, marker) {
  let from = 0;
  for (;;) {
    const at = rest.indexOf(marker, from);
    if (at < 0) return null;
    const after = rest[at + marker.length];
    const before = at > 0 ? rest[at - 1] : undefined;
    const doubled = marker.length === 1 && (after === "*" || before === "*");
    const insideWord = marker.startsWith("_") && after !== undefined && ALNUM.test(after);
    if (at > 0 && !(before !== undefined && SPACE.test(before)) && !doubled && !insideWord) return at;
    from = at + marker.length;
  }
}

function bracketed(rest) {
  let depth = 0;
  let close = -1;
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === "[") depth++;
    else if (rest[i] === "]") depth--;
    if (depth === 0) {
      close = i;
      break;
    }
  }
  if (close < 0 || rest[close + 1] !== "(") return null;
  const after = rest.slice(close + 2);
  const end = after.indexOf(")");
  if (end < 0) return null;
  let target = after.slice(0, end).trim().split(/\s+/u)[0] ?? "";
  if (target.startsWith("<") && target.endsWith(">") && target.length >= 2) target = target.slice(1, -1);
  return { label: rest.slice(1, close), target, length: close + 2 + end + 1 };
}

function inlineInto(text, style, out) {
  let plain = "";
  let i = 0;
  const flushPlain = () => {
    push(out, plain, style, false);
    plain = "";
  };
  while (i < text.length) {
    const c = text[i];
    const rest = text.slice(i);
    const prev = i > 0 ? text[i - 1] : undefined;
    if (c === "\\" && rest.length > 1 && PUNCT.test(rest[1])) {
      plain += rest[1];
      i += 2;
      continue;
    }
    if (c === "`") {
      let ticks = 0;
      while (rest[ticks] === "`") ticks++;
      const fence = rest.slice(0, ticks);
      const end = rest.slice(ticks).indexOf(fence);
      if (end >= 0) {
        flushPlain();
        let code = rest.slice(ticks, ticks + end);
        if (code.startsWith(" ") && code.endsWith(" ") && code.length >= 2) code = code.slice(1, -1);
        push(out, code, style, true);
        i += 2 * ticks + end;
        continue;
      }
    }
    if ((c === "*" || c === "_") && (c === "*" || !(prev !== undefined && ALNUM.test(prev)))) {
      const marker = rest[1] === c ? rest.slice(0, 2) : rest.slice(0, 1);
      const inner = rest.slice(marker.length);
      if (!(inner && SPACE.test(inner[0]))) {
        const end = closing(inner, marker);
        if (end !== null) {
          flushPlain();
          const nested = { ...style };
          if (marker.length === 2) nested.strong = true;
          else nested.emphasis = true;
          inlineInto(inner.slice(0, end), nested, out);
          i += 2 * marker.length + end;
          continue;
        }
      }
    }
    if (c === "!" && rest.startsWith("![")) {
      const found = bracketed(rest.slice(1));
      if (found) {
        i += 1 + found.length;
        continue;
      }
    }
    if (c === "[") {
      const found = bracketed(rest);
      if (found) {
        flushPlain();
        inlineInto(found.label, { ...style, link: safeUrl(found.target) }, out);
        i += found.length;
        continue;
      }
    }
    if (c === "<") {
      const end = rest.indexOf(">");
      if (end >= 0) {
        const inside = rest.slice(1, end);
        const url = inside.startsWith("/") ? null : safeUrl(inside);
        if (url) {
          flushPlain();
          push(out, inside, { ...style, link: url }, false);
          i += end + 1;
          continue;
        }
        if (html(rest) && !inside.includes("<")) {
          i += end + 1;
          continue;
        }
      }
    }
    plain += c;
    i += 1;
  }
  push(out, plain, style, false);
}

export function inline(text) {
  const out = [];
  inlineInto(text, { strong: false, emphasis: false, link: null }, out);
  return out;
}
