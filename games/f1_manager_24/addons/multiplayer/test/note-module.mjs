import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const file = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp/note.js");

export const Note = (() => {
    let made = null;
    vm.runInNewContext(fs.readFileSync(file, "utf8"), { define: (_deps, f) => { made = f(); } });
    return made;
})();
