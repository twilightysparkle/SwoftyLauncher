#include "core/render/removal_trace_logic.hpp"

#include <cstdio>
#include <string>

namespace rt = render::removal_trace;

int fails;

void expect(bool ok, const char *what)
{
    std::printf("%s %s\n", ok ? "ok  :" : "FAIL:", what);
    fails += !ok;
}

bool has(const std::string &text, const char *part) { return text.find(part) != std::string::npos; }

int main()
{
    expect(!rt::decide(nullptr, false, false, "").on && !rt::decide(nullptr, false, false, "").told,
           "a normal launch arms nothing, silently");
    expect(rt::decide(nullptr, true, false, "").on, "the launch after a removed device arms");
    expect(rt::decide("1", false, false, "").on, "SWOFTY_GPU_TRACE=1 arms on purpose");
    expect(!rt::decide("0", true, false, "").on, "SWOFTY_GPU_TRACE=0 keeps it off after a removal");
    expect(!rt::decide(nullptr, true, false, "rtss").on && rt::decide(nullptr, true, false, "rtss").told,
           "another hooker of the same entry points keeps it off, with a line");
    expect(rt::decide("1", true, false, "rtss").on, "SWOFTY_GPU_TRACE=1 arms beside it anyway");
    expect(!rt::decide(nullptr, true, true, "").on && rt::decide(nullptr, true, true, "").told,
           "a marker that cannot be cleared keeps it off, with a line");
    expect(rt::decide("1", true, true, "").on, "SWOFTY_GPU_TRACE=1 arms despite the marker");

    const int32_t ok = 0, lost = int32_t(0x887a0001);
    expect(rt::judge(ok, ok) == rt::Verdict::healthy, "a healthy call");
    expect(rt::judge(ok, lost) == rt::Verdict::flipped, "the call the reason flips across");
    expect(rt::judge(lost, lost) == rt::Verdict::already_removed, "a call made on a device already removed");

    rt::Cap cap(2);
    expect(cap.take() == 1 && cap.take() == 2 && !cap.take() && !cap.take(), "a cap lets its limit through");
    expect(has(cap.suffix(2), "not logged") && !*cap.suffix(1), "the last line says it is the last");

    rt::FailedLists lists;
    expect(lists.text() == "none", "no failed list");
    lists.add(0x10);
    lists.add(0x10);
    expect(lists.size() == 1 && lists.has(0x10), "a list that fails twice is kept once");
    lists.drop(0x10);
    expect(!lists.size() && !lists.has(0x10), "a later good Close drops it");
    for (uintptr_t i = 1; i <= rt::FailedLists::kKept + 1; i++)
        lists.add(i);
    expect(lists.size() == rt::FailedLists::kKept && !lists.has(1) && lists.has(rt::FailedLists::kKept + 1),
           "the oldest goes when a new one does not fit");

    rt::Call call{"ID3D12CommandQueue::ExecuteCommandLists", 0xabc, "direct", 3, true};
    std::string line = rt::removal_line(rt::Verdict::flipped, call, lost, "none", "0x10");
    expect(has(line, "[gpu-trace] removal: device removed, first seen during ID3D12CommandQueue::ExecuteCommandLists on 0xabc "
                     "\"direct\" (that call returns no HRESULT)"),
           "the flipped line names the call and the queue");
    rt::Call create{"ID3D12Device::CreatePlacedResource", 2, {}, 0, false, true, ok};
    expect(has(rt::removal_line(rt::Verdict::flipped, create, lost, "none", "none"),
               "first seen during ID3D12Device::CreatePlacedResource on 0x2 unnamed (that call returned 0x00000000 S_OK)"),
           "with what the call itself returned");
    expect(has(line, "0x887a0001 DXGI_ERROR_INVALID_CALL"), "with the reason");
    expect(has(line, "3 list(s) submitted, one with a failed Close: yes; lists with a failed Close: 0x10"),
           "and the failed lists");
    std::string gone = rt::removal_line(rt::Verdict::already_removed, {"ID3D12CommandQueue::Signal", 1, {}, 0, false}, lost,
                                        "ID3D12CommandQueue::Wait", "none");
    expect(has(gone, "removal: device removed, first seen before ID3D12CommandQueue::Signal") && !has(gone, "that call") &&
               has(gone, "left it healthy was ID3D12CommandQueue::Wait") && has(gone, "unnamed") && !has(gone, "submitted"),
           "a removal found late names the last healthy call");

    expect(rt::hresult_text(int32_t(0x8007000e)) == "0x8007000e E_OUTOFMEMORY", "an HRESULT by name");
    rt::ResourceShape shape{3, 98, 1, 0, 2048, 1024, 6, 12, 1};
    expect(rt::resource_text(shape) == "texture2d 2048x1024x6 mips 12 format 98 samples 1 flags 0x1 layout 0",
           "a resource in one line");

    return fails ? 1 : 0;
}
