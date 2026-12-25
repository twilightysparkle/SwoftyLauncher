import fs from "node:fs";
import vm from "node:vm";

const source = fs.readFileSync(new URL("../ui/swofty/addons/swofty.f1m-multiplayer/mp/words.js", import.meta.url), "utf8");

export const Words = (() => {
    let made = null;
    vm.runInNewContext(source, { define: (_deps, f) => { made = f(); } });
    return made;
})();
