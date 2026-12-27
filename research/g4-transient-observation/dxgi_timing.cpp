#include <windows.h>
#include <d3d11.h>
#include <dxgi1_5.h>
#include <WtsApi32.h>
#pragma comment(lib, "Wtsapi32.lib")
#include <dwmapi.h>
#include <wrl/client.h>
#include <wrl/wrappers/corewrappers.h>

#include <array>
#include <chrono>
#include <cstdint>
#include <optional>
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

void session_context() {
    DWORD session = 0;
    const BOOL have_session = ProcessIdToSessionId(GetCurrentProcessId(), &session);
    LPWSTR value = nullptr;
    DWORD bytes = 0;
    std::optional<unsigned> protocol;
    if (WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
                                    WTSClientProtocolType, &value, &bytes)) {
        if (value && bytes >= sizeof(USHORT)) protocol = *reinterpret_cast<const USHORT*>(value);
        WTSFreeMemory(value);
    }
    std::cout << "{\"kind\":\"desktop_session\",\"session_id\":";
    if (have_session) std::cout << session; else std::cout << "null";
    std::cout << ",\"console_session_id\":" << WTSGetActiveConsoleSessionId()
              << ",\"remote_session_metric\":" << (GetSystemMetrics(SM_REMOTESESSION) ? "true" : "false")
              << ",\"wts_client_protocol\":";
    if (protocol) std::cout << *protocol; else std::cout << "null";
    std::cout << "}\n";
}

void attempt_record(const char* api, HRESULT result) {
    std::cout << "{\"kind\":\"duplication_attempt\",\"api\":\"" << api
              << "\",\"hresult\":" << static_cast<std::uint32_t>(result) << "}\n";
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
        DWORD owner = 0, affinity = WDA_MONITOR, cloaked = 0;
        return WaitForSingleObject(process, 0) == WAIT_TIMEOUT &&
               GetForegroundWindow() == window && GetAncestor(window, GA_ROOT) == window &&
               IsWindowVisible(window) && !IsIconic(window) &&
               GetWindowThreadProcessId(window, &owner) && owner == pid &&
               GetWindowDisplayAffinity(window, &affinity) && affinity == WDA_NONE &&
               SUCCEEDED(DwmGetWindowAttribute(window, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) &&
               cloaked == 0 && GetWindowRect(window, &current) && EqualRect(&bounds, &current) &&
               MonitorFromWindow(window, MONITOR_DEFAULTTONULL) == monitor;
    }
};

constexpr UINT pulse_count = 32;
constexpr UINT sentinel_count = 3;
constexpr UINT point_count = pulse_count * 2 + sentinel_count;
using Points = std::array<POINT, point_count>;

Points expected_points() {
    Points points{};
    for (UINT i = 0; i < pulse_count; ++i) {
        const LONG x = 64 + (i % 8) * 64;
        const LONG y = 224 + (i / 8) * 64;
        points[i * 2] = {x + 8, y + 16};
        points[i * 2 + 1] = {x + 24, y + 16};
    }
    points[64] = {16, 96};
    points[65] = {584, 264};
    points[66] = {592, 440};
    return points;
}

bool sample_points_clear(const Scope& scope, const Points& points) {
    // Enumerate the desktop z-order above the fixture. A transparent window may
    // be omitted by WindowFromPoint, so use conservative window bounds here.
    size_t visited = 0;
    for (HWND window = GetTopWindow(nullptr); window; window = GetWindow(window, GW_HWNDNEXT)) {
        if (++visited > 1024) return false;
        if (window == scope.window) return scope.valid();
        if (!IsWindowVisible(window) || IsIconic(window)) continue;
        DWORD cloaked = 0;
        if (SUCCEEDED(DwmGetWindowAttribute(window, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) &&
            cloaked) continue;
        RECT bounds{};
        if (!GetWindowRect(window, &bounds)) return false;
        for (auto point : points) {
            point.x += scope.bounds.left;
            point.y += scope.bounds.top;
            if (PtInRect(&bounds, point)) return false;
        }
    }
    return false;
}

bool near_value(const std::uint8_t* sample, std::uint8_t low, std::uint8_t high) {
    return sample[0] >= low && sample[0] <= high && sample[1] >= low &&
           sample[1] <= high && sample[2] >= low && sample[2] <= high;
}

std::optional<std::uint32_t> pulse_mask(const std::uint8_t* packed) {
    for (UINT i = pulse_count * 2; i < point_count; ++i) {
        if (!near_value(packed + i * 4, 243, 255)) return std::nullopt;
    }
    std::uint32_t mask = 0;
    for (UINT i = 0; i < pulse_count; ++i) {
        const auto* left = packed + i * 8;
        const auto* right = left + 4;
        if (near_value(left, 243, 255) && near_value(right, 243, 255)) continue;
        if (!near_value(left, 0, 12) || !near_value(right, 0, 12) || mask) return std::nullopt;
        mask = std::uint32_t{1} << i;
    }
    return mask;
}

class PulsePixels {
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<ID3D11Texture2D> staging;

public:
    explicit PulsePixels(ID3D11Device& device) {
        device.GetImmediateContext(&context);
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = point_count;
        desc.Height = 1;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        check(device.CreateTexture2D(&desc, nullptr, &staging), "CreateTexture2D");
    }

    std::optional<std::uint32_t> read(ID3D11Texture2D& source, const Points& points,
                                      LONG x, LONG y) {
        D3D11_TEXTURE2D_DESC desc{};
        source.GetDesc(&desc);
        if (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || desc.SampleDesc.Count != 1)
            throw std::runtime_error("unexpected desktop texture format");
        std::array<D3D11_BOX, point_count> boxes{};
        for (UINT i = 0; i < point_count; ++i) {
            const auto px = x + points[i].x;
            const auto py = y + points[i].y;
            if (px < 0 || py < 0 || UINT(px) >= desc.Width || UINT(py) >= desc.Height)
                throw std::runtime_error("fixture pixel is outside desktop texture");
            boxes[i] = {UINT(px), UINT(py), 0, UINT(px + 1), UINT(py + 1), 1};
        }
        for (UINT i = 0; i < point_count; ++i)
            context->CopySubresourceRegion(staging.Get(), 0, i, 0, 0, &source, 0, &boxes[i]);
        D3D11_MAPPED_SUBRESOURCE mapped{};
        check(context->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &mapped), "Map pulse samples");
        auto mask = mapped.RowPitch >= point_count * 4
            ? pulse_mask(static_cast<const std::uint8_t*>(mapped.pData)) : std::nullopt;
        context->Unmap(staging.Get(), 0);
        return mask;
    }
};

void verify_pixel_reader() {
    ComPtr<ID3D11Device> device;
    check(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_WARP, nullptr, 0, nullptr,
                            0, D3D11_SDK_VERSION, &device, nullptr, nullptr),
          "D3D11 WARP device");
    PulsePixels reader(*device.Get());
    const auto points = expected_points();
    constexpr UINT width = 640, height = 480;
    std::vector<std::uint32_t> image(width * height, 0xffffffff);
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_IMMUTABLE;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    auto read = [&]{
        D3D11_SUBRESOURCE_DATA data{image.data(), width * 4, 0};
        ComPtr<ID3D11Texture2D> texture;
        check(device->CreateTexture2D(&desc, &data, &texture), "self-test source surface");
        return reader.read(*texture.Get(), points, 0, 0);
    };
    auto paint = [&](UINT index, std::uint32_t value){
        POINT p = points[index];
        image[p.y * width + p.x] = value;
    };
    if (read() != std::optional<std::uint32_t>(0))
        throw std::runtime_error("white fixture baseline rejected");
    paint(62, 0xff000000);
    paint(63, 0xff000000);
    if (read() != std::optional<std::uint32_t>(std::uint32_t{1} << 31))
        throw std::runtime_error("pulse not recovered from packed readback");
    paint(0, 0xff000000);
    if (read()) throw std::runtime_error("mixed pulse samples accepted");
    paint(0, 0xffffffff);
    paint(64, 0xff000000);
    if (read()) throw std::runtime_error("invalid reference white accepted");
    std::cout << "{\"warp_texture_readback_verified\":true,\"physical_capture\":false}\n";
}

struct Duplication {
    ComPtr<IDXGIOutputDuplication> stream;
    ComPtr<ID3D11Device> device;
    RECT bounds;
};

Duplication duplicate(const Scope& scope, bool pixels) {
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
            if (pixels && desc.Rotation != DXGI_MODE_ROTATION_IDENTITY)
                throw std::runtime_error("pixel oracle requires a non-rotated output");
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
            DXGI_ADAPTER_DESC1 expected{};
            check(adapter->GetDesc1(&expected), "output adapter description");
            ComPtr<IDXGIDevice> dxgi_device;
            check(device.As(&dxgi_device), "IDXGIDevice");
            ComPtr<IDXGIAdapter> actual;
            check(dxgi_device->GetAdapter(&actual), "device adapter");
            DXGI_ADAPTER_DESC actual_desc{};
            check(actual->GetDesc(&actual_desc), "device adapter description");
            const bool same_adapter = expected.AdapterLuid.LowPart == actual_desc.AdapterLuid.LowPart &&
                expected.AdapterLuid.HighPart == actual_desc.AdapterLuid.HighPart;
            DEVMODEW mode{};
            mode.dmSize = sizeof(mode);
            const bool mode_known = EnumDisplaySettingsW(desc.DeviceName, ENUM_CURRENT_SETTINGS, &mode) != 0;
            std::cout << "{\"kind\":\"output_adapter\",\"vendor_id\":" << expected.VendorId
                      << ",\"device_id\":" << expected.DeviceId
                      << ",\"adapter_flags\":" << expected.Flags
                      << ",\"device_matches_output\":" << (same_adapter ? "true" : "false")
                      << ",\"display_mode_known\":" << (mode_known ? "true" : "false")
                      << ",\"bits_per_pixel\":" << mode.dmBitsPerPel
                      << ",\"refresh_hz\":" << mode.dmDisplayFrequency
                      << ",\"output_width\":" << desc.DesktopCoordinates.right - desc.DesktopCoordinates.left
                      << ",\"output_height\":" << desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top << "}\n";
            if (!same_adapter || !scope.valid()) throw std::runtime_error("output scope or device adapter changed");

            ComPtr<IDXGIOutputDuplication> duplication;
            HRESULT status = output1->DuplicateOutput(device.Get(), &duplication);
            attempt_record("DuplicateOutput", status);
            // Retry only the unsupported-mode result and only on the same,
            // still-approved output. This is not an access-denied fallback.
            if (status == DXGI_ERROR_UNSUPPORTED && scope.valid()) {
                ComPtr<IDXGIOutput5> output5;
                if (SUCCEEDED(output.As(&output5))) {
                    constexpr DXGI_FORMAT format = DXGI_FORMAT_B8G8R8A8_UNORM;
                    status = output5->DuplicateOutput1(device.Get(), 0, 1, &format,
                                                       duplication.ReleaseAndGetAddressOf());
                    attempt_record("DuplicateOutput1", status);
                    check(status, "DuplicateOutput1");
                }
            }
            check(status, "DuplicateOutput");
            return {duplication, device, desc.DesktopCoordinates};
        }
    }
    throw std::runtime_error("fixture monitor missing");
}

struct Sample {
    LONGLONG acquired_qpc;
    LONGLONG last_present_qpc;
    UINT accumulated_frames;
    bool rectangles_coalesced;
    std::optional<std::uint32_t> mask;
};
}

int wmain(int argc, wchar_t** argv) {
    try {
        if (argc == 2 && std::wstring_view(argv[1]) == L"--self-test") {
            verify_pixel_reader();
            return 0;
        }
        if (argc == 2 && std::wstring_view(argv[1]) == L"--session-context") {
            session_context();
            return 0;
        }
        bool pixels = argc == 3 && std::wstring_view(argv[2]) == L"--pulse-pixels";
        if (argc != 2 && !pixels)
            throw std::runtime_error("usage: dxgi_timing.exe <owned-fixture-pid> [--pulse-pixels]");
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

        if (pixels && (scope.bounds.right - scope.bounds.left != 1920 ||
                       scope.bounds.bottom - scope.bounds.top != 1080 || !scope.valid()))
            throw std::runtime_error("pixel oracle requires the 1920x1080 owned fixture");
        const auto points = expected_points();
        session_context();
        auto duplication = duplicate(scope, pixels);
        std::optional<PulsePixels> oracle;
        if (pixels) oracle.emplace(*duplication.device.Get());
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
            HRESULT result = duplication.stream->AcquireNextFrame(20, &info, &surface);
            if (result == DXGI_ERROR_WAIT_TIMEOUT) continue;
            check(result, "AcquireNextFrame");
            LARGE_INTEGER now{};
            const bool stamped = QueryPerformanceCounter(&now) != 0;
            std::optional<std::uint32_t> mask;
            HRESULT released = S_OK;
            {
                struct FrameLease {
                    IDXGIOutputDuplication& stream;
                    HRESULT& released;
                    ~FrameLease() { released = stream.ReleaseFrame(); }
                } lease{*duplication.stream.Get(), released};
                if (oracle && info.LastPresentTime.QuadPart && !info.ProtectedContentMaskedOut &&
                    sample_points_clear(scope, points)) {
                    ComPtr<ID3D11Texture2D> source;
                    check(surface.As(&source), "desktop texture");
                    mask = oracle->read(*source.Get(), points,
                        scope.bounds.left - duplication.bounds.left,
                        scope.bounds.top - duplication.bounds.top);
                    if (!sample_points_clear(scope, points)) mask.reset();
                }
                surface.Reset();
            }
            check(released, "ReleaseFrame");
            if (!stamped) throw std::runtime_error("QPC unavailable");
            if (!scope.valid()) {
                scope_ended = true;
                break;
            }
            samples.push_back({now.QuadPart, info.LastPresentTime.QuadPart,
                               info.AccumulatedFrames, info.RectsCoalesced != FALSE, mask});
        }
        if (samples.empty()) throw std::runtime_error("no output samples in approved scope");
        std::cout << "{\"qpc_hz\":" << frequency.QuadPart
                  << ",\"pixel_oracle_enabled\":" << (pixels ? "true" : "false")
                  << ",\"qualification\":false,\"scope_ended\":"
                  << (scope_ended ? "true" : "false") << ",\"samples\":" << samples.size() << "}\n";
        for (const auto& sample : samples) {
            std::cout << "{\"acquired_qpc\":" << sample.acquired_qpc
                      << ",\"last_present_qpc\":" << sample.last_present_qpc
                      << ",\"accumulated_frames\":" << sample.accumulated_frames
                      << ",\"rectangles_coalesced\":" << (sample.rectangles_coalesced ? "true" : "false")
                      << ",\"mask\":";
            if (sample.mask) std::cout << *sample.mask;
            else std::cout << "null";
            std::cout << "}\n";
        }
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "DXGI timing probe: " << error.what() << '\n';
        return 1;
    }
}
