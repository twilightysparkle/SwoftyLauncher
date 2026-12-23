// std.waiting: the line a guest reads while the room's career waits for a screen that stands still. The native core says
// so in career.load_waits once a wait has lasted for about a minute, and again when it is over. A new day that goes in
// under the open page (`in_place`) waits only for the player to close what they have open, and says so at once.
define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const EVENT = "career.load_waits";
    const MESSAGE = "Stay on the career home screen; the host's career loads in a moment.";

    let line = null;

    function text(data) {
        if (!data.in_place)
            return MESSAGE;
        return "New day from " + (typeof data.from === "string" && data.from ? data.from : "the host") + ", close this to continue.";
    }

    function show(on, data) {
        if (on === !!line)
            return;
        if (!on) {
            line.remove();
            line = null;
            return;
        }
        line = document.createElement("div");
        line.className = "swofty-waiting";
        line.textContent = text(data);
        document.body.appendChild(line);
        log.core.info(data.in_place
            ? "the host's day waits for the open page, and the player is told"
            : "the host's career waits for the career home screen, and the player is told");
    }

    function install(native) {
        native.listen(EVENT, (data) => show(!!data && data.waiting === true, data));
        native.onConnection((c) => {
            if (c.state === "down" || c.state === "absent")
                show(false);
        });
    }

    exports.install = install;
    exports.MESSAGE = MESSAGE;
});
