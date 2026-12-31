#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

#include <swofty/mixin.hpp>

#include "loader/data_folder.h"
#include "core/diagnostics/perf.hpp"
#include "core/runtime/storage_logic.hpp"
#include "core/runtime/write_behind.hpp"

#include <cstdio>
#include <unordered_map>

namespace {

namespace sl = runtime::storage_logic;
namespace wb = runtime::write_behind;
namespace wq = runtime::write_queue;

const char *const RESULTS[] = {"ok", "late", "unavailable", "invalid"};

struct Caller {
    std::string id, dll;
};

Caller caller(const void *from)
{
    Caller c;
    c.id = settings_addon(from, c.dll);
    return c;
}

constexpr uint32_t QUIET_AFTER = 3;
SRWLOCK seen_lock = SRWLOCK_INIT;
std::unordered_map<std::string, uint32_t> seen;

bool log_every_call()
{
    static const bool all = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_STORAGE_LOG", v, sizeof v);
        return n && n < sizeof v && !_stricmp(v, "all");
    }();
    return all;
}

int done(const Caller &c, const std::string &call, int r, const std::string &why = {})
{
    const char *id = c.id.empty() ? "no addon" : c.id.c_str();
    if (r == SWOFTY_ASSET_OK && !log_every_call()) {
        std::string key = std::string(id) + '\n' + call.substr(0, call.find(" ("));
        AcquireSRWLockExclusive(&seen_lock);
        uint32_t n = ++seen[key];
        ReleaseSRWLockExclusive(&seen_lock);
        if (n > QUIET_AFTER) {
            if (n == QUIET_AFTER + 1)
                swofty::log("[storage] api: %s (%s) %s -> ok; further successful calls like this are not logged "
                            "(failures still are; SWOFTY_STORAGE_LOG=all logs every call)",
                            id, c.dll.c_str(), call.c_str());
            return r;
        }
    }
    swofty::log("[storage] api: %s (%s) %s -> %s%s%s", id, c.dll.c_str(), call.c_str(), RESULTS[r], why.empty() ? "" : ": ",
                why.c_str());
    return r;
}

uint32_t probe(const Caller &c, const char *op)
{
    return perf::live() ? perf::probe(c.id.empty() ? c.dll : c.id, std::string("api storage ") + op) : 0;
}

std::string bytes(size_t n)
{
    char b[48];
    snprintf(b, sizeof b, " (%zu byte(s))", n);
    return b;
}

struct Root {
    std::wstring game, data;
};

SRWLOCK roots_lock = SRWLOCK_INIT;
std::unordered_map<std::string, Root> roots;

void make_dirs(const std::wstring &full, size_t from)
{
    for (size_t i = full.find_first_of(L"\\/", from); i != std::wstring::npos; i = full.find_first_of(L"\\/", i + 1))
        CreateDirectoryW(full.substr(0, i).c_str(), nullptr);
}

std::wstring data_folder()
{
    wchar_t buf[MAX_PATH * 2];
    DWORD n = swofty_data_folder(buf, MAX_PATH * 2);
    return std::wstring(buf, n);
}

std::string where(const std::string &id, const std::string &rel)
{
    return "swofty/addons/" + id + (rel.empty() ? "" : "/" + rel);
}

wq::Result failed(const std::wstring &path, const char *why)
{
    DWORD e = GetLastError();
    return {SWOFTY_ASSET_INVALID, why, wb::worth_retrying(path, e)};
}

void write_mark(const std::string &id, const std::wstring &path, const std::string &text)
{
    auto data = std::make_shared<const std::string>(text);
    wb::queue().submit(
        id, {{path, wq::Kind::replace, data, {}}},
        [path, data] { return runtime::write_file(path, *data) ? wq::Result{} : failed(path, "the file could not be written"); },
        wb::cannot_wait());
}

const Root &root_of(const std::string &id)
{
    std::string mark;
    AcquireSRWLockExclusive(&roots_lock);
    auto it = roots.find(id);
    if (it == roots.end()) {
        Root r;
        r.game = runtime::swofty_root() + L"addons\\" + runtime::wide(id) + L"\\";
        std::string shown = where(id, "") + "/";
        DWORD e = runtime::write_refusal(r.game);
        if (!e) {
            swofty::log("[storage] %s: files in %s", id.c_str(), shown.c_str());
        } else if (std::wstring folder = data_folder(); folder.empty()) {
            swofty::log("[storage] %s: the game can't create files in %s (error %lu) and LOCALAPPDATA is not set, so "
                        "writes fail",
                        id.c_str(), shown.c_str(), e);
        } else {
            r.data = sl::data_root(folder, runtime::wide(id));
            make_dirs(r.data, folder.size());
            char why[256];
            snprintf(why, sizeof why,
                     "The game can't create files in %s (error %lu), so the core keeps %s's files here this session.\r\n",
                     shown.c_str(), e, id.c_str());
            mark = why;
            swofty::log("[storage] %s: the game can't create files in %s (error %lu), so this session its files are in "
                        "%s, and a file not there is read from %s",
                        id.c_str(), shown.c_str(), e, runtime::narrow(r.data).c_str(), shown.c_str());
        }
        it = roots.emplace(id, std::move(r)).first;
    }
    const Root &r = it->second;
    ReleaseSRWLockExclusive(&roots_lock);
    if (!mark.empty())
        write_mark(id, r.data + runtime::wide(sl::MARK), mark);
    return r;
}

bool resolve(const Caller &c, const char *path, bool allow_root, const Root *&r, std::string &rel, std::string &why)
{
    if (c.id.empty())
        return why = "no addon in settings.json lists " + c.dll + ", so it has no folder", false;
    if (!sl::inside(path, allow_root, rel))
        return why = "'" + rel + "' is not a relative path inside swofty/addons/" + c.id + "/", false;
    r = &root_of(c.id);
    return true;
}

std::wstring game_at(const Root &r, const std::string &rel) { return sl::join(r.game, runtime::wide(rel)); }

std::wstring data_at(const Root &r, const std::string &rel) { return sl::join(r.data, runtime::wide(rel)); }

std::wstring write_at(const Root &r, const std::string &rel) { return r.data.empty() ? game_at(r, rel) : data_at(r, rel); }

size_t floor_of(const Root &r) { return (r.data.empty() ? r.game : r.data).size(); }

std::string missing(const Caller &c, const Root &r, const std::string &rel)
{
    if (r.data.empty())
        return where(c.id, rel) + " is missing";
    return rel + " is in neither " + runtime::narrow(r.data) + " nor " + where(c.id, "") + "/";
}

// The size of the part of a pending file that is on disk, and which file has it.
uint64_t on_disk(const wq::View &v, std::wstring &from)
{
    if (v.source.empty())
        return 0;
    uint64_t n = 0;
    if (!runtime::file_size(from = v.source, &n) && (v.fallback.empty() || !runtime::file_size(from = v.fallback, &n)))
        return 0;
    return v.limit ? std::min(n, *v.limit) : n;
}

bool size_of(const std::wstring &full, uint64_t &n)
{
    auto v = wb::queue().view(full);
    if (!v)
        return runtime::file_size(full, &n);
    if (v->gone)
        return false;
    std::wstring from;
    n = on_disk(*v, from) + v->tail_size();
    return true;
}

bool locate(const Root &r, const std::string &rel, std::wstring &full, uint64_t &n)
{
    if (!r.data.empty() && size_of(full = data_at(r, rel), n))
        return true;
    return size_of(full = game_at(r, rel), n);
}

std::string first_bytes(const std::wstring &full, size_t n)
{
    std::string out(n, '\0');
    HANDLE f = CreateFileW(full.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return {};
    size_t have = 0;
    for (DWORD got = 1; got && have < n; have += got)
        if (!ReadFile(f, out.data() + have, DWORD(std::min<size_t>(n - have, 1u << 30)), &got, nullptr))
            got = 0;
    CloseHandle(f);
    out.resize(have);
    return out;
}

std::string contents(const std::wstring &full, size_t n)
{
    for (int again = 3;; again--) {
        auto v = wb::queue().view(full);
        if (!v)
            return runtime::read_file(full, n);
        std::wstring from;
        uint64_t disk = on_disk(*v, from);
        std::string out = disk ? first_bytes(from, size_t(disk)) : std::string();
        for (auto &part : v->tail)
            out += *part;
        auto now = wb::queue().view(full);
        if (!again || (now && now->version == v->version))
            return out;
    }
}

// The result of a storage call that writes, once the queue has taken it.
int written(const Caller &c, const std::string &call, const wq::Outcome &o)
{
    if (o.state == wq::Outcome::full)
        return done(c, call, SWOFTY_ASSET_UNAVAILABLE, "too much is still waiting to be written");
    if (o.state == wq::Outcome::refused)
        return done(c, call, SWOFTY_ASSET_INVALID,
                    "an earlier write of this add-on was given up: this is refused until that file is written again or removed");
    return done(c, call, o.result.code, o.result.why);
}

bool listing(const std::wstring &dir, std::string &out)
{
    std::wstring folder = dir + (!dir.empty() && dir.back() == L'\\' ? L"" : L"\\");
    std::vector<wq::Child> pending = wb::queue().under(folder);
    std::vector<std::pair<std::wstring, bool>> names;
    WIN32_FIND_DATAW fd{};
    HANDLE h = FindFirstFileW((folder + L"*").c_str(), &fd);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            std::wstring n = fd.cFileName;
            if (n != L"." && n != L"..")
                names.emplace_back(n, (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0);
        } while (FindNextFileW(h, &fd));
        FindClose(h);
    }
    sl::with_pending(names, pending);
    for (auto &[n, is_folder] : names)
        out += runtime::narrow(n) + (is_folder ? "/\n" : "\n");
    return h != INVALID_HANDLE_VALUE || !names.empty();
}

bool gone(DWORD e) { return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND; }

int st_available() { return runtime::enabled("storage", nullptr) ? 1 : 0; }

int st_read(const char *path, void *buf, size_t cap, size_t *len)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "read"));
    std::string call = std::string("read ") + (path ? path : "(null)");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, path, false, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::wstring full;
    uint64_t n = 0;
    if (!locate(*r, rel, full, n))
        return done(c, call, SWOFTY_ASSET_INVALID, missing(c, *r, rel));
    if (len)
        *len = size_t(n);
    if (n > cap)
        return done(c, call, SWOFTY_ASSET_INVALID, "the file is larger than the buffer");
    if (n && !buf)
        return done(c, call, SWOFTY_ASSET_INVALID, "no buffer");
    std::string data = contents(full, size_t(n));
    if (data.size() != n)
        return done(c, call, SWOFTY_ASSET_INVALID, "the file could not be read");
    if (n)
        memcpy(buf, data.data(), size_t(n));
    return done(c, call + bytes(size_t(n)), SWOFTY_ASSET_OK);
}

int st_write(const char *path, const void *data, size_t len)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "write"));
    std::string call = std::string("write ") + (path ? path : "(null)") + bytes(len);
    if (len && !data)
        return done(c, call, SWOFTY_ASSET_INVALID, "no data");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, path, false, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::wstring full = write_at(*r, rel);
    auto body = std::make_shared<const std::string>(len ? std::string(static_cast<const char *>(data), len) : std::string());
    auto job = [full, body, floor = floor_of(*r)] {
        make_dirs(full, floor);
        return runtime::write_file(full, *body) ? wq::Result{} : failed(full, "the file could not be written");
    };
    return written(c, call, wb::queue().submit(c.id, {{full, wq::Kind::replace, body, {}}}, job, wb::cannot_wait()));
}

int st_append(const char *path, const void *data, size_t len)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "append"));
    std::string call = std::string("append ") + (path ? path : "(null)") + bytes(len);
    if (len && !data)
        return done(c, call, SWOFTY_ASSET_INVALID, "no data");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, path, false, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::wstring full = write_at(*r, rel), game = r->data.empty() ? std::wstring() : game_at(*r, rel);
    auto more = std::make_shared<const std::string>(len ? std::string(static_cast<const char *>(data), len) : std::string());
    std::string uncopied = where(c.id, rel) + " could not be copied to the launcher's data folder to append to it";
    auto job = [full, game, more, uncopied, floor = floor_of(*r)] {
        make_dirs(full, floor);
        uint64_t n = 0;
        if (!game.empty() && !runtime::file_size(full, &n) && runtime::file_size(game, &n)) {
            std::string body = runtime::read_file(game, size_t(n));
            if (body.size() != n || !runtime::write_file(full, body))
                return wq::Result{SWOFTY_ASSET_INVALID, uncopied, true};
        }
        return wb::append_to(full, *more) ? wq::Result{} : failed(full, "the write failed");
    };
    return written(c, call, wb::queue().submit(c.id, {{full, wq::Kind::append, more, game}}, job, wb::cannot_wait()));
}

int st_remove(const char *path)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "remove"));
    std::string call = std::string("remove ") + (path ? path : "(null)");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, path, false, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::wstring game = game_at(*r, rel), mine = r->data.empty() ? std::wstring() : data_at(*r, rel);
    std::string absent = missing(c, *r, rel);
    uint64_t n = 0;
    // While an earlier write of this add-on is stuck, the job can't answer, so what will be there does.
    if (wb::queue().stalled(c.id) && !wb::queue().lost(write_at(*r, rel)) && !locate(*r, rel, game, n))
        return done(c, call, SWOFTY_ASSET_INVALID, absent);
    game = game_at(*r, rel);
    std::string stays = where(c.id, rel) + " stays: the game can't remove files there";
    auto job = [game, mine, absent, stays] {
        bool removed = false;
        uint64_t size = 0;
        if (mine.empty() || runtime::file_size(game, &size)) {
            if (DeleteFileW(game.c_str())) {
                removed = true;
            } else if (DWORD e = GetLastError(); !gone(e)) {
                char code[32];
                snprintf(code, sizeof code, " (error %lu)", e);
                return wq::Result{SWOFTY_ASSET_INVALID,
                                  mine.empty() ? std::string("the file could not be removed") : stays + code,
                                  wb::worth_retrying(game, e)};
            }
        }
        if (!mine.empty()) {
            if (DeleteFileW(mine.c_str()))
                removed = true;
            else if (DWORD e = GetLastError(); !gone(e))
                return wq::Result{SWOFTY_ASSET_INVALID, "the file could not be removed", wb::worth_retrying(mine, e)};
        }
        return removed ? wq::Result{} : wq::Result{SWOFTY_ASSET_INVALID, absent, false, true};
    };
    std::vector<wq::Change> changes{{game, wq::Kind::remove, {}, {}}};
    if (!mine.empty())
        changes.push_back({mine, wq::Kind::remove, {}, {}});
    return written(c, call, wb::queue().submit(c.id, std::move(changes), job, wb::cannot_wait()));
}

int st_size(const char *path, uint64_t *out)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "size"));
    std::string call = std::string("size ") + (path ? path : "(null)");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, path, false, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::wstring full;
    uint64_t n = 0;
    if (!locate(*r, rel, full, n))
        return done(c, call, SWOFTY_ASSET_INVALID, missing(c, *r, rel));
    if (out)
        *out = n;
    return done(c, call, SWOFTY_ASSET_OK);
}

int st_list(const char *dir, char *buf, size_t cap, size_t *len)
{
    Caller c = caller(__builtin_return_address(0));
    perf::Scope p(probe(c, "list"));
    std::string call = std::string("list ") + (dir && *dir ? dir : ".");
    const Root *r = nullptr;
    std::string rel, why;
    if (!resolve(c, dir, true, r, rel, why))
        return done(c, call, SWOFTY_ASSET_INVALID, why);
    std::string out, theirs;
    if (r->data.empty()) {
        if (!listing(game_at(*r, rel), theirs))
            return done(c, call, SWOFTY_ASSET_INVALID, where(c.id, rel) + " is not a folder");
        out = sl::without_reserved(theirs);
    } else {
        bool mine = listing(data_at(*r, rel), out), game = listing(game_at(*r, rel), theirs);
        if (!mine && !game)
            return done(c, call, SWOFTY_ASSET_INVALID,
                        (rel.empty() ? "." : rel) + " is a folder in neither " + runtime::narrow(r->data) + " nor " +
                            where(c.id, "") + "/");
        out = sl::merge_listing(out, theirs);
    }
    if (len)
        *len = out.size();
    if (out.size() > cap)
        return done(c, call, SWOFTY_ASSET_INVALID, "the listing is larger than the buffer");
    if (!out.empty() && buf)
        memcpy(buf, out.data(), out.size());
    return done(c, call, SWOFTY_ASSET_OK);
}

const SwoftyStorage table = {st_available, st_read, st_write, st_append, st_remove, st_size, st_list};

}

namespace runtime {

const SwoftyStorage *storage_table() { return &table; }

std::wstring storage_file(const std::string &id, const std::string &path, uint64_t *size)
{
    std::string rel;
    if (id.empty() || !sl::inside(path.c_str(), false, rel))
        return {};
    const Root &r = root_of(id);
    if (!r.data.empty())
        wb::settle(data_at(r, rel));
    wb::settle(game_at(r, rel));
    std::wstring full = r.data.empty() ? std::wstring() : data_at(r, rel);
    uint64_t n = 0;
    if (full.empty() || !runtime::file_size(full, &n))
        if (!runtime::file_size(full = game_at(r, rel), &n))
            return {};
    if (size)
        *size = n;
    return full;
}

std::wstring storage_write_path(const std::string &id, const std::string &path)
{
    std::string rel;
    if (id.empty() || !sl::inside(path.c_str(), false, rel))
        return {};
    const Root &r = root_of(id);
    std::wstring full = write_at(r, rel);
    make_dirs(full, floor_of(r));
    return full;
}

}
