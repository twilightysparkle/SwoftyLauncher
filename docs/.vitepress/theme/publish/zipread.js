const EOCD = 0x06054b50;
const EOCD64 = 0x06064b50;
const LOCATOR64 = 0x07064b50;
const CENTRAL = 0x02014b50;
const LOCAL = 0x04034b50;
const CENTRAL_MAX = 64 * 1024 * 1024;
const MANIFEST_MAX = 1024 * 1024;

async function view(file, start, end) {
  return new DataView(await file.slice(start, end).arrayBuffer());
}

function u64(dv, at) {
  const n = dv.getBigUint64(at, true);
  if (n > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error("the zip is damaged");
  return Number(n);
}

export async function listZip(file) {
  if (file.size < 22) throw new Error("not a zip file");
  const tail = await view(file, Math.max(0, file.size - 22 - 0xffff), file.size);
  let at = -1;
  for (let i = tail.byteLength - 22; i >= 0; i--) {
    if (tail.getUint32(i, true) === EOCD) {
      at = i;
      break;
    }
  }
  if (at < 0) throw new Error("not a zip file");
  let count = tail.getUint16(at + 10, true);
  let size = tail.getUint32(at + 12, true);
  let offset = tail.getUint32(at + 16, true);
  if (count === 0xffff || size === 0xffffffff || offset === 0xffffffff) {
    const locator = at - 20;
    if (locator < 0 || tail.getUint32(locator, true) !== LOCATOR64) throw new Error("the zip is damaged");
    const recordAt = u64(tail, locator + 8);
    const record = await view(file, recordAt, recordAt + 56);
    if (record.getUint32(0, true) !== EOCD64) throw new Error("the zip is damaged");
    count = u64(record, 32);
    size = u64(record, 40);
    offset = u64(record, 48);
  }
  if (size > CENTRAL_MAX || offset + size > file.size) throw new Error("the zip is damaged");
  const dir = await view(file, offset, offset + size);
  const utf8 = new TextDecoder();
  const entries = [];
  let p = 0;
  for (let n = 0; n < count; n++) {
    if (p + 46 > dir.byteLength || dir.getUint32(p, true) !== CENTRAL) {
      throw new Error("the zip's file list is damaged");
    }
    const flags = dir.getUint16(p + 8, true);
    const method = dir.getUint16(p + 10, true);
    let compressed = dir.getUint32(p + 20, true);
    let length = dir.getUint32(p + 24, true);
    const nameLength = dir.getUint16(p + 28, true);
    const extraLength = dir.getUint16(p + 30, true);
    const commentLength = dir.getUint16(p + 32, true);
    let local = dir.getUint32(p + 42, true);
    const name = utf8.decode(new Uint8Array(dir.buffer, dir.byteOffset + p + 46, nameLength));
    let e = p + 46 + nameLength;
    const end = e + extraLength;
    while (e + 4 <= end) {
      const id = dir.getUint16(e, true);
      const len = dir.getUint16(e + 2, true);
      if (id === 0x0001) {
        let q = e + 4;
        if (length === 0xffffffff) {
          length = u64(dir, q);
          q += 8;
        }
        if (compressed === 0xffffffff) {
          compressed = u64(dir, q);
          q += 8;
        }
        if (local === 0xffffffff) local = u64(dir, q);
      }
      e += 4 + len;
    }
    entries.push({ name, flags, method, compressed, length, local });
    p = end + commentLength;
  }
  return entries;
}

export async function readEntry(file, entry) {
  if (entry.flags & 1) throw new Error(`${entry.name} is encrypted`);
  const head = await view(file, entry.local, entry.local + 30);
  if (head.getUint32(0, true) !== LOCAL) throw new Error("the zip is damaged");
  const start = entry.local + 30 + head.getUint16(26, true) + head.getUint16(28, true);
  const data = file.slice(start, start + entry.compressed);
  if (entry.method === 0) return new Uint8Array(await data.arrayBuffer());
  if (entry.method === 8) {
    const stream = data.stream().pipeThrough(new DecompressionStream("deflate-raw"));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }
  throw new Error(`${entry.name} uses a compression this page can't read (method ${entry.method})`);
}

export function zipRoot(names, manifest) {
  if (names.includes(manifest)) return "";
  const tops = new Set(names.filter((n) => n.includes("/")).map((n) => n.split("/", 1)[0]));
  if (tops.size === 1) {
    const [top] = tops;
    if (names.includes(`${top}/${manifest}`)) return `${top}/`;
  }
  return null;
}

export function addonRoot(names) {
  return zipRoot(names, "swofty.json");
}

export async function readAddon(file) {
  const entries = (await listZip(file)).filter((e) => !e.name.endsWith("/"));
  const names = entries.map((e) => e.name);
  const root = addonRoot(names);
  if (root === null) return { names, manifest: "", level: zipRoot(names, "level.json") !== null };
  const entry = entries.find((e) => e.name === `${root}swofty.json`);
  if (entry.length > MANIFEST_MAX) throw new Error("swofty.json is larger than 1 MB");
  return { names, manifest: new TextDecoder().decode(await readEntry(file, entry)), level: false };
}
