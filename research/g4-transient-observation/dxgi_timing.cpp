#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <wrl/wrappers/corewrappers.h>

#include <chrono>
#include <iostream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

using Microsoft::WRL::ComPtr;
using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;

namespace {
constexpr wchar_t fixture_class[] = L"OpenDiveFullHDWatchFixture";

void check(HRESULT result, const char* operation) {
    if (FAILED(result)) {
        throw std::runtime_error(std::string(operation) + " HRESULT=" +
                                 std::to_string(static_cast<unsigned long>(result)));
    }
}

HWND wait_for_fixture(DWORD pid, HANDLE process) {
    auto deadline = Clock::now() + 50s;
    while (Clock::now() < deadline && WaitForSingleObject(process, 25) == WAIT_TIMEOUT) {
        HWND hwnd = GetForegroundWindow();
        DWORD owner = 0;
        wchar_t name[128]{};
        if (GetWindowThreadProcessId(hwnd, &owner) && owner == pid &&
            GetClassNameW(hwnd, name, ARRAYSIZE(name)) &&
            std::wstring_view(name) == fixture_class) {
            return hwnd;
        }
    }
    throw std::runtime_error("owned fixture did not acquire foreground");
}

struct Scope {
    HWND window;
    HANDLE process;
    DWORD pid;
    RECT bounds;
    HMONITOR monitor;

    bool valid() const {
        RECT current{};
        DWORD owner = 0;
        return WaitForSingleObject(process, 0) == WAIT_TIMEOUT &&
               GetForegroundWindow() == window &&
               GetWindowThreadProcessId(window, &owner) && owner == pid &&
               GetWindowRect(window, &current) && EqualRect(&bounds, &current) &&
               MonitorFromWindow(window, MONITOR_DEFAULTTONULL) == monitor;
    }
};

ComPtr<IDXGIOutputDuplication> duplicate(const Scope& scope) {
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)), "CreateDXGIFactory1");
    for (UINT i = 0;; ++i) {
        ComPtr<IDXGIAdapter1> adapter;
        HRESULT found = factory->EnumAdapters1(i, &adapter);
        if (found == DXGI_ERROR_NOT_FOUND) break;
        check(found, "EnumAdapters1");
        for (UINT j = 0;; ++j) {
            ComPtr<IDXGIOutput> output;
            found = adapter->EnumOutputs(j, &output);
            if (found == DXGI_ERROR_NOT_FOUND) break;
            check(found, "EnumOutputs");
            DXGI_OUTPUT_DESC desc{};
            check(output->GetDesc(&desc), "GetDesc");
            if (desc.Monitor != scope.monitor || !desc.AttachedToDesktop) continue;
            RECT visible{};
            if (!IntersectRect(&visible, &desc.DesktopCoordinates, &scope.bounds) ||
                !EqualRect(&scope.bounds, &visible)) {
                throw std::runtime_error("fixture does not fit inside one output");
            }
            ComPtr<ID3D11Device> device;
            check(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0,
                                    nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, nullptr),
                  "D3D11CreateDevice");
            ComPtr<IDXGIOutput1> output1;
            check(output.As(&output1), "IDXGIOutput1");
            if (!scope.valid()) throw std::runtime_error("fixture scope changed before duplication");
            ComPtr<IDXGIOutputDuplication> duplication;
            check(output1->DuplicateOutput(device.Get(), &duplication), "DuplicateOutput");
            return duplication;
        }
    }
    throw std::runtime_error("fixture monitor missing");
}

struct Sample {
    LONGLONG acquired_qpc;
    LONGLONG last_present_qpc;
    UINT accumulated_frames;
    bool rectangles_coalesced;
};
}

int wmain(int argc, wchar_t** argv) {
    try {
        if (argc != 2) throw std::runtime_error("usage: dxgi_timing.exe <owned-fixture-pid>");
        size_t parsed = 0;
        auto pid = std::stoul(argv[1], &parsed);
        if (!pid || parsed != std::wstring_view(argv[1]).size())
            throw std::runtime_error("invalid fixture pid");
        Microsoft::WRL::Wrappers::HandleT<Microsoft::WRL::Wrappers::HandleTraits::HANDLENullTraits>
            process(OpenProcess(SYNCHRONIZE, FALSE, pid));
        if (!process.IsValid()) throw std::runtime_error("fixture process unavailable");
        if (!SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2))
            throw std::runtime_error("per-monitor DPI unavailable");
        HWND hwnd = wait_for_fixture(pid, process.Get());
        Scope scope{hwnd, process.Get(), pid, {}, MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL)};
        if (!GetWindowRect(hwnd, &scope.bounds) || !scope.monitor || !scope.valid())
            throw std::runtime_error("invalid fixture geometry");

        auto duplication = duplicate(scope);
        LARGE_INTEGER frequency{};
        if (!QueryPerformanceFrequency(&frequency) || frequency.QuadPart <= 0)
            throw std::runtime_error("QPC unavailable");
        std::vector<Sample> samples;
        samples.reserve(4096);
        bool scope_ended = false;
        auto end = Clock::now() + 13s;
        while (Clock::now() < end && samples.size() < 4096) {
            if (!scope.valid()) {
                scope_ended = true;
                break;
            }
            DXGI_OUTDUPL_FRAME_INFO info{};
            ComPtr<IDXGIResource> surface;
            HRESULT result = duplication->AcquireNextFrame(20, &info, &surface);
            if (result == DXGI_ERROR_WAIT_TIMEOUT) continue;
            check(result, "AcquireNextFrame");
            LARGE_INTEGER now{};
            const bool stamped = QueryPerformanceCounter(&now) != 0;
            // Release every successful acquisition without accessing its pixels.
            surface.Reset();
            check(duplication->ReleaseFrame(), "ReleaseFrame");
            if (!stamped) throw std::runtime_error("QPC unavailable");
            if (!scope.valid()) {
                scope_ended = true;
                break;
            }
            samples.push_back({now.QuadPart, info.LastPresentTime.QuadPart,
                               info.AccumulatedFrames, info.RectsCoalesced != FALSE});
        }
        std::cout << "{\"qpc_hz\":" << frequency.QuadPart
                  << ",\"pixel_evidence\":false,\"qualification\":false,\"scope_ended\":"
                  << (scope_ended ? "true" : "false") << ",\"samples\":" << samples.size() << "}\n";
        for (const auto& sample : samples) {
            std::cout << "{\"acquired_qpc\":" << sample.acquired_qpc
                      << ",\"last_present_qpc\":" << sample.last_present_qpc
                      << ",\"accumulated_frames\":" << sample.accumulated_frames
                      << ",\"rectangles_coalesced\":" << (sample.rectangles_coalesced ? "true" : "false")
                      << "}\n";
        }
        return samples.empty() ? 2 : 0;
    } catch (const std::exception& error) {
        std::cerr << "DXGI timing probe: " << error.what() << '\n';
        return 1;
    }
}
