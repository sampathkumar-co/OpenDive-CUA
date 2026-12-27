// Read the compositor's system-wide clock without capturing pixels or actions.
#include <windows.h>
#include <dwmapi.h>
#include <cstdio>

int main() {
    LARGE_INTEGER frequency{};
    if (!QueryPerformanceFrequency(&frequency)) return 1;
    std::printf("{\"source\":\"DwmGetCompositionTimingInfo\",\"qpc_frequency\":%lld,"
                "\"scope\":\"system_wide\",\"pixels_read\":false,\"window_presentation_verified\":false}\n",
                static_cast<long long>(frequency.QuadPart));
    unsigned failures = 0;
    for (unsigned i = 0; i < 24; ++i) {
        DWM_TIMING_INFO timing{};
        timing.cbSize = sizeof(timing);
        LARGE_INTEGER before{}, after{};
        QueryPerformanceCounter(&before);
        const HRESULT result = DwmGetCompositionTimingInfo(nullptr, &timing);
        QueryPerformanceCounter(&after);
        if (FAILED(result)) {
            ++failures;
            std::printf("{\"index\":%u,\"hresult\":\"0x%08lX\"}\n", i,
                        static_cast<unsigned long>(result));
        } else {
            std::printf("{\"index\":%u,\"query_start_qpc\":%lld,\"query_end_qpc\":%lld,"
                        "\"vblank_qpc\":%llu,\"refresh_count\":%llu,\"frame_displayed\":%llu,"
                        "\"frame_displayed_qpc\":%llu}\n",
                        i, static_cast<long long>(before.QuadPart), static_cast<long long>(after.QuadPart),
                        static_cast<unsigned long long>(timing.qpcVBlank),
                        static_cast<unsigned long long>(timing.cRefresh),
                        static_cast<unsigned long long>(timing.cFrameDisplayed),
                        static_cast<unsigned long long>(timing.qpcFrameDisplayed));
        }
        Sleep(25);
    }
    return failures == 0 ? 0 : 2;
}
