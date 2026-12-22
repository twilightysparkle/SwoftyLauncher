// std.waiting: the line a guest reads while the room's career waits for a screen that stands still. The native core says
// so in career.load_waits once a wait has lasted for about a minute, and again when it is over.
define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const EVENT = "career.load_waits";
    const MESSAGE = "Stay on the career home screen; the host's career loads in a moment.";

    let line = null;

    function show(on) {
        if (on === !!line)
            return;
        if (!on) {
            line.remove();
            line = null;
            return;
        }
        line = document.createElement("div");
        line.className = "swofty-waiting";
        line.textContent = MESSAGE;
        document.body.appendChild(line);
        log.core.info("the host's career waits for the career home screen, and the player is told");
    }

    function install(native) {
        native.listen(EVENT, (data) => show(!!data && data.waiting === true));
        native.onConnection((c) => {
            if (c.state === "down" || c.state === "absent")
                show(false);
        });
    }

    exports.install = install;
    exports.MESSAGE = MESSAGE;
});
