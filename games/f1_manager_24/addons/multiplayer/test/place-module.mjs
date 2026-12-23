import fs from "node:fs";
import vm from "node:vm";

const source = fs.readFileSync(new URL("../ui/swofty/addons/swofty.f1m-multiplayer/mp/place.js", import.meta.url), "utf8");

// mp/place.js over a page's own globals.
export function placeIn(globals = {}) {
    let place = null;
    vm.runInNewContext(source, { define: (_d, f) => { place = f(); }, ...globals });
    return place;
}
