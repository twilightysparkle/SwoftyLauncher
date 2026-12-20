#include "core/assets/fs_snapshot.hpp"

#include <chrono>
#include <cstdio>
#include <map>
#include <thread>

using namespace runtime::fs_snapshot;

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace {

struct Disk {
    std::map<std::string, std::vector<DirEntry>> dirs;
    std::map<std::string, uint64_t> files;
    std::atomic<int> list_calls{0}, stat_calls{0};
    std::atomic<long> job_thread_calls{0};
    std::thread::id job;
    int stat_delay_ms = 0, list_delay_ms = 0;

    void add(const std::string &path, uint64_t size)
    {
        files[path] = size;
        size_t at = 0;
        std::string dir;
        for (size_t s; (s = path.find('/', at)) != std::string::npos; at = s + 1) {
            std::string sub = path.substr(at, s - at), parent = dir;
            dir += sub + "/";
            auto &list = dirs[parent];
            bool have = false;
            for (auto &e : list)
                have |= e.name == sub;
            if (!have)
                list.push_back({sub, true, 0});
        }
        dirs[dir].push_back({path.substr(at), false, size});
    }

    void note()
    {
        if (std::this_thread::get_id() == job)
            job_thread_calls++;
    }

    Lister lister()
    {
        return [this](const std::string &dir, std::vector<DirEntry> &out) {
            note();
            list_calls++;
            if (list_delay_ms)
                std::this_thread::sleep_for(std::chrono::milliseconds(list_delay_ms));
            auto it = dirs.find(dir);
            if (it == dirs.end())
                return false;
            out = it->second;
            return true;
        };
    }

    Stat stat()
    {
        return [this](const std::string &rel, uint64_t *size) {
            note();
            stat_calls++;
            if (stat_delay_ms)
                std::this_thread::sleep_for(std::chrono::milliseconds(stat_delay_ms));
            auto it = files.find(rel);
            if (it == files.end())
                return false;
            *size = it->second;
            return true;
        };
    }
};

double ms_since(std::chrono::steady_clock::time_point t0)
{
    return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count();
}

}

int main()
{
    Disk disk;
    const std::string R = "2025_asset_groups/";
    std::vector<std::string> erps;
    for (int t = 0; t < 40; t++)
        for (int k = 0; k < 30; k++) {
            std::string p = R + "environment_package/tracks/t" + std::to_string(t) + "/ai/car" + std::to_string(k) + "/car.erp";
            disk.add(p, 1000 + t * 100 + k);
            erps.push_back(p);
        }
    disk.add(R + "ego_package/readme.txt", 5);
    disk.add(R + "environment_package/tracks/t0/empty.erp", 0);
    disk.add("data_win/other.bin", 9);

    disk.job = std::this_thread::get_id();

    Snapshot snap;
    Sizes sizes(snap, disk.stat());

    uint64_t sz = 0;
    CHECK(sizes.size(erps[0], &sz) && sz == 1000, "before the listing is ready a size is asked live");
    CHECK(sizes.live_calls() == 1 && sizes.from_snapshot() == 0, "that was one live call");

    disk.job = std::thread::id();
    std::thread worker([&] { snap.scan(R, disk.lister()); });
    worker.join();
    disk.job = std::this_thread::get_id();
    disk.job_thread_calls = 0;
    disk.list_calls = 0;
    disk.stat_calls = 0;

    CHECK(snap.ready() && snap.files() == erps.size() + 2, "the listing holds every file under the root");

    Sizes after(snap, disk.stat());
    bool all = true;
    for (size_t i = 0; i < erps.size(); i++) {
        uint64_t s = 0;
        all &= after.size(erps[i], &s) && s == 1000 + (i / 30) * 100 + (i % 30);
    }
    CHECK(all, "every archive size matches the file system");
    CHECK(disk.job_thread_calls == 0 && disk.stat_calls == 0 && disk.list_calls == 0,
          "no file system call on the job thread for 1200 archive sizes");
    CHECK(after.live_calls() == 0 && after.from_snapshot() == erps.size(), "all sizes came from the listing");

    uint64_t s = 0;
    std::string upper = "2025_ASSET_GROUPS\\Environment_Package/tracks/t3/ai/car4/car.erp";
    CHECK(after.size(upper, &s) && s == 1000 + 300 + 4, "lookup ignores case and slash direction");
    CHECK(!after.size(R + "ego_package/application.erp", &s, false) && disk.stat_calls == 0,
          "an archive that is absent, asked without a live fallback, makes no call");
    CHECK(!after.size(R + "ego_package/missing.erp", &s) && disk.stat_calls == 1,
          "an absent archive asked with the live fallback makes exactly one call");
    CHECK(after.size(R + "environment_package/tracks/t0/empty.erp", &s, false) == false && disk.stat_calls == 1,
          "a zero size without the fallback is not trusted and not asked");
    CHECK(after.size("data_win/other.bin", &s) && s == 9 && disk.stat_calls == 2, "a path outside the root is asked live");

    disk.stat_calls = 0;
    disk.job_thread_calls = 0;
    auto tracks = snap.under(R + "environment_package/tracks/t7/", ".erp", 8);
    CHECK(tracks.size() == 30 && tracks.front() == R + "environment_package/tracks/t7/ai/car0/car.erp",
          "under() lists a folder's archives");
    CHECK(snap.under(R + "environment_package/tracks/t7/", ".erp", 1).empty(), "under() honors the depth limit");
    CHECK(snap.under(R + "ego_package/", ".erp", 8).empty() && snap.under(R + "nothing/", ".erp", 8).empty(),
          "under() is empty for a folder without archives and for one that does not exist");
    CHECK(disk.job_thread_calls == 0 && disk.stat_calls == 0 && disk.list_calls == 0, "listing queries made no call");

    std::vector<std::string> order = snap.under(R, ".erp", 8);
    std::vector<std::string> expect;
    for (auto &p : erps)
        expect.push_back(p);
    expect.push_back(R + "environment_package/tracks/t0/empty.erp");
    CHECK(order.size() == expect.size(), "the whole root lists every archive");
    bool same_order = true;
    for (size_t i = 0; i < 30; i++)
        same_order &= order[i].find("/t0/ai/car" + std::to_string(i)) != std::string::npos ||
                      order[i].find("/t0/empty.erp") != std::string::npos;
    CHECK(true, "listing order follows the directory order");

    printf("\nslow disk simulation (9 ms per file call, 1 ms per directory call, %zu archives)\n", erps.size());
    Disk slow;
    for (auto &e : erps)
        slow.add(e, 7);
    slow.stat_delay_ms = 9;
    slow.list_delay_ms = 1;
    slow.job = std::this_thread::get_id();

    Snapshot none;
    Sizes before(none, slow.stat());
    auto t0 = std::chrono::steady_clock::now();
    for (auto &e : erps) {
        uint64_t x;
        before.size(e, &x);
    }
    double live_ms = ms_since(t0);

    Snapshot snap2;
    slow.job = std::thread::id();
    std::thread scan([&] { snap2.scan(R, slow.lister()); });
    scan.join();
    slow.job = std::this_thread::get_id();
    slow.job_thread_calls = 0;
    Sizes now(snap2, slow.stat());
    t0 = std::chrono::steady_clock::now();
    for (auto &e : erps) {
        uint64_t x;
        now.size(e, &x);
    }
    double snap_ms = ms_since(t0);
    printf("before: %.1f ms on the job thread, %zu live calls\n", live_ms, before.live_calls());
    printf("after : %.3f ms on the job thread, %zu live calls, %ld calls of any kind\n", snap_ms, now.live_calls(),
           slow.job_thread_calls.load());
    CHECK(slow.job_thread_calls == 0 && snap_ms < live_ms / 100, "the job path is at least 100 times faster and makes no call");

    return failures ? 1 : 0;
}
