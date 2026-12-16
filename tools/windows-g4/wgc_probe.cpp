// Development-only WGC probe. Captures only its own freshly created
// disposable window, never the desktop or another application's pixels.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <mmsystem.h>
#include <cstring>
#include <dxgi1_2.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Metadata.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdint>
#include <vector>
#include <memory>
#include <stdexcept>
using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;
using Clock=std::chrono::steady_clock;
static int W=1920,H=1080;
static unsigned tick=0;
void require(bool b,const char* s){if(!b)throw std::runtime_error(s);}
LRESULT CALLBACK paint(HWND h,UINT m,WPARAM w,LPARAM l){
    if(m==WM_PAINT){
        PAINTSTRUCT p{};HDC dc=BeginPaint(h,&p);RECT r{};GetClientRect(h,&r);
        // Uniform, deterministic colors; no private data, labels, or external inputs.
        HBRUSH b=CreateSolidBrush(RGB(32+(tick%64)*3,70,120));
        FillRect(dc,&r,b);DeleteObject(b);EndPaint(h,&p);return 0;
    }
    if(m==WM_CLOSE){DestroyWindow(h);return 0;}
    return DefWindowProcW(h,m,w,l);
}
struct PhysicalDpiGuard{
    DPI_AWARENESS_CONTEXT prior=SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    PhysicalDpiGuard(){require(prior!=nullptr,"physical DPI context unavailable");}
    ~PhysicalDpiGuard(){SetThreadDpiAwarenessContext(prior);}
};
struct WindowGuard{HWND h=nullptr;~WindowGuard(){if(h)DestroyWindow(h);}};
struct EventGuard{HANDLE h=nullptr;~EventGuard(){if(h)CloseHandle(h);}};
struct TimerPeriod{bool active=false;explicit TimerPeriod(bool enable){if(enable)active=timeBeginPeriod(1)==TIMERR_NOERROR;}~TimerPeriod(){if(active)timeEndPeriod(1);}};
struct Mapped{
    ID3D11DeviceContext* ctx;ID3D11Texture2D* tex;
    ~Mapped(){ctx->Unmap(tex,0);}
};
int main(int argc,char** argv){
    const char* phase="argument validation";
    const char* variant=argc==2?argv[1]:"app";
    try{
        require(argc<=2&&(std::strcmp(variant,"app")==0||std::strcmp(variant,"tool")==0||std::strcmp(variant,"small")==0||std::strcmp(variant,"app_fast")==0||std::strcmp(variant,"app_timer")==0||std::strcmp(variant,"app_ceiling")==0||std::strcmp(variant,"app_interval")==0||std::strcmp(variant,"app_sustain")==0),"unknown probe variant");
        bool sustain=std::strcmp(variant,"app_sustain")==0;
        bool interval=std::strcmp(variant,"app_interval")==0||sustain;
        bool timer=std::strcmp(variant,"app_timer")==0||interval;
        bool ceiling=std::strcmp(variant,"app_ceiling")==0;
        bool fast=std::strcmp(variant,"app_fast")==0||timer||ceiling;
        TimerPeriod timer_period(timer||ceiling);
        if(timer||ceiling)require(timer_period.active,"high-resolution timer unavailable");
        bool tool=std::strcmp(variant,"tool")==0;
        bool small_window=std::strcmp(variant,"small")==0;
        if(small_window){W=640;H=360;}
        const int requested_w=W,requested_h=H;
        phase="physical DPI context";PhysicalDpiGuard dpi;
        phase="WinRT initialization";
        init_apartment(apartment_type::multi_threaded);
        phase="support query";
        require(GraphicsCaptureSession::IsSupported(),"WGC unsupported by hosted environment");
        BOOL composition=FALSE;HRESULT dwm=DwmIsCompositionEnabled(&composition);
        DWORD session_id=0;ProcessIdToSessionId(GetCurrentProcessId(),&session_id);
        std::printf("G4_WGC_ENV variant=%s requested=%dx%d screen=%dx%d session=%lu composition=%d composition_hr=0x%08X remote=%d\n",variant,W,H,GetSystemMetrics(SM_CXSCREEN),GetSystemMetrics(SM_CYSCREEN),session_id,composition,unsigned(dwm),GetSystemMetrics(SM_REMOTESESSION));std::fflush(stdout);
        DWM_TIMING_INFO timing{};timing.cbSize=sizeof(timing);
        auto timing_hr=DwmGetCompositionTimingInfo(nullptr,&timing);
        std::printf("G4_WGC_COMPOSITOR variant=%s hr=0x%08X refresh_num=%u refresh_den=%u timer_period_1ms=%d\n",variant,unsigned(timing_hr),timing.rateRefresh.uiNumerator,timing.rateRefresh.uiDenominator,timer_period.active);
        phase="create owned window";
        WNDCLASSW cls{};cls.lpfnWndProc=paint;cls.hInstance=GetModuleHandleW(nullptr);cls.lpszClassName=L"OpenDiveG4WgcOwnedProbe";
        require(RegisterClassW(&cls)!=0,"register probe class");
        // Ordinary app-window style avoids testing only a secondary/tool surface.
        // Keep the original tool-window variant as a differential control.
        WindowGuard window{CreateWindowExW(tool?WS_EX_TOOLWINDOW:WS_EX_APPWINDOW,cls.lpszClassName,L"OpenDive disposable WGC probe",WS_POPUP|WS_VISIBLE,0,0,W,H,nullptr,nullptr,cls.hInstance,nullptr)};
        require(window.h!=nullptr,"create probe window");
        ShowWindow(window.h,SW_SHOW);SetForegroundWindow(window.h);UpdateWindow(window.h);
        phase="compositor synchronization";
        HRESULT flush=DwmFlush();
        RECT rect{};require(GetWindowRect(window.h,&rect)!=0,"window bounds unavailable");
        std::printf("G4_WGC_WINDOW variant=%s actual=%ldx%ld visible=%d foreground=%d dwm_flush=0x%08X\n",variant,rect.right-rect.left,rect.bottom-rect.top,IsWindowVisible(window.h),GetForegroundWindow()==window.h,unsigned(flush));std::fflush(stdout);
        RECT physical{};check_hresult(DwmGetWindowAttribute(window.h,DWMWA_EXTENDED_FRAME_BOUNDS,&physical,sizeof(physical)));
        std::printf("G4_WGC_PHYSICAL variant=%s window_dpi=%u dwm=%ldx%ld\n",variant,GetDpiForWindow(window.h),physical.right-physical.left,physical.bottom-physical.top);std::fflush(stdout);
        require(physical.right-physical.left==requested_w&&physical.bottom-physical.top==requested_h,"physical window geometry differs from requested size");
        DWORD pid=0,affinity=0;GetWindowThreadProcessId(window.h,&pid);
        require(pid==GetCurrentProcessId()&&GetWindowDisplayAffinity(window.h,&affinity)&&affinity==WDA_NONE,"capture ownership or protection check failed");
        // No monitor fallback. Explicitly select the known, owned HWND.
        phase="capture item factory";
        auto factory=get_activation_factory<GraphicsCaptureItem,IGraphicsCaptureItemInterop>();
        GraphicsCaptureItem item{nullptr};
        phase="CreateForWindow";
        check_hresult(factory->CreateForWindow(window.h,guid_of<winrt::Windows::Graphics::Capture::IGraphicsCaptureItem>(),put_abi(item)));
        std::printf("G4_WGC_STAGE variant=%s CreateForWindow=ok\n",variant);std::fflush(stdout);
        phase="item size";
        auto size=item.Size();
        std::printf("G4_WGC_ITEM variant=%s actual=%dx%d\n",variant,size.Width,size.Height);std::fflush(stdout);
        require(size.Width==requested_w&&size.Height==requested_h,"capture item geometry differs from requested size");
        phase="D3D11 device";
        com_ptr<ID3D11Device> device;com_ptr<ID3D11DeviceContext> context;
        D3D_FEATURE_LEVEL level{};
        HRESULT hr=D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,device.put(),&level,context.put());
        bool hardware=SUCCEEDED(hr);
        std::printf("G4_WGC_DEVICE hardware_hr=0x%08X\n",unsigned(hr));std::fflush(stdout);
        if(!hardware){
            phase="D3D11 WARP device";
            device=nullptr;context=nullptr;
            check_hresult(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_WARP,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,device.put(),&level,context.put()));
        }
        phase="DXGI device";
        auto dxgi=device.as<IDXGIDevice>();com_ptr<IDXGIAdapter> adapter;check_hresult(dxgi->GetAdapter(adapter.put()));
        DXGI_ADAPTER_DESC adapter_desc{};check_hresult(adapter->GetDesc(&adapter_desc));
        std::printf("G4_WGC_ADAPTER vendor=%u device=%u dedicated_bytes=%llu description=%ls\n",adapter_desc.VendorId,adapter_desc.DeviceId,static_cast<unsigned long long>(adapter_desc.DedicatedVideoMemory),adapter_desc.Description);
        com_ptr<::IInspectable> inspectable;
        phase="CreateDirect3D11DeviceFromDXGIDevice";
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(),inspectable.put()));
        phase="IDirect3DDevice projection";
        auto graphics=inspectable.as<IDirect3DDevice>();
        phase="CreateFreeThreaded frame pool";
        auto pool=Direct3D11CaptureFramePool::CreateFreeThreaded(graphics,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,size);
        // The event only wakes the consumer; no frame or HWND is accessed on
        // the callback thread. Shared ownership keeps HANDLE lifetime safe.
        auto signal=std::make_shared<EventGuard>();signal->h=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        require(signal->h!=nullptr,"create capture wake event");
        phase="FrameArrived registration";
        auto arrived=pool.FrameArrived(auto_revoke,[signal](auto const&,auto const&){SetEvent(signal->h);});
        phase="CreateCaptureSession";
        auto session=pool.CreateCaptureSession(item);
        phase="cursor property";
        session.IsCursorCaptureEnabled(false);
        phase="minimum frame interval";
        if(winrt::Windows::Foundation::Metadata::ApiInformation::IsPropertyPresent(L"Windows.Graphics.Capture.GraphicsCaptureSession",L"MinUpdateInterval")){
            auto before=session.MinUpdateInterval();
            if(interval)session.MinUpdateInterval(std::chrono::milliseconds(8));
            auto after=session.MinUpdateInterval();
            std::printf("G4_WGC_INTERVAL variant=%s default_100ns=%lld actual_100ns=%lld\n",variant,(long long)before.count(),(long long)after.count());std::fflush(stdout);
        }else{std::printf("G4_WGC_INTERVAL variant=%s unsupported\n",variant);std::fflush(stdout);require(!interval,"minimum frame interval API unsupported");}
        D3D11_TEXTURE2D_DESC desc{};desc.Width=ceiling?1:W;desc.Height=ceiling?1:H;desc.MipLevels=1;desc.ArraySize=1;desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;desc.SampleDesc.Count=1;desc.Usage=D3D11_USAGE_STAGING;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        phase="staging texture";
        com_ptr<ID3D11Texture2D> staging;check_hresult(device->CreateTexture2D(&desc,nullptr,staging.put()));
        // Two WGC frames + one staging buffer; no files, full-frame readback
        // exactly once per consumed frame. Every frame timestamp is counted.
        // WGC produces BGRA natively. The fast route preserves all four
        // channels and copies packed rows rather than converting every pixel.
        const size_t channels=fast?4:3;
        std::vector<uint8_t> pixels(ceiling?4:size_t(W)*H*channels);
        std::vector<long long> copy_us;copy_us.reserve(512);
        phase="StartCapture";
        session.StartCapture();
        std::printf("G4_WGC_STAGE variant=%s StartCapture=ok\n",variant);std::fflush(stdout);
        const auto start=Clock::now();auto next_paint=start;
        long long previous=-1;unsigned frames=0,color_changes=0,duplicate_timestamps=0,paint_count=0,missed_paint_slots=0;int last=-1;
        std::vector<long long> paint_us;paint_us.reserve(512);
        std::vector<double> windows_fps;auto next_window=start+std::chrono::seconds(1);auto last_window=start;unsigned last_window_frames=0;
        while(Clock::now()-start<std::chrono::seconds(sustain?30:4)){
            auto window_now=Clock::now();
            if(window_now>=next_window){
                double period=std::chrono::duration<double>(window_now-last_window).count();windows_fps.push_back(double(frames-last_window_frames)/period);
                last_window=window_now;last_window_frames=frames;next_window=window_now+std::chrono::seconds(1);
            }
            phase="capture loop";
            MSG msg;while(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){TranslateMessage(&msg);DispatchMessageW(&msg);}
            auto now=Clock::now();
            if(now>=next_paint){
                auto paint_start=Clock::now();
                ++tick;InvalidateRect(window.h,nullptr,FALSE);UpdateWindow(window.h);++paint_count;
                paint_us.push_back(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-paint_start).count());
                if(fast){
                    // Absolute pacing avoids adding each readback delay to the
                    // next render deadline. Never burst-render missed slots.
                    next_paint+=std::chrono::milliseconds(8);
                    while(next_paint<=Clock::now()){next_paint+=std::chrono::milliseconds(8);++missed_paint_slots;}
                }else next_paint=now+std::chrono::milliseconds(10);
            }
            require(IsWindow(window.h)&&!IsIconic(window.h),"probe window no longer usable");
            DWORD current=0;GetWindowThreadProcessId(window.h,&current);
            require(current==pid&&GetWindowDisplayAffinity(window.h,&affinity)&&affinity==WDA_NONE,"capture scope changed");
            DWORD wait=MsgWaitForMultipleObjects(1,&signal->h,FALSE,fast?1:5,QS_ALLINPUT);
            require(wait!=WAIT_FAILED,"capture event wait failed");
            if(wait!=WAIT_OBJECT_0)continue;
            // Drain at most two entries (the bounded pool capacity).
            for(int i=0;i<2;i++){
                phase="TryGetNextFrame";
                auto frame=pool.TryGetNextFrame();if(!frame)break;
                auto content=frame.ContentSize();require(content.Width==W&&content.Height==H,"frame geometry changed");
                auto timestamp=frame.SystemRelativeTime().count();
                require(timestamp>=previous,"regressing frame timestamp");
                if(timestamp==previous){++duplicate_timestamps;frame.Close();continue;}
                previous=timestamp;
                auto begin=Clock::now();
                phase="surface texture";
                auto access=frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                com_ptr<ID3D11Texture2D> texture;check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D),texture.put_void()));
                D3D11_TEXTURE2D_DESC actual{};texture->GetDesc(&actual);
                require(actual.Width==W&&actual.Height==H&&actual.Format==desc.Format&&actual.ArraySize==1&&actual.MipLevels==1,"unexpected WGC texture");
                phase="CopyResource and Map";
                if(ceiling){
                    D3D11_BOX center{UINT(W/2),UINT(H/2),0,UINT(W/2+1),UINT(H/2+1),1};
                    context->CopySubresourceRegion(staging.get(),0,0,0,0,texture.get(),0,&center);
                }else context->CopyResource(staging.get(),texture.get());
                D3D11_MAPPED_SUBRESOURCE mapped{};check_hresult(context->Map(staging.get(),0,D3D11_MAP_READ,0,&mapped));
                {
                    Mapped guard{context.get(),staging.get()};require(mapped.RowPitch>=desc.Width*4,"invalid row pitch");
                    if(ceiling)std::memcpy(pixels.data(),mapped.pData,4);
                    else for(int y=0;y<H;y++){
                        auto* src=static_cast<const uint8_t*>(mapped.pData)+size_t(y)*mapped.RowPitch;
                        auto* dst=pixels.data()+size_t(y)*W*channels;
                        if(fast)std::memcpy(dst,src,size_t(W)*4);
                        else for(int x=0;x<W;x++){dst[x*3]=src[x*4+2];dst[x*3+1]=src[x*4+1];dst[x*3+2]=src[x*4];}
                    }
                }
                phase="pixel oracle";
                size_t center=ceiling?0:(size_t(H/2)*W+W/2)*channels;
                const auto red=pixels[center+(fast?2:0)],green=pixels[center+1],blue=pixels[center+(fast?0:2)];
                // The known G/B channels distinguish the fixture from blank
                // or unrelated screen content. Do not store actual frames.
                require(green==70&&blue==120&&red>=32&&red<=221,"capture pixel oracle mismatch");
                if(last>=0&&red!=last)++color_changes;
                last=red;++frames;
                copy_us.push_back(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-begin).count());
                frame.Close();
            }
        }
        double seconds=std::chrono::duration<double>(Clock::now()-start).count();
        phase="capture teardown";
        arrived.revoke();session.Close();pool.Close();
        phase="frame count oracle";
        require(frames>=2&&color_changes>0,"no verified changing capture frames");
        std::sort(copy_us.begin(),copy_us.end());
        auto p95=copy_us[(copy_us.size()*95+99)/100-1];
        std::printf("G4_WGC_PROBE {\"variant\":\"%s\",\"width\":%d,\"height\":%d,\"frames\":%u,\"seconds\":%.6f,\"consumed_fps\":%.3f,\"copy_p95_us\":%lld,\"changed_center_samples\":%u,\"hardware_device\":%s,\"full_frame_readback\":%s,\"raw_frame_files_retained\":0,\"qualification\":false}\n",variant,W,H,frames,seconds,frames/seconds,p95,color_changes,hardware?"true":"false",ceiling?"false":"true");
        if(sustain){
            require(windows_fps.size()>=28,"sustain interval accounting");
            auto min=*std::min_element(windows_fps.begin(),windows_fps.end());unsigned slow=0;for(auto fps:windows_fps)if(fps<60)++slow;
            std::printf("G4_WGC_SUSTAIN {\"seconds\":%.6f,\"windows\":%zu,\"minimum_1s_fps\":%.3f,\"windows_below_60\":%u,\"mean_at_least_60\":%s,\"qualification\":false}\n",seconds,windows_fps.size(),min,slow,frames/seconds>=60?"true":"false");
        }
        std::sort(paint_us.begin(),paint_us.end());
        require(!paint_us.empty(),"missing paint samples");
        std::printf("G4_WGC_PACING variant=%s paint_count=%u paint_fps=%.3f paint_p95_us=%lld missed_paint_slots=%u duplicate_timestamps=%u pixel_format=%s\n",variant,paint_count,paint_count/seconds,paint_us[(paint_us.size()*95+99)/100-1],missed_paint_slots,duplicate_timestamps,fast?"bgra32":"rgb24");
        return 0;
    }catch(const hresult_error& e){std::fprintf(stderr,"G4_WGC_BLOCKED variant=%s phase=%s HRESULT=0x%08X %ls\n",variant,phase,unsigned(e.code().value),e.message().c_str());return 1;}
    catch(const std::exception& e){std::fprintf(stderr,"G4_WGC_BLOCKED variant=%s phase=%s %s\n",variant,phase,e.what());return 1;}
}
