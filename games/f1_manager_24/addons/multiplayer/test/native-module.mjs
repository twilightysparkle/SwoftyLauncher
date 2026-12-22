import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const source = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp/native.js"), "utf8");

// The real mp/native.js, for the tests of the screens that wrap the game's components with it.
export function nativeModule(document) {
    let made = null;
    vm.runInNewContext(source, { define: (_deps, f) => { made = f(); }, Promise, document });
    return made;
}

// The game names a decorated class after the one it wraps; native.js finds the private class by that name.
export function focusable(Inner, h) {
    class Wrapped { render() { return h(Inner, {}); } }
    return Object.defineProperty(Wrapped, "name", { value: "Private (Focusable)" });
}
