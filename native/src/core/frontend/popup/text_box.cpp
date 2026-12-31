#include "core/runtime/runtime.hpp"
#include "core/runtime/build.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <mutex>
#include <string>

#include "core/frontend/popup/message_system.hpp"
#include "core/frontend/popup/text_box_logic.hpp"
#include "core/frontend/ui_vm.hpp"
#include "core/frontend/view_state.hpp"
#include "core/hud/text_entry.hpp"

// swofty::ask_text: the game's own text entry box (message type text_entry_box) with an add-on's prompt. The launcher's
// UI build adds the message 'swofty_text_entry', whose box writes what was typed to OUTPUT. The core opens it, watches
// for the answer and hands the node's text to the add-on once, from the flow tick. What is typed is never logged.

namespace frontend::popup {
namespace {

constexpr const char *MESSAGE = "swofty_text_entry";
constexpr const char *OUTPUT = "ui_menu_data.swofty_text_entry";
constexpr const char *LIMIT = "ui_menu_data.swofty_text_max";

const runtime::Sig S_READ_NODE{"Vm_Link_RegistryNode", "56 57 53 48 81 EC A0 00 00 00 48 8B 1A 31 FF 48", 0x4179360};

struct Ask {
    text_box::Phase phase = text_box::Phase::idle;
    std::string title, message, initial, by;
    unsigned max = 0;
    SwoftyTextFn fn = nullptr;
    void *ctx = nullptr;
    uintptr_t serial = 0;
    bool answered = false, accepted = false;
    uint64_t gone_since = 0;
};

constinit std::mutex ask_lock;
constinit Ask ask;
constinit std::atomic<bool> busy{false};
// The game lists a message's handles by address, so the open box's handle stays here until it is over.
constinit Handle box{};
constinit uintptr_t read_node = 0;
// The game built no message for the box, so it has none by that name: nothing later in this run can change that.
constinit std::atomic<bool> no_message{false};

void on_answer(void *serial, void **answer)
{
    std::string response;
    uintptr_t str = 0;
    if (answer && swofty::mem::read(reinterpret_cast<uintptr_t>(answer), str) && str)
        swofty::mem::c_string(str + 9, response, 32);
    std::lock_guard<std::mutex> g(ask_lock);
    if (ask.phase != text_box::Phase::open || reinterpret_cast<uintptr_t>(serial) != ask.serial)
        return;
    ask.answered = true;
    ask.accepted = response == "ok";
}

bool open_box(void *system)
{
    int32_t max = int32_t(ask.max);
    if (!ui_vm_set_path(OUTPUT, 0, ask.initial.c_str()) || !ui_vm_set_path(LIMIT, 2, &max))
        return false;
    Callback cb{reinterpret_cast<void *>(&on_answer), reinterpret_cast<void *>(ask.serial)};
    if (!messages.open(system, box, MESSAGE, &cb)) {
        no_message = true;
        return false;
    }
    return messages.set(box, "title", ask.title) && messages.set(box, "message", ask.message);
}

void close_box()
{
    if (messages.a_close && MessageSystem::registered(&box))
        reinterpret_cast<Close_t *>(messages.a_close)(&box);
}

int refused(const std::string &by, const char *why)
{
    swofty::log("[popup] ask_text by %s refused: %s", by.c_str(), why);
    return 0;
}

int api_ask(const SwoftyTextRequest *r, SwoftyTextFn fn, void *ctx)
{
    std::string by = who(__builtin_return_address(0));
    if (!r || r->size < sizeof *r || !fn)
        return refused(by, "no request or no callback");
    if (!api_available() || !ui_vm_ready())
        return refused(by, "the game's messages or menu data did not resolve on this build");
    if (!view::flow_seen() || view::in_session())
        return refused(by, "only the menus and the lobby take text");
    if (!messages.system())
        return refused(by, "the game has no message system yet");
    if (no_message)
        return refused(by, "the game has no message for the box");
    std::lock_guard<std::mutex> g(ask_lock);
    if (ask.phase != text_box::Phase::idle)
        return refused(by, "another text box is waiting or open");
    if (!read_node && !(read_node = runtime::find(S_READ_NODE, "text box", "popup")))
        return refused(by, "the menu data cannot be read on this build");
    // The add-on's code has to be there when the answer comes, however late that is.
    HMODULE owner = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, reinterpret_cast<LPCWSTR>(fn),
                            &owner))
        return refused(by, "the callback is in no loaded module");
    unsigned max = text_box::limit(r->max_chars);
    ask = Ask{text_box::Phase::queued,
              text_box::clean(r->title ? r->title : "", text_box::MAX_PROMPT_CHARS),
              text_box::clean(r->message ? r->message : "", text_box::MAX_PROMPT_CHARS, true),
              text_box::clean(r->initial ? r->initial : "", max),
              by,
              max,
              fn,
              ctx,
              ask.serial + 1};
    busy = true;
    swofty::log("[popup] ask_text by %s queued, up to %u characters", by.c_str(), max);
    return 1;
}

const SwoftyTextEntry text_table = {1, api_ask};

}

void text_box_tick()
{
    if (!busy.load(std::memory_order_relaxed))
        return;
    void *system = messages.system();
    if (!system)
        return;
    std::string text;
    bool submitted = false;
    SwoftyTextFn fn = nullptr;
    void *ctx = nullptr;
    bool close = false;
    {
        std::unique_lock<std::mutex> g(ask_lock);
        uint64_t now = GetTickCount64();
        text_box::Seen seen{view::in_session(), runtime::game_in_front(),        ask.answered,
                            ask.accepted,       MessageSystem::registered(&box), now};
        text_box::Next step = text_box::next(ask.phase, seen, ask.gone_since);
        if (step == text_box::Next::open) {
            ask.phase = text_box::Phase::open;
            // The game may answer while the box is being built, so the lock is not held across the call. Only this
            // thread changes a request that is not idle, apart from on_answer.
            g.unlock();
            bool shown = open_box(system);
            g.lock();
            if (shown) {
                swofty::log("[popup] ask_text for %s: the box is open", ask.by.c_str());
                hud::text_entry::state.keep(now);
                return;
            }
            swofty::log("[popup] ask_text for %s: not shown (the game has no '%s' message, refused an attribute or "
                        "refused the menu data)",
                        ask.by.c_str(), MESSAGE);
            step = text_box::Next::cancel;
        }
        if (step == text_box::Next::wait) {
            if (ask.phase == text_box::Phase::open)
                hud::text_entry::state.keep(now);
            return;
        }
        if (step == text_box::Next::submit)
            submitted = ui_vm_read_string(OUTPUT, read_node, text);
        text = text_box::clean(text, ask.max);
        close = ask.phase == text_box::Phase::open;
        fn = ask.fn;
        ctx = ask.ctx;
        swofty::log("[popup] ask_text for %s: %s", ask.by.c_str(), submitted ? "answered" : "cancelled");
        ask.phase = text_box::Phase::idle;
        busy = false;
    }
    // Outside the lock: closing a message may run its callback. Only this thread uses box.
    if (close) {
        close_box();
        messages.release(box);
        hud::text_entry::state.end();
    }
    fn(submitted ? text.c_str() : nullptr, ctx);
}

}

extern "C" __declspec(dllexport) const SwoftyTextEntry *SwoftyCoreTextEntry(void) { return &frontend::popup::text_table; }
