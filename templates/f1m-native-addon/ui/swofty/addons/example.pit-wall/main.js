define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    exports.load = function (std) {
        std.events.on("session:start", (session) => {
            std.native.call("plugin:example.pit-wall", "leader", {}).then((answer) => {
                if (answer.status !== "ok")
                    std.log.warn("no leader: " + answer.reason);
                else if (answer.result.car >= 0)
                    std.log.info(session.name + ": car " + answer.result.car + " leads");
            });
        });
    };
});
