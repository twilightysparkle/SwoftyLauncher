import fs from "node:fs";
import vm from "node:vm";

const source = fs.readFileSync(new URL("../ui/swofty/addons/swofty.f1m-multiplayer/mp/clock.js", import.meta.url), "utf8");

// mp/clock.js, with the page's own Date when it has one.
export function clockIn(globals = {}) {
    let clock = null;
    vm.runInNewContext(source, { define: (_d, f) => { clock = f(); }, ...globals });
    return clock;
}
