#pragma once
#include "core/render/postfx/active_logic.hpp"
#include "core/render/postfx/file_checks_logic.hpp"
#include "core/runtime/files.hpp"
#include "core/runtime/off_thread.hpp"

#include <windows.h>

#include <memory>
#include <optional>
#include <string>

namespace render::postfx {

struct DiskFiles {
    bool exists(const std::wstring &path) const { return GetFileAttributesW(path.c_str()) != INVALID_FILE_ATTRIBUTES; }
    bool mtime(const std::wstring &path, uint64_t *ticks) const { return runtime::file_mtime(path, ticks); }
    std::string read(const std::wstring &path, size_t limit) const { return runtime::read_file(path, limit); }
    void remove(const std::wstring &path) const { DeleteFileW(path.c_str()); }
    bool parse(const std::string &text, ActiveSpec &out) const { return parse_active(text, out); }
};

// The pipeline's file checks and the thread that makes them. The setup reads the files once itself, before a hook is
// armed; from then on want(), called each frame, keeps the thread looking.
class FileWatch {
public:
    using Checks = FileChecks<DiskFiles, ActiveSpec>;

    void open(const std::wstring &root)
    {
        checks = std::make_shared<Checks>();
        checks->off_file = root + L"postfx.off";
        checks->config_file = root + L"shaders\\active.json";
        checks->request_file[REQ_ORDER] = root + L"postfx.order";
        checks->request_file[REQ_TRACE] = root + L"postfx.trace";
        checks->request_file[REQ_BURST] = root + L"postfx.burst";
        checks->request_file[REQ_LIVE_TRACE] = root + L"shaders\\live.trace";
        checks->look();
    }
    // A request only some runs listen for.
    void listen(Request r, const std::wstring &path) { checks->request_file[r] = path; }
    void start()
    {
        work.emplace([c = checks] { c->look(); }, EVERY_MS, KEEP_MS);
    }

    void want()
    {
        if (work)
            work->want();
    }
    bool off() const { return checks && checks->off(); }
    bool take(Request r, std::string &text) { return checks && checks->take(r, text); }
    bool take_config(ActiveSpec &next) { return checks && checks->take_config(next); }

private:
    static constexpr uint64_t EVERY_MS = 250, KEEP_MS = 5000;

    std::shared_ptr<Checks> checks;
    std::optional<runtime::OffThread> work;
};

}
