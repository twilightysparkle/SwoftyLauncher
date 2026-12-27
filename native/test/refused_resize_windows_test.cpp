// Windows test on a real swapchain of the WARP device: what refused_resize::read finds and that it leaves nothing behind.
#include "core/render/d3d12/refused_resize.hpp"

#include <wrl/client.h>

#include <cstdio>
#include <cstdlib>

namespace rr = render::refused_resize;
using Microsoft::WRL::ComPtr;

static int failures;

static void check(bool ok, const char *what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

static void need(HRESULT hr, const char *what)
{
    if (SUCCEEDED(hr))
        return;
    printf("FAIL %s: 0x%08lx\n", what, static_cast<unsigned long>(hr));
    std::exit(1);
}

static ULONG count_of(ID3D12Resource *r)
{
    r->AddRef();
    return r->Release();
}

int main()
{
    ComPtr<IDXGIFactory4> factory;
    need(CreateDXGIFactory1(IID_PPV_ARGS(&factory)), "CreateDXGIFactory1");
    ComPtr<IDXGIAdapter> warp;
    need(factory->EnumWarpAdapter(IID_PPV_ARGS(&warp)), "EnumWarpAdapter");
    ComPtr<ID3D12Device> device;
    need(D3D12CreateDevice(warp.Get(), D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device)), "D3D12CreateDevice");
    D3D12_COMMAND_QUEUE_DESC qd{};
    qd.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> queue;
    need(device->CreateCommandQueue(&qd, IID_PPV_ARGS(&queue)), "CreateCommandQueue");
    HWND wnd = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 64, 64, nullptr, nullptr, nullptr, nullptr);
    need(wnd ? S_OK : E_FAIL, "CreateWindowExW");
    DXGI_SWAP_CHAIN_DESC1 sd{};
    sd.BufferCount = 3;
    sd.Width = sd.Height = 64;
    sd.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    sd.SampleDesc.Count = 1;
    ComPtr<IDXGISwapChain1> first;
    need(factory->CreateSwapChainForHwnd(queue.Get(), wnd, &sd, nullptr, nullptr, &first), "CreateSwapChainForHwnd");
    ComPtr<IDXGISwapChain3> sc;
    need(first.As(&sc), "IDXGISwapChain3");

    rr::State free = rr::read(sc.Get());
    printf("nothing held: %s; %s\n", rr::shape_text(free.shape).c_str(), rr::references_text(free.references).c_str());
    check(free.described == S_OK && free.shape.buffers == 3 && free.shape.width == 64 && free.shape.format == 28,
          "the shape is read");
    check(free.device_found == S_OK && free.removed == S_OK, "the device is found and not removed");
    check(free.references.size() == 3, "every back buffer is read");
    check(rr::read(sc.Get()).references == free.references, "a second read finds the same counts");

    ComPtr<ID3D12Resource> held;
    need(sc->GetBuffer(1, IID_PPV_ARGS(&held)), "GetBuffer");
    ULONG before = count_of(held.Get());
    HRESULT refused = sc->ResizeBuffers(3, 128, 128, DXGI_FORMAT_UNKNOWN, 0);
    printf("resize with back buffer 1 held: 0x%08lx\n", static_cast<unsigned long>(refused));
    check(FAILED(refused), "a held back buffer makes the resize fail");
    rr::State s = rr::read(sc.Get());
    printf("back buffer 1 held: %s\n", rr::references_text(s.references).c_str());
    check(s.references == std::vector<long>(3, 1), "the hold shows on every back buffer: they share one count");
    check(count_of(held.Get()) == before, "the read leaves no reference on the held back buffer");
    {
        ComPtr<ID3D12Resource> again = held, other;
        need(sc->GetBuffer(2, IID_PPV_ARGS(&other)), "GetBuffer");
        s = rr::read(sc.Get());
        printf("back buffer 1 held twice, 2 once: %s\n", rr::references_text(s.references).c_str());
        check(s.references == std::vector<long>(3, 3), "the shared count is the sum of all holds");
    }
    held.Reset();
    check(SUCCEEDED(sc->ResizeBuffers(3, 128, 128, DXGI_FORMAT_UNKNOWN, 0)), "the same resize works once it is let go");

    ComPtr<ID3D12Device5> removable;
    if (SUCCEEDED(device.As(&removable))) {
        removable->RemoveDevice();
        s = rr::read(sc.Get());
        printf("device removed: 0x%08lx; %s\n", static_cast<unsigned long>(s.removed), rr::references_text(s.references).c_str());
        check(FAILED(s.removed), "a removed device is reported");
    }
    sc.Reset();
    first.Reset();
    DestroyWindow(wnd);
    return failures != 0;
}
