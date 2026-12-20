var require = (function (theirs) {
    if (theirs && theirs.swofty)
        return theirs;
    var LIMIT_MS = 4000;
    var started = false;
    var own = {};
    var key;
    for (key in theirs)
        if (Object.prototype.hasOwnProperty.call(theirs, key))
            own[key] = theirs[key];
    var deps = own.deps ? [].concat(own.deps) : [];
    var then = typeof own.callback === 'function' ? own.callback : undefined;
    var withMain = !own.skipDataMain;
    function start() {
        if (started)
            return;
        started = true;
        var all = deps.slice();
        var scripts = document.getElementsByTagName('script');
        for (var i = scripts.length - 1; withMain && i >= 0; i--) {
            var main = scripts[i].getAttribute('data-main');
            if (main) {
                all.push(main.replace(/\.js$/, ''));
                break;
            }
        }
        if (all.length || then)
            window.require(all, then);
    }
    setTimeout(function () {
        if (!started && window.console)
            console.warn('[swofty] the view started before the registry was applied (' + LIMIT_MS + ' ms)');
        start();
    }, LIMIT_MS);
    var paths = {};
    for (key in own.paths)
        if (Object.prototype.hasOwnProperty.call(own.paths, key))
            paths[key] = own.paths[key];
    paths.swofty = '../swofty';
    delete own.deps;
    own.baseUrl = own.baseUrl || 'js/';
    own.paths = paths;
    own.skipDataMain = true;
    own.swofty = true;
    own.callback = function () {
        window.require(['swofty/core'], function (core) {
            try {
                Promise.resolve(core && core.early).then(start, start);
            }
            catch (e) {
                start();
            }
        }, function () {
            start();
        });
    };
    return own;
})(typeof require === 'object' && require ? require : typeof requirejs === 'object' && requirejs ? requirejs : undefined);
