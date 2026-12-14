var require = (function () {
    var LIMIT_MS = 4000;
    var started = false;
    function start() {
        if (started)
            return;
        started = true;
        var scripts = document.getElementsByTagName('script');
        for (var i = scripts.length - 1; i >= 0; i--) {
            var main = scripts[i].getAttribute('data-main');
            if (main) {
                window.require([main.replace(/\.js$/, '')]);
                return;
            }
        }
    }
    setTimeout(function () {
        if (!started && window.console)
            console.warn('[swofty] the view started before the registry was applied (' + LIMIT_MS + ' ms)');
        start();
    }, LIMIT_MS);
    return {
        baseUrl: 'js/',
        paths: { swofty: '../swofty' },
        skipDataMain: true,
        callback: function () {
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
        }
    };
})();
