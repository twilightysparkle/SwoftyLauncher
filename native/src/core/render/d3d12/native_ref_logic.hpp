#pragma once

// Streamline's slGetNativeInterface adds a reference to the interface it hands back, a plain one included, in every 2.x
// release, and its headers and guides say nothing about it. A reference kept on a swapchain keeps it on its window, and
// the game's next swapchain for that window is refused. A Streamline or a wrapper over it that adds none must lose none
// either, so only what the counts show was added is released.
namespace render::d3d12::native_ref {

template <class Object> unsigned long references(Object *o)
{
    o->AddRef();
    return o->Release();
}

struct Seen {
    int result = 0;
    void *native = nullptr;
    unsigned long before = 0, after = 0;
    unsigned long held = 0, left = 0;
    unsigned released = 0;
};

// Asks `get` for the native interface of `proxy`, hands it to `use` when `ok` takes the result, and releases what the
// asking added. The call is made twice: a reference counts as added only when each call raises the count by one, and
// when the interface is the proxy itself the first call has to raise it too.
template <class Object, class Get, class Ok, class Use> Seen with_native(Object *proxy, Get get, Ok ok, Use use)
{
    Seen s;
    s.before = references(proxy);
    s.result = get(static_cast<void *>(proxy), &s.native);
    const bool itself = s.native == static_cast<void *>(proxy);
    // A pointer that came with an error is only touched when it is the proxy.
    if (s.native && (ok(s.result) || itself)) {
        Object *native = static_cast<Object *>(s.native);
        s.held = references(native);
        void *again = nullptr;
        get(static_cast<void *>(proxy), &again);
        const bool added = again == s.native && references(native) == s.held + 1 && (!itself || s.held == s.before + 1);
        if (ok(s.result))
            use(s.native);
        if (added) {
            native->Release();
            s.left = native->Release();
            s.released = 2;
        } else {
            s.left = references(native);
        }
    }
    s.after = references(proxy);
    return s;
}

}
