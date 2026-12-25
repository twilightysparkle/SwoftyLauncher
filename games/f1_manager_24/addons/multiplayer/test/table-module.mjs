import fs from "node:fs";
import vm from "node:vm";

const source = fs.readFileSync(new URL("../ui/swofty/addons/swofty.f1m-multiplayer/mp/table.js", import.meta.url), "utf8");

// mp/table.js over a test's own mp/native.js.
export function tableModule(Native) {
    let made = null;
    vm.runInNewContext(source, { define: (_deps, f) => { made = f(Native); } });
    return made;
}
