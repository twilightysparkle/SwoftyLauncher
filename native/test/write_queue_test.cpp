// Host unit test for core/runtime/write_queue.hpp, the watchdog over the add-ons' writes. The disk here is a map that
// can be made to wait or to fail, so a stuck write, a failing one, a read after a write, the order of two files and an
// exit in the middle run without a game. native/test/run_tests.sh write_queue builds and runs it.
#include "core/runtime/write_queue.hpp"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <thread>
#include <vector>

namespace wq = runtime::write_queue;
using namespace std::chrono_literals;
using Clock = std::chrono::steady_clock;

static int failed;
static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

struct Disk {
    std::mutex lock;
    std::map<std::wstring, std::string> files;
    std::vector<std::string> log, done;
    std::set<std::wstring> stuck, broken;
    std::atomic<int> failures{0}, tries{0};

    void wait(const std::wstring &path)
    {
        for (;;) {
            {
                std::lock_guard<std::mutex> g(lock);
                if (!stuck.count(path))
                    return;
            }
            std::this_thread::sleep_for(2ms);
        }
    }

    void release()
    {
        std::lock_guard<std::mutex> g(lock);
        stuck.clear();
    }

    std::string at(const std::wstring &path)
    {
        std::lock_guard<std::mutex> g(lock);
        auto it = files.find(path);
        return it == files.end() ? "(none)" : it->second;
    }

    size_t said(const char *part)
    {
        std::lock_guard<std::mutex> g(lock);
        return size_t(std::count_if(log.begin(), log.end(), [&](const std::string &l) { return l.find(part) != l.npos; }));
    }
};

using D = std::shared_ptr<Disk>;

static std::unique_ptr<wq::Queue> queue_on(const D &d, wq::Limits limits)
{
    wq::Io io{[d](const std::wstring &p) -> std::optional<uint64_t> {
                  std::lock_guard<std::mutex> g(d->lock);
                  auto it = d->files.find(p);
                  if (it == d->files.end())
                      return std::nullopt;
                  return it->second.size();
              },
              [d](const std::wstring &p) -> uint64_t {
                  std::lock_guard<std::mutex> g(d->lock);
                  auto it = d->files.find(p);
                  return it == d->files.end() ? 0 : std::hash<std::string>{}(it->second) | 1;
              },
              [d](const std::string &line) {
                  std::lock_guard<std::mutex> g(d->lock);
                  d->log.push_back(line);
              }};
    return std::make_unique<wq::Queue>(std::move(io), limits);
}

static wq::Limits short_waits()
{
    wq::Limits l;
    l.wait_ms = 100;
    l.window_total_ms = 100000;
    l.retry_ms = {10, 10, 10};
    return l;
}

static wq::Outcome put(wq::Queue &q, const D &d, const std::wstring &path, const std::string &text,
                       wq::Kind kind = wq::Kind::replace, const std::string &owner = "addon",
                       std::shared_ptr<std::atomic<bool>> landed = {})
{
    auto data = std::make_shared<const std::string>(text);
    auto job = [d, path, data, kind, landed] {
        d->tries++;
        d->wait(path);
        std::lock_guard<std::mutex> g(d->lock);
        if (d->broken.count(path))
            return wq::Result{3, "file is locked", true};
        if (d->failures > 0) {
            d->failures--;
            return wq::Result{3, "disk says no", true};
        }
        // The disk took it; for a removal, also when there was nothing left to remove.
        if (landed)
            *landed = true;
        if (kind == wq::Kind::remove) {
            if (!d->files.erase(path))
                return wq::Result{3, "missing", false, true};
        } else if (kind == wq::Kind::append) {
            d->files[path] += *data;
        } else {
            d->files[path] = *data;
        }
        d->done.push_back(*data);
        return wq::Result{};
    };
    return q.submit(owner, {{path, kind, data, {}}}, job);
}

static std::string read(wq::Queue &q, const D &d, const std::wstring &path)
{
    auto v = q.view(path);
    if (!v)
        return d->at(path);
    if (v->gone)
        return "(none)";
    std::string out;
    if (!v->source.empty()) {
        out = d->at(v->source);
        if (out == "(none)")
            out.clear();
        if (v->limit)
            out.resize(std::min<size_t>(out.size(), size_t(*v->limit)));
    }
    for (auto &t : v->tail)
        out += *t;
    return out;
}

template <class F> static bool until(F f)
{
    for (int i = 0; i < 1500; i++) {
        if (f())
            return true;
        std::this_thread::sleep_for(2ms);
    }
    return false;
}

static uint64_t ms_since(Clock::time_point t)
{
    return uint64_t(std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now() - t).count());
}

static void normal_write()
{
    auto d = std::make_shared<Disk>();
    auto q = queue_on(d, short_waits());
    auto o = put(*q, d, L"a", "one");
    expect(o.state == wq::Outcome::finished && !o.result.code && d->at(L"a") == "one" && !q->view(L"a"),
           "a normal write is on disk when it returns");
    d->failures = 1;
    o = put(*q, d, L"a", "two");
    expect(o.state == wq::Outcome::finished && o.result.code == 3 && o.result.why == "disk says no",
           "a write that fails returns its error to the caller");
    std::this_thread::sleep_for(40ms);
    expect(d->tries == 2 && d->at(L"a") == "one" && !q->view(L"a"), "and nothing of it is kept or tried again");

    constexpr int ROUNDS = 2000;
    auto t = Clock::now();
    for (int i = 0; i < ROUNDS; i++)
        q->submit("addon", {}, [] { return wq::Result{}; }, true);
    double direct = std::chrono::duration<double, std::micro>(Clock::now() - t).count() / ROUNDS;
    t = Clock::now();
    for (int i = 0; i < ROUNDS; i++)
        q->submit("addon", {{L"n", wq::Kind::replace, std::make_shared<const std::string>("x"), {}}},
                  [] { return wq::Result{}; });
    double handed = std::chrono::duration<double, std::micro>(Clock::now() - t).count() / ROUNDS;
    std::printf("hand-over: %.1f us a write through a writer thread, %.1f us on the caller\n", handed, direct);
}

static void stuck_write()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a"};
    auto q = queue_on(d, short_waits());
    auto t = Clock::now();
    auto o = put(*q, d, L"a", "one");
    expect(o.state == wq::Outcome::pending && ms_since(t) >= 90 && ms_since(t) < 1000,
           "a stuck write holds its caller only so long");
    expect(read(*q, d, L"A") == "one" && read(*q, d, L"./a.") == "one", "and is read from memory, however the name is spelt");
    t = Clock::now();
    expect(put(*q, d, L"b", "later").state == wq::Outcome::pending && ms_since(t) < 50, "the add-on's next write does not wait");
    expect(d->said("is still not done after") == 1, "the stall is logged once");
    t = Clock::now();
    o = put(*q, d, L"o", "other", wq::Kind::replace, "another");
    expect(o.state == wq::Outcome::finished && d->at(L"o") == "other", "another add-on does not wait for it");
    t = Clock::now();
    expect(!q->settle(L"a", 50) && ms_since(t) >= 40, "a reader of the file itself waits a short while");
    t = Clock::now();
    expect(q->settle(L"o", 50) && ms_since(t) < 30, "and not at all for a file with nothing waiting");
    d->release();
    expect(q->settle(L"b", 1000) && d->at(L"a") == "one" && d->at(L"b") == "later", "all of it lands once the disk answers");
    expect(d->done == std::vector<std::string>{"other", "one", "later"}, "in the order given");
    expect(put(*q, d, L"c", "x").state == wq::Outcome::finished, "and writes are waited for again");
}

static void order_between_files()
{
    auto d = std::make_shared<Disk>();
    d->files[L"v1"] = "old";
    d->stuck = {L"v2"};
    wq::Limits l = short_waits();
    l.retry_ms = {60, 60, 60};
    auto q = queue_on(d, l);
    put(*q, d, L"v2", "new");
    put(*q, d, L"v1", "", wq::Kind::remove);
    expect(read(*q, d, L"v1") == "(none)" && d->at(L"v1") == "old", "a removal behind a stuck write waits for it");
    d->failures = 2;
    d->release();
    std::this_thread::sleep_for(30ms);
    expect(d->at(L"v1") == "old", "and while the write is failing it never overtakes it");
    expect(until([&] { return d->at(L"v1") == "(none)"; }) && d->at(L"v2") == "new", "once the write lands the removal follows");
    expect(d->said("failed (disk says no)") == 1, "the failure is logged once");
}

static void given_up_write()
{
    auto d = std::make_shared<Disk>();
    d->files[L"v1"] = "old";
    d->stuck = {L"v2"};
    d->broken = {L"v2"};
    auto q = queue_on(d, short_waits());
    put(*q, d, L"v2", "new");
    put(*q, d, L"v1", "", wq::Kind::remove);
    put(*q, d, L"other", "x");
    d->release();
    expect(until([&] { return d->at(L"other") == "x"; }), "a write that never works is given up and the later writes go on");
    expect(d->tries == 5 && d->said("gave up writing") == 1 && d->said("1 later removal(s) are not made") == 1,
           "after its last try, and said");
    expect(d->at(L"v1") == "old" && read(*q, d, L"v1") == "old", "the removal given after it is not made");
    auto o = put(*q, d, L"v1", "", wq::Kind::remove);
    expect(o.state == wq::Outcome::refused && d->at(L"v1") == "old", "nor is a later one");
    expect(put(*q, d, L"o", "y", wq::Kind::replace, "another").state == wq::Outcome::finished,
           "another add-on is untouched by it");
    {
        std::lock_guard<std::mutex> g(d->lock);
        d->broken.clear();
    }
    expect(put(*q, d, L"v2", "+", wq::Kind::append).state == wq::Outcome::refused, "nor is the lost file appended to");
    put(*q, d, L"v2", "again");
    o = put(*q, d, L"v1", "", wq::Kind::remove);
    expect(o.state == wq::Outcome::finished && d->at(L"v1") == "(none)", "until the file has been written");
}

static void newer_write_takes_over()
{
    auto d = std::make_shared<Disk>();
    d->files[L"v1"] = "old";
    d->stuck = {L"v2"};
    wq::Limits l = short_waits();
    l.retry_ms = {60000, 60000, 60000};
    auto q = queue_on(d, l);
    put(*q, d, L"v2", "first");
    put(*q, d, L"v1", "", wq::Kind::remove);
    d->failures = 1;
    d->release();
    expect(until([&] { return d->said("failed (disk says no)") == 1; }), "a write fails and waits to be tried again");
    put(*q, d, L"v2", "second");
    expect(until([&] { return d->at(L"v1") == "(none)"; }) && d->at(L"v2") == "second",
           "a newer write of the file takes its place, before what followed it");
    expect(d->done == std::vector<std::string>{"second", ""}, "and the failed one is never made");
}

static void lost_file_removed()
{
    auto d = std::make_shared<Disk>();
    d->files[L"v1"] = "old";
    d->files[L"v2"] = "older";
    d->broken = {L"v2"};
    d->stuck = {L"v2"};
    auto q = queue_on(d, short_waits());
    put(*q, d, L"v2", "new");
    d->release();
    expect(until([&] { return d->said("gave up writing") == 1; }) && read(*q, d, L"v2") == "older",
           "after a give-up the file reads as the old content on disk");
    {
        std::lock_guard<std::mutex> g(d->lock);
        d->broken.clear();
    }
    auto o = put(*q, d, L"v2", "", wq::Kind::remove);
    expect(o.state == wq::Outcome::finished && !o.result.code && d->at(L"v2") == "(none)", "the lost file can be removed");
    expect(put(*q, d, L"v1", "", wq::Kind::remove).state == wq::Outcome::finished && d->at(L"v1") == "(none)",
           "and then other removals are made again");
    expect(put(*q, d, L"v2", "x", wq::Kind::append).state == wq::Outcome::finished && d->at(L"v2") == "x", "and appends to it");
}

// Write A fails, then something on A, then a full write of A: it takes the failed one's place, and what was on A alone
// in between goes. by_run: the newer write is already waiting when the failure happens; else it comes while the failed
// one waits to be tried again.
static void newer_write_drops_between(wq::Kind between, bool by_run, bool other_file)
{
    auto d = std::make_shared<Disk>();
    d->files[L"a"] = "old";
    d->stuck = {L"a"};
    wq::Limits l = short_waits();
    l.retry_ms = {60000, 60000, 60000};
    auto q = queue_on(d, l);
    put(*q, d, L"a", "first");
    if (!by_run) {
        d->failures = 1;
        d->release();
        expect(until([&] { return d->said("failed (disk says no)") == 1; }), "the write of A fails and waits");
    }
    // Another file's write on either side, so what is on A is not simply the end of the stream.
    if (other_file)
        put(*q, d, L"b", "b");
    put(*q, d, L"a", between == wq::Kind::append ? "x" : "", between);
    if (other_file)
        put(*q, d, L"c", "c");
    put(*q, d, L"a", "new");
    if (by_run) {
        d->failures = 1;
        d->release();
    }
    until([&] { return !q->view(L"a") && !q->view(L"b") && !q->view(L"c"); });
    expect(d->at(L"a") == "new" && read(*q, d, L"a") == "new", between == wq::Kind::append
                                                                   ? "an append between them is not added to the newer write"
                                                                   : "a removal between them does not delete the newer write");
    expect(!other_file || (d->at(L"b") == "b" && d->at(L"c") == "c"), "and the other files are written");
}

// In data mode a removal is of two copies, the game folder's (g) and the data folder's (a), where writes go. Between two
// writes of a it goes whole, so the game folder's copy stays, under the newer write: a plain write in data mode leaves it
// there too.
static void newer_write_drops_two_copy_removal(bool by_run)
{
    auto d = std::make_shared<Disk>();
    d->files[L"a"] = "old";
    d->files[L"g"] = "shipped";
    d->stuck = {L"a"};
    wq::Limits l = short_waits();
    l.retry_ms = {60000, 60000, 60000};
    auto q = queue_on(d, l);
    put(*q, d, L"a", "first");
    if (!by_run) {
        d->failures = 1;
        d->release();
        expect(until([&] { return d->said("failed (disk says no)") == 1; }), "the write of A fails and waits");
    }
    auto removed = q->submit("addon", {{L"g", wq::Kind::remove, {}, {}}, {L"a", wq::Kind::remove, {}, {}}}, [d] {
        std::lock_guard<std::mutex> g(d->lock);
        d->files.erase(L"g");
        d->files.erase(L"a");
        return wq::Result{};
    });
    put(*q, d, L"a", "new");
    if (by_run) {
        d->failures = 1;
        d->release();
    }
    until([&] { return !q->view(L"a") && !q->view(L"g"); });
    expect(removed.state == wq::Outcome::pending && d->at(L"a") == "new" && read(*q, d, L"a") == "new" &&
               d->at(L"g") == "shipped",
           "a removal of both copies between two writes of one of them goes whole");
}

enum class While { stuck, waiting, failing_once, failed_and_waiting, gives_up, given_up };

static std::optional<std::string> applied(std::optional<std::string> file, wq::Kind kind, const std::string &text)
{
    if (kind == wq::Kind::remove)
        return std::nullopt;
    if (kind == wq::Kind::replace)
        return text;
    return file.value_or("") + text;
}

// Every pair of write, append and removal of one file, the first one failing, waiting, given up or stalled, against
// running them in order. When that is not what comes out, an error was reported and the file is as it was, which only an
// append, or a second operation the disk never took (refused or given up), may leave. A removal the disk would take is
// made.
static void every_pair()
{
    const wq::Kind kinds[] = {wq::Kind::replace, wq::Kind::append, wq::Kind::remove};
    const char *names[] = {"write", "append", "remove"};
    const char *states[] = {"stalled", "waiting", "failing once", "failed and waiting", "giving up", "given up"};
    int wrong = 0, run = 0;
    for (int state = 0; state < 6; state++)
        for (int first = 0; first < 3; first++)
            for (int second = 0; second < 3; second++)
                for (bool there : {false, true}) {
                    While when = While(state);
                    auto d = std::make_shared<Disk>();
                    std::optional<std::string> before;
                    if (there)
                        d->files[L"f"] = *(before = "old");
                    wq::Limits l = short_waits();
                    l.wait_ms = 20;
                    l.min_wait_ms = 5;
                    auto q = queue_on(d, l);
                    auto one = [&] { return put(*q, d, L"f", first == 2 ? "" : "1", kinds[first]); };
                    auto landed = std::make_shared<std::atomic<bool>>(false);
                    auto two = [&] { return put(*q, d, L"f", second == 2 ? "" : "2", kinds[second], "addon", landed); };
                    auto lock = [&](auto change) {
                        std::lock_guard<std::mutex> g(d->lock);
                        change();
                    };
                    auto drained = [&] { return until([&] { return !q->view(L"f") && !q->view(L"x"); }); };
                    lock([&] { d->stuck = {when == While::waiting ? L"x" : L"f"}; });
                    if (when == While::waiting)
                        put(*q, d, L"x", "x");
                    if (when == While::gives_up || when == While::given_up)
                        lock([&] { d->broken = {L"f"}; });
                    one();
                    wq::Outcome o{wq::Outcome::pending, {}};
                    if (when == While::failing_once) {
                        d->failures = 1;
                        o = two();
                        d->release();
                    } else if (when == While::failed_and_waiting) {
                        d->failures = 1;
                        d->release();
                        until([&] { return d->tries >= 1 && d->failures == 0; });
                        o = two();
                    } else if (when == While::given_up) {
                        d->release();
                        drained();
                        lock([&] { d->broken.clear(); });
                        o = two();
                    } else {
                        o = two();
                        d->release();
                    }
                    bool ended = drained();
                    auto in_order = applied(applied(before, kinds[first], "1"), kinds[second], "2");
                    std::optional<std::string> got;
                    if (std::string at = d->at(L"f"); at != "(none)")
                        got = at;
                    // A removal of a file that is not there is an error the caller gets either way.
                    bool reported = o.state == wq::Outcome::refused || d->said("gave up") > 0;
                    bool may_stay = kinds[second] == wq::Kind::append || !*landed;
                    if (kinds[second] == wq::Kind::remove && when != While::gives_up)
                        may_stay = false;
                    bool fine = ended && (got == in_order || (reported && may_stay && got == before));
                    // The disk works again by then: a full write given after the give-up lands.
                    if (when == While::given_up && kinds[second] == wq::Kind::replace)
                        fine = fine && got == in_order;
                    run++;
                    if (!fine) {
                        wrong++;
                        std::printf("FAIL: %s then %s, the first %s, file %s: got %s\n", names[first], names[second],
                                    states[state], there ? "there" : "missing", got ? got->c_str() : "(none)");
                    }
                }
    std::printf("%d pairs\n", run);
    expect(!wrong, "every pair ends as in order, or is reported without mixing the two up");
}

// Three operations on one file while the disk still works in the end: exactly what running them in order gives.
static void every_three()
{
    const wq::Kind kinds[] = {wq::Kind::replace, wq::Kind::append, wq::Kind::remove};
    const char *names[] = {"write", "append", "remove"};
    const While states[] = {While::stuck, While::waiting, While::failing_once, While::failed_and_waiting};
    const char *said[] = {"stalled", "waiting", "failing once", "failed and waiting"};
    int wrong = 0, run = 0;
    for (int state = 0; state < 4; state++)
        for (int n = 0; n < 27; n++)
            for (bool there : {false, true}) {
                While when = states[state];
                const int op[] = {n / 9, n / 3 % 3, n % 3};
                auto d = std::make_shared<Disk>();
                std::optional<std::string> before;
                if (there)
                    d->files[L"f"] = *(before = "old");
                wq::Limits l = short_waits();
                l.wait_ms = 20;
                l.min_wait_ms = 5;
                l.retry_ms = {50, 50, 50};
                auto q = queue_on(d, l);
                auto in_order = before;
                auto next = [&](int i) {
                    const std::string text = op[i] == 2 ? "" : std::to_string(i + 1);
                    in_order = applied(in_order, kinds[op[i]], text);
                    put(*q, d, L"f", text, kinds[op[i]]);
                };
                {
                    std::lock_guard<std::mutex> g(d->lock);
                    d->stuck = {when == While::waiting ? L"x" : L"f"};
                }
                if (when == While::waiting)
                    put(*q, d, L"x", "x");
                next(0);
                if (when == While::failing_once)
                    d->failures = 1;
                if (when == While::failed_and_waiting) {
                    d->failures = 1;
                    d->release();
                    until([&] { return d->tries >= 1 && d->failures == 0; });
                }
                next(1);
                next(2);
                d->release();
                bool ended = until([&] { return !q->view(L"f") && !q->view(L"x"); });
                std::optional<std::string> got;
                if (std::string at = d->at(L"f"); at != "(none)")
                    got = at;
                run++;
                if (!ended || got != in_order) {
                    wrong++;
                    std::printf("FAIL: %s, %s, %s, the first %s, file %s: got %s\n", names[op[0]], names[op[1]], names[op[2]],
                                said[state], there ? "there" : "missing", got ? got->c_str() : "(none)");
                }
            }
    std::printf("%d triples\n", run);
    expect(!wrong, "every three operations end as in order");
}

static void allowance_used_up()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a"};
    wq::Limits l = short_waits();
    l.window_total_ms = 100;
    auto q = queue_on(d, l);
    put(*q, d, L"a", "1", wq::Kind::replace, "one");
    d->failures = 1;
    auto o = put(*q, d, L"b", "1", wq::Kind::replace, "two");
    expect(o.state == wq::Outcome::finished && o.result.code == 3,
           "with no wait left, a write that ends at once still returns its own result");
    q->submit("three", {{L"c", wq::Kind::replace, std::make_shared<const std::string>("x"), {}}}, [] {
        std::this_thread::sleep_for(60ms);
        return wq::Result{};
    });
    std::this_thread::sleep_for(100ms);
    expect(!q->stalled("three") && d->said("three: a write") == 0, "a short wait running out is not a stall");
    d->release();
    until([&] { return d->at(L"a") == "1"; });
}

static void three_stuck_add_ons()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a", L"b", L"c"};
    auto q = queue_on(d, short_waits());
    put(*q, d, L"a", "1", wq::Kind::replace, "one");
    put(*q, d, L"b", "1", wq::Kind::replace, "two");
    put(*q, d, L"c", "1", wq::Kind::replace, "three");
    expect(put(*q, d, L"o", "y", wq::Kind::replace, "another").state == wq::Outcome::finished,
           "three stuck add-ons do not stop a fourth");
    d->release();
    until([&] { return d->at(L"c") == "1"; });
}

static void appends()
{
    auto d = std::make_shared<Disk>();
    d->files[L"log"] = "old.";
    d->stuck = {L"log"};
    auto q = queue_on(d, short_waits());
    put(*q, d, L"log", "1", wq::Kind::append);
    put(*q, d, L"log", "2", wq::Kind::append);
    auto v = q->view(L"log");
    expect(v && v->limit == 4u && read(*q, d, L"log") == "old.12", "appends are read after what the file held when they began");
    d->release();
    q->settle(L"log", 1000);
    expect(d->at(L"log") == "old.12", "and land once each, in order");

    std::vector<std::thread> threads;
    for (int i = 0; i < 4; i++)
        threads.emplace_back([&] {
            for (int k = 0; k < 200; k++)
                put(*q, d, L"many", "x", wq::Kind::append);
        });
    for (auto &t : threads)
        t.join();
    expect(d->at(L"many").size() == 800, "appends from several threads are each written once");
}

static void superseded_and_full()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a"};
    wq::Limits l = short_waits();
    l.bytes = 8;
    auto q = queue_on(d, l);
    put(*q, d, L"a", "first");
    put(*q, d, L"b", "b1");
    put(*q, d, L"b", "b2");
    expect(put(*q, d, L"c", "0123456789").state == wq::Outcome::full, "an add-on with too much waiting is refused");
    expect(read(*q, d, L"c") == "(none)" && d->said("writes are refused") == 1, "what was refused is not read, and it is said");
    expect(put(*q, d, L"o", "0123456789", wq::Kind::replace, "another").state == wq::Outcome::finished,
           "another add-on has its own room");
    d->release();
    q->settle(L"b", 1000);
    expect(d->done == std::vector<std::string>{"0123456789", "first", "b2"}, "a write replaced while it waited is not made");
}

static void shared_allowance()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a", L"b", L"c"};
    wq::Limits l = short_waits();
    l.window_total_ms = 150;
    auto q = queue_on(d, l);
    auto t = Clock::now();
    put(*q, d, L"a", "1", wq::Kind::replace, "one");
    put(*q, d, L"b", "1", wq::Kind::replace, "two");
    put(*q, d, L"c", "1", wq::Kind::replace, "three");
    expect(ms_since(t) >= 130 && ms_since(t) < 400, "all add-ons together wait only so long");
    d->release();
    until([&] { return d->at(L"c") == "1"; });
}

static void exit_in_the_middle()
{
    auto d = std::make_shared<Disk>();
    d->stuck = {L"a"};
    auto q = queue_on(d, short_waits());
    put(*q, d, L"a", "never");
    put(*q, d, L"b", "behind it");
    auto t = Clock::now();
    size_t left = q->close(100);
    expect(left == 2 && ms_since(t) >= 90 && ms_since(t) < 1000, "the exit waits its limit for a stuck write, no more");
    t = Clock::now();
    expect(q->close(100) == 0 && ms_since(t) < 50, "a second exit hook does not wait again");
    expect(put(*q, d, L"c", "late", wq::Kind::replace, "another").state == wq::Outcome::finished && d->at(L"c") == "late",
           "a write after it is made by the caller");
    d->release();
    until([&] { return d->at(L"b") == "behind it"; });
}

static void old_failure_at_exit()
{
    auto d = std::make_shared<Disk>();
    d->files[L"a"] = "before";
    d->stuck = {L"a"};
    wq::Limits l = short_waits();
    l.retry_ms = {60000, 60000, 60000};
    auto q = queue_on(d, l);
    put(*q, d, L"a", "old news");
    d->failures = 1;
    d->release();
    expect(until([&] { return d->said("failed") == 1; }), "a write fails and waits");
    {
        std::lock_guard<std::mutex> g(d->lock);
        d->files[L"a"] = "written by someone else";
    }
    expect(q->close(500) == 0 && d->at(L"a") == "written by someone else",
           "the exit does not write an old failure over a file that changed since");
}

static void names()
{
    expect(wq::key_of(L"C:\\x\\addons/A//./b. ") == wq::key_of(L"c:\\x\\addons\\a\\b"), "one file has one key");
}

int main()
{
    names();
    normal_write();
    stuck_write();
    order_between_files();
    given_up_write();
    newer_write_takes_over();
    lost_file_removed();
    for (wq::Kind between : {wq::Kind::remove, wq::Kind::append})
        for (bool by_run : {false, true})
            for (bool other_file : {false, true})
                newer_write_drops_between(between, by_run, other_file);
    for (bool by_run : {false, true})
        newer_write_drops_two_copy_removal(by_run);
    every_pair();
    every_three();
    allowance_used_up();
    three_stuck_add_ons();
    appends();
    superseded_and_full();
    shared_allowance();
    exit_in_the_middle();
    old_failure_at_exit();
    std::printf(failed ? "%d check(s) failed\n" : "all write_queue checks passed\n", failed);
    return failed ? 1 : 0;
}
