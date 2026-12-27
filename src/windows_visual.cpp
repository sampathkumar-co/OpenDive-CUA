// Explicitly approved, observation-only single-window WGC + local OCR.
// This is a one-shot adapter, not the continuous 60 FPS capture session.
// No monitor capture, focus takeover, raw image files or network path.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dwmapi.h>
#include <psapi.h>
#include <atomic>
#include <thread>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Metadata.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Globalization.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>
#include <chrono>
#include <algorithm>
#include <cmath>
#include <memory>
#include <vector>
#include <cstring>
#include <cstdio>
#include <cstdint>
#include <stdexcept>
#include "windows_front.h"
using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::DirectX::Direct3D11;
using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Media::Ocr;
using namespace winrt::Windows::Storage::Streams;
using Clock=std::chrono::steady_clock;
namespace {
void need(bool b,const char* m){if(!b)throw std::runtime_error(m);}
struct Apartment{Apartment(){init_apartment(apartment_type::multi_threaded);}~Apartment(){uninit_apartment();}};
// Reuse only non-window resources on the supervised worker thread.
// Apartment outlives COM objects. No frame pool, session, image, word,
// screenshot, or window identity is kept here between approvals.
struct Resources{
    Apartment apartment;
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> context;
    IDirect3DDevice graphics{nullptr};
    OcrEngine ocr{nullptr};
    void ensure_graphics(){
        if(graphics){
            check_hresult(device->GetDeviceRemovedReason());
            return;
        }
        com_ptr<ID3D11Device> d;com_ptr<ID3D11DeviceContext> ctx;D3D_FEATURE_LEVEL level{};
        auto result=D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,d.put(),&level,ctx.put());
        if(FAILED(result)){
            d=nullptr;ctx=nullptr;
            check_hresult(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_WARP,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,d.put(),&level,ctx.put()));
        }
        auto dxgi=d.as<IDXGIDevice>();com_ptr<::IInspectable> inspectable;
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(),inspectable.put()));
        auto projected=inspectable.as<IDirect3DDevice>();
        device=std::move(d);context=std::move(ctx);graphics=std::move(projected);
    }
    void ensure_ocr(){
        if(!ocr)ocr=OcrEngine::TryCreateFromLanguage(winrt::Windows::Globalization::Language(L"en-US"));
        need(bool(ocr),"local English OCR unavailable");
    }
};
Resources& resources(){static thread_local Resources r;return r;}
struct Dpi{
    DPI_AWARENESS_CONTEXT previous;
    explicit Dpi(DPI_AWARENESS_CONTEXT context=DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2):previous(SetThreadDpiAwarenessContext(context)){need(previous!=nullptr,"DPI context unavailable");}
    ~Dpi(){SetThreadDpiAwarenessContext(previous);}
};
struct Event{HANDLE h=CreateEventW(nullptr,FALSE,FALSE,nullptr);~Event(){if(h)CloseHandle(h);}};
template<class T>struct Close{T& v;~Close(){try{if(v)v.Close();}catch(...){}}};
struct Mapped{ID3D11DeviceContext* ctx;ID3D11Texture2D* tex;~Mapped(){ctx->Unmap(tex,0);}};
struct Geometry{int32_t x,y,w,h;};
bool same(const Geometry& a,const Geometry& b){return a.x==b.x&&a.y==b.y&&a.w==b.w&&a.h==b.h;}
Geometry geometry(HWND hwnd,DWORD pid){
    DWORD owner=0;GetWindowThreadProcessId(hwnd,&owner);
    need(IsWindow(hwnd)&&owner==pid&&GetAncestor(hwnd,GA_ROOT)==hwnd&&GetForegroundWindow()==hwnd&&IsWindowVisible(hwnd)&&!IsIconic(hwnd),"visual scope requires approved foreground window");
    DWORD affinity=0;need(GetWindowDisplayAffinity(hwnd,&affinity)!=0&&affinity==WDA_NONE,"protected or unverified capture policy");
    DWORD cloaked=0;check_hresult(DwmGetWindowAttribute(hwnd,DWMWA_CLOAKED,&cloaked,sizeof(cloaked)));need(cloaked==0,"cloaked window denied");
    RECT r{};check_hresult(DwmGetWindowAttribute(hwnd,DWMWA_EXTENDED_FRAME_BOUNDS,&r,sizeof(r)));
    int64_t w=int64_t(r.right)-r.left,h=int64_t(r.bottom)-r.top;
    need(w>0&&h>0&&w<=4096&&h<=4096&&w*h<=1920*1080,"visual source exceeds pixel budget");
    return {r.left,r.top,int32_t(w),int32_t(h)};
}
}
extern "C" {
struct OdVisualWord{uint32_t line,x,y,w,h;uint16_t text[257];};
struct OdVisualInfo{int32_t x,y;uint32_t w,h,count;uint64_t capture_us,ocr_us;uint32_t graphics_reused,ocr_reused;uint32_t crop_x,crop_y,crop_w,crop_h;double text_angle;};
}
namespace {
// Exact physical outer frame mapping. No scaled or guessed padding.
constexpr bool contains_frame(const Geometry& outer,const Geometry& visible){
    return outer.w>0&&outer.h>0&&outer.w<=4096&&outer.h<=4096&&
        int64_t(outer.w)*outer.h<=1920*1080&&visible.w>0&&visible.h>0&&
        visible.x>=outer.x&&visible.y>=outer.y&&
        int64_t(visible.x)+visible.w<=int64_t(outer.x)+outer.w&&
        int64_t(visible.y)+visible.h<=int64_t(outer.y)+outer.h;
}
static_assert(contains_frame({-400,5,300,200},{-395,5,290,195}));
static_assert(!contains_frame({0,0,300,200},{1,0,300,200}));
static_assert(!contains_frame({0,0,4096,4096},{1,1,50,50}));
Geometry capture_source(HWND hwnd,const Geometry& visible,int width,int height){
    if(width==visible.w&&height==visible.h)return visible;
    RECT r{};need(GetWindowRect(hwnd,&r)!=0,"physical outer bounds unavailable");
    need(int64_t(r.right)-r.left==width&&int64_t(r.bottom)-r.top==height,"WGC size matches neither visible nor outer bounds");
    Geometry outer{r.left,r.top,width,height};
    need(contains_frame(outer,visible),"visible frame outside bounded WGC source");return outer;
}
struct CaptureBreakdown {
    uint64_t item_us, device_us, session_us, first_frame_us, readback_us, teardown_us;
};
std::vector<uint8_t> capture_pixels(HWND hwnd,DWORD pid,const Geometry& g,uint32_t crop_x,uint32_t crop_y,uint32_t crop_w,uint32_t crop_h,const char*& phase,CaptureBreakdown* profile=nullptr){
        auto boundary=Clock::now();
        const auto record=[&](uint64_t CaptureBreakdown::*field) {
            if(!profile)return;
            const auto now=Clock::now();
            profile->*field=uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(now-boundary).count());
            boundary=now;
        };
        auto& r=resources();
        phase="capture item";
        need(GraphicsCaptureSession::IsSupported(),"WGC unsupported");
        auto factory=get_activation_factory<GraphicsCaptureItem,IGraphicsCaptureItemInterop>();
        GraphicsCaptureItem item{nullptr};check_hresult(factory->CreateForWindow(hwnd,guid_of<winrt::Windows::Graphics::Capture::IGraphicsCaptureItem>(),put_abi(item)));
        auto size=item.Size();
        const auto source=capture_source(hwnd,g,size.Width,size.Height);
        auto stable=[&]{return same(g,geometry(hwnd,pid))&&same(source,capture_source(hwnd,g,size.Width,size.Height));};
        need(stable(),"capture geometry changed before frame pool");
        record(&CaptureBreakdown::item_us);
        phase="D3D11 device";
        r.ensure_graphics();
        record(&CaptureBreakdown::device_us);
        auto& device=r.device;auto& context=r.context;auto& graphics=r.graphics;
        phase="frame pool";
        auto pool=Direct3D11CaptureFramePool::CreateFreeThreaded(graphics,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,size);
        Close<Direct3D11CaptureFramePool> pool_close{pool};
        auto wake=std::make_shared<Event>();need(wake->h!=nullptr,"capture event unavailable");
        auto arrived=pool.FrameArrived(auto_revoke,[wake](auto const&,auto const&){SetEvent(wake->h);});
        auto session=pool.CreateCaptureSession(item);Close<GraphicsCaptureSession> session_close{session};
        session.IsCursorCaptureEnabled(false);
        phase="first frame";
        session.StartCapture();
        record(&CaptureBreakdown::session_us);
        Direct3D11CaptureFrame frame{nullptr};
        auto deadline=Clock::now()+std::chrono::milliseconds(1500);
        while(Clock::now()<deadline){
            auto remaining=std::chrono::duration_cast<std::chrono::milliseconds>(deadline-Clock::now()).count();
            auto wait=WaitForSingleObject(wake->h,DWORD(std::clamp<long long>(remaining,1,100)));
            need(wait==WAIT_OBJECT_0||wait==WAIT_TIMEOUT,"capture wait failed");
            need(stable(),"capture scope or geometry changed");
            if(wait==WAIT_OBJECT_0){frame=pool.TryGetNextFrame();if(frame)break;}
        }
        need(bool(frame),"no frame within bounded wait");
        record(&CaptureBreakdown::first_frame_us);
        Close<Direct3D11CaptureFrame> frame_close{frame};
        // Allocation and visible content may differ. Copy only approved pixels.
        const auto content=frame.ContentSize();
        need(stable(),"capture changed before content validation");
        const bool visible_only=content.Width==g.w&&content.Height==g.h;
        need(visible_only||(content.Width==source.w&&content.Height==source.h),"frame content matches neither approved geometry");
        const Geometry& pixels_frame=visible_only?g:source;
        phase="texture readback";
        auto access=frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        com_ptr<ID3D11Texture2D> texture;check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D),texture.put_void()));
        D3D11_TEXTURE2D_DESC desc{};texture->GetDesc(&desc);
        need(desc.Width==uint32_t(source.w)&&desc.Height==uint32_t(source.h)&&desc.Format==DXGI_FORMAT_B8G8R8A8_UNORM&&desc.MipLevels==1&&desc.ArraySize==1&&desc.SampleDesc.Count==1,"unexpected frame texture");
        desc.Width=crop_w;desc.Height=crop_h;desc.Usage=D3D11_USAGE_STAGING;desc.BindFlags=0;desc.MiscFlags=0;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        com_ptr<ID3D11Texture2D> staging;check_hresult(device->CreateTexture2D(&desc,nullptr,staging.put()));
        const auto x=uint32_t(g.x-pixels_frame.x)+crop_x;
        const auto y=uint32_t(g.y-pixels_frame.y)+crop_y;
        need(uint64_t(x)+crop_w<=uint32_t(pixels_frame.w)&&uint64_t(y)+crop_h<=uint32_t(pixels_frame.h),"crop outside capture source");
        D3D11_BOX box{x,y,0,x+crop_w,y+crop_h,1};
        context->CopySubresourceRegion(staging.get(),0,0,0,0,texture.get(),0,&box);
        std::vector<uint8_t> pixels(size_t(crop_w)*crop_h*4);
        D3D11_MAPPED_SUBRESOURCE mapped{};check_hresult(context->Map(staging.get(),0,D3D11_MAP_READ,0,&mapped));
        {
            Mapped guard{context.get(),staging.get()};need(mapped.RowPitch>=crop_w*4,"invalid row pitch");
            for(uint32_t y=0;y<crop_h;y++)std::memcpy(pixels.data()+size_t(y)*crop_w*4,static_cast<const uint8_t*>(mapped.pData)+size_t(y)*mapped.RowPitch,size_t(crop_w)*4);
        }
        record(&CaptureBreakdown::readback_us);
        frame.Close();frame=nullptr;
        arrived.revoke();session.Close();session=nullptr;pool.Close();pool=nullptr;
        record(&CaptureBreakdown::teardown_us);
        need(stable(),"capture scope changed");
        return pixels;
}
}
static_assert(sizeof(wchar_t)==2,"Windows UTF16 ABI");
using OdNeedScaledOcr=int32_t(*)(const void*,uint32_t,uint32_t,const OdVisualWord*,uint32_t);
extern "C" const char* od_visual_ocr(uintptr_t handle,uint32_t pid,uint32_t crop_x,uint32_t crop_y,uint32_t crop_w,uint32_t crop_h,OdVisualWord* words,uint32_t cap,OdVisualInfo* info,uint8_t* frame_out,size_t frame_capacity,OdVisualWord* extra,uint32_t* extra_count,double* extra_angle,OdNeedScaledOcr need_scaled,const void* query_context) noexcept{
    const char* phase="initialization";
    try{
        need(words&&info&&cap>0&&cap<=512,"visual word output budget");
        *info={};
        auto start=Clock::now();
        Dpi dpi;
        HWND hwnd=reinterpret_cast<HWND>(handle);
        phase="scope";
        auto g=geometry(hwnd,pid);
        if(crop_w==0&&crop_h==0&&crop_x==0&&crop_y==0){crop_w=g.w;crop_h=g.h;}
        need(crop_w>0&&crop_h>0&&uint64_t(crop_x)+crop_w<=uint32_t(g.w)&&uint64_t(crop_y)+crop_h<=uint32_t(g.h),"crop outside approved frame");
        phase="worker resources";
        auto& r=resources();
        const bool graphics_reused=bool(r.graphics),ocr_reused=bool(r.ocr);
        auto pixels=capture_pixels(hwnd,pid,g,crop_x,crop_y,crop_w,crop_h,phase);
        auto captured=Clock::now();
        // Optional local-only copy of the precise pixels used by OCR.
        if(frame_out){need(pixels.size()<=frame_capacity,"OCR frame output budget");std::memcpy(frame_out,pixels.data(),pixels.size());}
        phase="local OCR";
        r.ensure_ocr();auto& engine=r.ocr;
        need(crop_w<=OcrEngine::MaxImageDimension()&&crop_h<=OcrEngine::MaxImageDimension(),"OCR dimension budget");
        auto recognize=[&](const std::vector<uint8_t>& data,uint32_t scale,OdVisualWord* output,uint32_t& count,double& angle){
            const uint32_t width=crop_w*scale,height=crop_h*scale;
            count=0;
            SoftwareBitmap image(BitmapPixelFormat::Bgra8,width,height,BitmapAlphaMode::Ignore);Close<SoftwareBitmap> image_close{image};
            DataWriter writer;writer.WriteBytes(array_view<const uint8_t>(data.data(),data.data()+data.size()));image.CopyFromBuffer(writer.DetachBuffer());
            auto recognized=engine.RecognizeAsync(image).get();
            const auto angle_ref=recognized.TextAngle();
            angle=angle_ref?angle_ref.Value():0.0;
            need(std::isfinite(angle)&&std::abs(angle)<=360.0,"invalid OCR text angle");
            // Bounded transient word metadata goes only to the local Rust
            // matcher. The broker never serializes the full OCR transcript.
            uint32_t line_index=0;
            for(auto const& line:recognized.Lines()){
                need(line_index<128,"OCR line budget");
                for(auto const& word:line.Words()){
                    need(count<cap,"OCR word budget");auto text=word.Text();auto r=word.BoundingRect();
                    need(text.size()>0&&text.size()<=256&&std::isfinite(r.X)&&std::isfinite(r.Y)&&std::isfinite(r.Width)&&std::isfinite(r.Height)&&r.Width>0&&r.Height>0&&r.X>=0&&r.Y>=0&&r.X+r.Width<=width&&r.Y+r.Height<=height,"invalid OCR word geometry or length");
                    auto left=uint32_t(std::floor(r.X)),top=uint32_t(std::floor(r.Y));
                    auto right=uint32_t(std::ceil(r.X+r.Width)),bottom=uint32_t(std::ceil(r.Y+r.Height));
                    need(right<=width&&bottom<=height&&right>left&&bottom>top,"OCR box outside frame");
                    auto& out=output[count++];out={};out.line=line_index;out.x=left/scale+crop_x;out.y=top/scale+crop_y;
                    out.w=(right+scale-1)/scale-left/scale;out.h=(bottom+scale-1)/scale-top/scale;
                    std::memcpy(out.text,text.c_str(),text.size()*sizeof(wchar_t));
                }
                ++line_index;
            }
        };
        uint32_t count=0;double text_angle=0;
        recognize(pixels,1,words,count,text_angle);
        // Native fusion or explicit frame-bound target proposals only.
        // Reuse this exact frame; the scaled temporary has its own bounded 1440p pixel budget.
        if(extra && extra_count && extra_angle && uint64_t(crop_w)*crop_h*4<=uint64_t(2560)*1440 &&
            2*crop_w<=OcrEngine::MaxImageDimension() && 2*crop_h<=OcrEngine::MaxImageDimension()){
            need(need_scaled&&query_context,"missing scaled OCR decision");
            const auto decision=need_scaled(query_context,uint32_t(g.w),uint32_t(g.h),words,count);
            need(decision==0||decision==1,"primary OCR metadata refused");
            *extra_count=0;*extra_angle=0;
            if(decision==1){
            std::vector<uint8_t> enlarged(pixels.size()*4);
            for(uint32_t y=0;y<2*crop_h;++y)for(uint32_t x=0;x<2*crop_w;++x)
                std::memcpy(&enlarged[(size_t(y)*2*crop_w+x)*4],&pixels[(size_t(y/2)*crop_w+x/2)*4],4);
            recognize(enlarged,2,extra,*extra_count,*extra_angle);
            }
        }
        need(same(g,geometry(hwnd,pid)),"visual scope or geometry changed during perception");
        auto finished=Clock::now();
        *info={g.x,g.y,uint32_t(g.w),uint32_t(g.h),count,uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(captured-start).count()),uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(finished-captured).count()),uint32_t(graphics_reused),uint32_t(ocr_reused),crop_x,crop_y,crop_w,crop_h,text_angle};
        return nullptr;
    }catch(const hresult_error& e){static thread_local char msg[200];std::snprintf(msg,sizeof(msg),"visual observation refused at %s (HRESULT 0x%08X)",phase,unsigned(e.code().value));return msg;}
    catch(const std::exception& e){static thread_local char msg[240];std::snprintf(msg,sizeof(msg),"visual observation refused at %s: %.130s",phase,e.what());return msg;}
    catch(...){return "visual observation failed";}
}


namespace {
// OS notifications are independent observations. Journal only the event
// type and local receipt time, never accessible text or object identifiers.
struct StateHint{uint32_t kind,reserved;uint64_t receipt_100ns;};
struct StateHints{
    HWND target;
    DWORD pid=0;
    Event stop,ready;
    std::thread worker;
    uint64_t count=0,legacy_count=0;
    StateHint* journal;
    uint32_t capacity;
    LARGE_INTEGER frequency{};
    std::atomic<bool> installed{false};
    inline static thread_local StateHints* active=nullptr;
    static void CALLBACK changed(HWINEVENTHOOK,DWORD kind,HWND hwnd,LONG object,LONG,DWORD,DWORD){
        auto h=active;
        if(!h||!hwnd||(object!=OBJID_CLIENT&&object!=OBJID_WINDOW))return;
        if(kind!=EVENT_OBJECT_STATECHANGE&&kind!=EVENT_OBJECT_SHOW&&kind!=EVENT_OBJECT_HIDE&&
           kind!=EVENT_OBJECT_VALUECHANGE&&kind!=EVENT_OBJECT_NAMECHANGE&&kind!=EVENT_OBJECT_FOCUS&&
           kind!=EVENT_OBJECT_SELECTION&&kind!=EVENT_OBJECT_SELECTIONADD&&kind!=EVENT_OBJECT_SELECTIONREMOVE)return;
        DWORD owner=0;
        if(!GetWindowThreadProcessId(hwnd,&owner)||owner!=h->pid||
           (hwnd!=h->target&&!IsChild(h->target,hwnd)))return;
        if(kind==EVENT_OBJECT_STATECHANGE&&hwnd==h->target&&object==OBJID_CLIENT)++h->legacy_count;
        const auto index=h->count++;
        if(index>=h->capacity)return;
        LARGE_INTEGER now{};
        if(QueryPerformanceCounter(&now)){
            auto f=h->frequency.QuadPart;
            h->journal[index]={kind,0,uint64_t(now.QuadPart/f*10000000+now.QuadPart%f*10000000/f)};
        }
    }
    StateHints(HWND h,StateHint* out,uint32_t cap):target(h),journal(out),capacity(cap){}
    void start(DWORD process){
        DWORD owner=0;
        need(GetWindowThreadProcessId(target,&owner)&&owner==process&&stop.h&&ready.h&&
             QueryPerformanceFrequency(&frequency)&&frequency.QuadPart>0,"state hint scope unavailable");
        pid=process;
        worker=std::thread([this]{
            active=this;
            auto hook=SetWinEventHook(EVENT_OBJECT_SHOW,EVENT_OBJECT_VALUECHANGE,nullptr,
                changed,pid,0,WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS);
            installed=hook!=nullptr;
            SetEvent(ready.h);
            if(hook){
                while(MsgWaitForMultipleObjects(1,&stop.h,FALSE,INFINITE,QS_ALLINPUT)==WAIT_OBJECT_0+1){
                    MSG msg{};
                    for(int i=0;i<64&&PeekMessageW(&msg,nullptr,0,0,PM_REMOVE);++i)DispatchMessageW(&msg);
                }
                UnhookWinEvent(hook);
            }
            active=nullptr;
        });
        need(WaitForSingleObject(ready.h,500)==WAIT_OBJECT_0&&installed,"state hint setup failed");
    }
    void finish(){if(worker.joinable()){SetEvent(stop.h);worker.join();}}
    ~StateHints(){finish();}
};
}
// A separately approved bounded continuous observation. The callback is
// synchronous and sees only packed pixels for the duration of the call.
// No WGC session, frame, or pixel buffer survives the request.
extern "C" {
struct OdWatchInfo{int32_t x,y;uint32_t w,h,frames,duplicates;uint64_t elapsed_us,setup_us,readback_p95_us,interval_100ns,gap_p95_us,gap_max_us,gaps_over_60hz,cpu_us,peak_working_set,first_sample_100ns,queued_pairs,callbacks,events,delayed_us,journal_count;};
typedef int (*OdFrameConsumer)(void*,uint32_t,uint32_t,const uint8_t*,size_t,uint64_t);
}
extern "C" const char* od_visual_watch(uintptr_t handle,uint32_t pid,uint32_t duration,uint32_t observe_events,OdFrameConsumer consume,void* state,OdWatchInfo* out,StateHint* journal,uint32_t journal_capacity) noexcept{
    const char* phase="scope";
    try{
        need(out&&consume&&state&&duration>=250&&duration<=10000,"invalid watch budget");
        *out={};auto started=Clock::now();
        Dpi dpi;HWND hwnd=reinterpret_cast<HWND>(handle);auto g=geometry(hwnd,pid);
        phase="resources";
        auto& r=resources();r.ensure_graphics();
        need(GraphicsCaptureSession::IsSupported(),"WGC unsupported");
        auto factory=get_activation_factory<GraphicsCaptureItem,IGraphicsCaptureItemInterop>();
        GraphicsCaptureItem item{nullptr};
        check_hresult(factory->CreateForWindow(hwnd,guid_of<winrt::Windows::Graphics::Capture::IGraphicsCaptureItem>(),put_abi(item)));
        auto size=item.Size();
        const auto source=capture_source(hwnd,g,size.Width,size.Height);
        auto stable=[&]{return same(g,geometry(hwnd,pid))&&same(source,capture_source(hwnd,g,size.Width,size.Height));};
        const auto offset_x=uint32_t(g.x-source.x),offset_y=uint32_t(g.y-source.y);
        const D3D11_BOX box{offset_x,offset_y,0,offset_x+uint32_t(g.w),offset_y+uint32_t(g.h),1};
        need(stable(),"watch geometry changed before frame pool");
        phase="session";
        auto pool=Direct3D11CaptureFramePool::CreateFreeThreaded(r.graphics,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,size);
        Close<Direct3D11CaptureFramePool> pool_close{pool};
        auto wake=std::make_shared<Event>();need(wake->h!=nullptr,"watch event unavailable");
        auto callbacks=std::make_shared<std::atomic<uint64_t>>(0);
        auto arrived=pool.FrameArrived(auto_revoke,[wake,callbacks](auto const&,auto const&){
            ++*callbacks;SetEvent(wake->h);
        });
        auto session=pool.CreateCaptureSession(item);Close<GraphicsCaptureSession> session_close{session};session.IsCursorCaptureEnabled(false);
        uint64_t interval_100ns=0;
        // Runtime capability check: old Windows keeps its original delivery cadence.
        if(winrt::Windows::Foundation::Metadata::ApiInformation::IsPropertyPresent(L"Windows.Graphics.Capture.GraphicsCaptureSession",L"MinUpdateInterval")){
            // SDK 22621 predates this projection. Query the published WinRT ABI
            // (Microsoft windows-rs Windows/Graphics/Capture, IGraphicsCaptureSession5).
            struct Span{INT64 duration;};
            struct __declspec(uuid("67C0EA62-1F85-5061-925A-239BE0AC09CB")) IntervalSession : ::IInspectable{
                virtual HRESULT STDMETHODCALLTYPE get_MinUpdateInterval(Span*)=0;
                virtual HRESULT STDMETHODCALLTYPE put_MinUpdateInterval(Span)=0;
            };
            auto control=session.as<IntervalSession>();
             // An 8 ms minimum skips alternate refreshes on a 144 Hz display.
            // Request a 5 ms floor, within the watch budget of 256 frames/s.
            check_hresult(control->put_MinUpdateInterval(Span{50000}));
            Span value{};check_hresult(control->get_MinUpdateInterval(&value));
            auto actual=value.duration;need(actual>0,"invalid capture interval");interval_100ns=uint64_t(actual);
        }
        D3D11_TEXTURE2D_DESC desc{};desc.Width=g.w;desc.Height=g.h;desc.MipLevels=1;desc.ArraySize=1;desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;desc.SampleDesc.Count=1;desc.Usage=D3D11_USAGE_STAGING;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        struct Pending{com_ptr<ID3D11Texture2D> staging;Clock::time_point start;uint64_t stamp;};
        Pending pending[2]{};
        for(auto& p:pending)check_hresult(r.device->CreateTexture2D(&desc,nullptr,p.staging.put()));
        uint64_t queued_pairs=0;
        LARGE_INTEGER frequency{};need(QueryPerformanceFrequency(&frequency)&&frequency.QuadPart>0,"QPC unavailable");
        std::vector<uint64_t> ages;ages.reserve(2560);
        need(journal&&journal_capacity<=512,"invalid event journal");
        StateHints hints(hwnd,journal,journal_capacity);
        if(observe_events)hints.start(pid);
        std::vector<uint8_t> pixels(size_t(g.w)*g.h*4);
        std::vector<uint64_t> times,gaps;times.reserve(2560);gaps.reserve(2560);
        auto cpu=[]()->uint64_t{
            FILETIME created,exited,kernel,user;
            if(!GetProcessTimes(GetCurrentProcess(),&created,&exited,&kernel,&user))return 0;
            auto ticks=[](FILETIME v){return (uint64_t(v.dwHighDateTime)<<32)|v.dwLowDateTime;};
            return (ticks(kernel)+ticks(user))/10;
        };
        auto cpu_start=cpu();
        need(stable(),"watch scope changed before capture");
        phase="start";
        session.StartCapture();
        auto begin=Clock::now(),deadline=begin+std::chrono::milliseconds(duration);
        long long previous=-1,first_stamp=-1;uint32_t frames=0,duplicates=0;
        bool stop_after_queue=false;
        while(!stop_after_queue && Clock::now()<deadline){
            phase="wait";
            auto left=std::chrono::duration_cast<std::chrono::milliseconds>(deadline-Clock::now()).count();
            auto wait=WaitForSingleObject(wake->h,DWORD(std::clamp<long long>(left,1,25)));
            need(wait==WAIT_OBJECT_0||wait==WAIT_TIMEOUT,"watch event wait failed");
            need(stable(),"watch scope or geometry changed");
            // Always drain available frames, even after a coalesced wakeup.
            // Submit queued GPU copies before mapping either slot. Never wait
            // for a second frame and never hold a WGC frame during CPU work.
            unsigned used=0;
            for(int i=0;i<2&&Clock::now()<deadline;i++){
                phase="frame";
                auto frame=pool.TryGetNextFrame();if(!frame)break;
                Close<Direct3D11CaptureFrame> close{frame};
                auto stamp=frame.SystemRelativeTime().count();
                need(stamp>=0&&stamp>=previous,"watch timestamp regressed");
                if(previous<0)first_stamp=stamp;
                // A repeated clock value is not evidence of identical pixels.
                // Compare every surface and count unique timestamps separately.
                if(stamp==previous)++duplicates;
                if(previous>=0)gaps.push_back(uint64_t(stamp-previous));
                previous=stamp;
                auto content=frame.ContentSize();need(content.Width==source.w&&content.Height==source.h,"watch frame geometry changed");
                need(frames+used<2560,"watch frame budget exceeded");
                LARGE_INTEGER now{};need(QueryPerformanceCounter(&now)!=0,"QPC unavailable");
                auto qpc=now.QuadPart/frequency.QuadPart*10000000+
                    now.QuadPart%frequency.QuadPart*10000000/frequency.QuadPart;
                ages.push_back(uint64_t(std::max<long long>(0,qpc-stamp))/10);
                auto copy_start=Clock::now();
                auto access=frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                com_ptr<ID3D11Texture2D> tex;check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D),tex.put_void()));
                D3D11_TEXTURE2D_DESC actual{};tex->GetDesc(&actual);
                need(actual.Width==uint32_t(source.w)&&actual.Height==uint32_t(source.h)&&actual.Format==desc.Format&&actual.MipLevels==1&&actual.ArraySize==1&&actual.SampleDesc.Count==1,"watch texture mismatch");
                phase="readback";
                // Copy only the exact approved visible rectangle.
                auto& slot=pending[used++];slot.stamp=uint64_t(stamp);slot.start=copy_start;
                r.context->CopySubresourceRegion(slot.staging.get(),0,0,0,0,tex.get(),0,&box);
            }
            if(used==2)++queued_pairs;
            for(unsigned i=0;i<used;++i){
                auto& staging=pending[i].staging;
                auto copy_start=pending[i].start;
                D3D11_MAPPED_SUBRESOURCE mapped{};check_hresult(r.context->Map(staging.get(),0,D3D11_MAP_READ,0,&mapped));
                // A tightly packed read-only mapping can be compared directly.
                // The synchronous consumer owns only its previous frame.
                {
                    Mapped guard{r.context.get(),staging.get()};need(mapped.RowPitch>=uint32_t(g.w*4),"watch row pitch");
                    auto bytes=static_cast<const uint8_t*>(mapped.pData);
                    if(mapped.RowPitch!=uint32_t(g.w*4)){
                        for(int y=0;y<g.h;y++)std::memcpy(pixels.data()+size_t(y)*g.w*4,static_cast<const uint8_t*>(mapped.pData)+size_t(y)*mapped.RowPitch,size_t(g.w)*4);
                        bytes=pixels.data();
                    }
                    times.push_back(uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-copy_start).count()));
                    need(stable(),"watch scope changed during readback");
                    phase="delta consumer";
                    const auto decision=consume(state,g.w,g.h,bytes,pixels.size(),pending[i].stamp);
                    need(decision==1||decision==2,"watch delta consumer refused frame");
                    // Finish samples already queued so their timestamp and
                    // readback accounting remains intact.
                    stop_after_queue=stop_after_queue||decision==2;
                }
                ++frames;
            }
        }
        auto end=Clock::now();
        hints.finish();
        phase="close";arrived.revoke();session.Close();session=nullptr;pool.Close();pool=nullptr;
        need(stable(),"watch scope changed before completion");
        need(frames>=1,"no observed frame");
        std::sort(times.begin(),times.end());std::sort(ages.begin(),ages.end());
        std::sort(gaps.begin(),gaps.end());
        // A gap can reflect static content or compositor scheduling, not necessarily loss.
        auto late=gaps.end()-std::upper_bound(gaps.begin(),gaps.end(),10000000ULL/60);
        auto cpu_end=cpu();
        PROCESS_MEMORY_COUNTERS mem{};
        auto peak=K32GetProcessMemoryInfo(GetCurrentProcess(),&mem,sizeof(mem))?mem.PeakWorkingSetSize:0;
        *out={g.x,g.y,uint32_t(g.w),uint32_t(g.h),frames,duplicates,
            uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(end-begin).count()),
            uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(begin-started).count()),times[(times.size()*95+99)/100-1],interval_100ns,
            gaps.empty()?0:gaps[(gaps.size()*95+99)/100-1]/10,gaps.empty()?0:gaps.back()/10,
            uint64_t(late),cpu_start&&cpu_end>=cpu_start?cpu_end-cpu_start:0,uint64_t(peak),uint64_t(first_stamp),
            queued_pairs,callbacks->load(),hints.legacy_count,ages[(ages.size()*95+99)/100-1],hints.count};
        return nullptr;
    }catch(const hresult_error& e){static thread_local char msg[200];std::snprintf(msg,sizeof(msg),"visual watch refused at %s (HRESULT 0x%08X)",phase,unsigned(e.code().value));return msg;}
    catch(const std::exception& e){static thread_local char msg[240];std::snprintf(msg,sizeof(msg),"visual watch refused at %s: %.130s",phase,e.what());return msg;}
    catch(...){return "visual watch failed";}
}


// Explicit resource preparation without inspecting any desktop pixels.
// Synthetic blank image forces the OCR runtime's lazy initialization.
// No capture session, window identity or user data survives preparation.
extern "C" const char* od_visual_prepare(uint64_t* graphics_us,uint64_t* ocr_us) noexcept{
    try{
        need(graphics_us&&ocr_us,"prepare output missing");
        auto start=Clock::now();auto& r=resources();r.ensure_graphics();
        auto ready=Clock::now();r.ensure_ocr();
        SoftwareBitmap image(BitmapPixelFormat::Bgra8,64,64,BitmapAlphaMode::Ignore);
        Close<SoftwareBitmap> close{image};
        std::vector<uint8_t> blank(64*64*4,255);
        DataWriter data;data.WriteBytes(array_view<const uint8_t>(blank.data(),blank.data()+blank.size()));image.CopyFromBuffer(data.DetachBuffer());
        auto result=r.ocr.RecognizeAsync(image).get();
        need(result.Lines().Size()==0,"synthetic warmup unexpectedly contains words");
        *graphics_us=uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(ready-start).count());
        *ocr_us=uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-ready).count());
        return nullptr;
    }catch(const hresult_error& e){static thread_local char msg[128];std::snprintf(msg,sizeof(msg),"visual prepare refused HRESULT 0x%08X",unsigned(e.code().value));return msg;}
    catch(...){return "visual prepare failed";}
}

extern "C" {
struct OdReferenceInfo{int32_t x,y;uint32_t w,h,crop_x,crop_y,crop_w,crop_h;uint64_t capture_us;CaptureBreakdown profile;};
}
// Only a local caller-supplied buffer; never serializes screen pixels.
extern "C" const char* od_visual_reference(uintptr_t handle,uint32_t pid,uint32_t cx,uint32_t cy,uint32_t cw,uint32_t ch,uint8_t* out,size_t capacity,OdReferenceInfo* info) noexcept{
    const char* phase="scope";
    try{
        need(info&&out,"reference output unavailable");*info={};
        auto start=Clock::now();Dpi dpi;HWND hwnd=reinterpret_cast<HWND>(handle);
        auto g=geometry(hwnd,pid);
        if(cx==0&&cy==0&&cw==0&&ch==0){cw=g.w;ch=g.h;}
        need(cw>0&&ch>0&&uint64_t(cx)+cw<=uint32_t(g.w)&&uint64_t(cy)+ch<=uint32_t(g.h)&&uint64_t(cw)*ch*4<=capacity,"reference crop outside frame");
        CaptureBreakdown profile{};
        auto pixels=capture_pixels(hwnd,pid,g,cx,cy,cw,ch,phase,&profile);
        need(same(g,geometry(hwnd,pid)),"reference scope changed");
        std::memcpy(out,pixels.data(),pixels.size());
        *info={g.x,g.y,uint32_t(g.w),uint32_t(g.h),cx,cy,cw,ch,uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count()),profile};
        return nullptr;
    }catch(const hresult_error& e){static thread_local char msg[180];std::snprintf(msg,sizeof(msg),"reference observation refused at %s (HRESULT 0x%08X)",phase,unsigned(e.code().value));return msg;}
    catch(const std::exception& e){static thread_local char msg[220];std::snprintf(msg,sizeof(msg),"reference observation refused at %s: %.120s",phase,e.what());return msg;}
    catch(...){return "reference observation failed";}
}


// Default client messages or explicit foreground SendInput. No cursor movement, focus takeover,
// non-client actions, keyboard, child windows or arbitrary window messages.
// This is intentionally a bounded pilot, not generic physical input.
extern "C" const char* od_visual_client_pointer(uintptr_t handle,uint32_t pid,int32_t sx,int32_t sy,uint32_t w,uint32_t h,int32_t x,int32_t y,int32_t wheel_delta,uint32_t drag,int32_t ex,int32_t ey,const uint16_t* text,uint32_t text_len,uint32_t foreground,uint64_t* dispatch) noexcept{
    const char* phase="scope";
    try{
        need(dispatch,"missing pointer output");
        need(wheel_delta>=-360&&wheel_delta<=360&&wheel_delta%120==0,"invalid wheel delta");
        need(drag<=1&&(!drag||wheel_delta==0),"invalid pointer operation");
        need(text_len<=64&&(!text_len||(text&&!drag&&wheel_delta==0)),"invalid text operation");
        for(uint32_t i=0;i<text_len;++i){
            auto u=text[i];
            need(u>=32 && (u<127 || u>159),"control character in visual text");
            if(IS_HIGH_SURROGATE(u)){
                ++i;
                need(i<text_len && IS_LOW_SURROGATE(text[i]),"unpaired visual surrogate");
            }else need(!IS_LOW_SURROGATE(u),"unpaired visual surrogate");
        }
        Dpi dpi;HWND hwnd=reinterpret_cast<HWND>(handle);
        Geometry approved{sx,sy,int32_t(w),int32_t(h)};
        POINT client{},logical_screen{};
        const auto target_context=GetWindowDpiAwarenessContext(hwnd);
        const auto target_monitor=MonitorFromWindow(hwnd,MONITOR_DEFAULTTONULL);
        const auto target_dpi_value=GetDpiForWindow(hwnd);
        need(target_context&&target_monitor&&target_dpi_value,"recipient DPI mapping unavailable");
        auto require_mapping_epoch=[&]{
            const auto context=GetWindowDpiAwarenessContext(hwnd);
            need(context&&AreDpiAwarenessContextsEqual(context,target_context)&&
                 GetDpiForWindow(hwnd)==target_dpi_value&&
                 MonitorFromWindow(hwnd,MONITOR_DEFAULTTONULL)==target_monitor,
                 "recipient DPI or monitor changed");
        };
        auto validate=[&](int32_t x,int32_t y){
            POINT screen{x,y};
            need(same(approved,geometry(hwnd,pid))&&IsWindowEnabled(hwnd),"visual click scope changed");
            need(x>=sx&&y>=sy&&int64_t(x)<int64_t(sx)+w&&int64_t(y)<int64_t(sy)+h,"visual click outside frame");
            need(WindowFromPoint(screen)==hwnd,"visual click not on approved client surface");
            // Capture geometry is physical. Targeted mouse messages must use
            // the receiving window\'s client coordinate space, not ours.
            require_mapping_epoch();
            const auto point_monitor=MonitorFromPoint(screen,MONITOR_DEFAULTTONULL);
            need(point_monitor!=nullptr,"physical point is outside active outputs");
            // ClientToScreen of the origin, with the outer PMv2 caller,
            // gives the physical origin. Convert both absolute points once
            // into the recipient's logical screen coordinates, then subtract.
            // ScreenToClient on an already converted point double-scales
            // DPI-unaware clients (observed on a 125% display).
            POINT origin{};
            need(ClientToScreen(hwnd,&origin)!=0,"physical client origin unavailable");
            logical_screen=screen;
            POINT logical_origin=origin;
            {
                // Windows' inverse mapping of the logical window origin
                // can fail from a differently aware thread. Both conversions
                // must occur in the receiver's DPI context.
                Dpi target_dpi(target_context);
                need(PhysicalToLogicalPointForPerMonitorDPI(hwnd,&logical_screen)!=0&&
                    PhysicalToLogicalPointForPerMonitorDPI(hwnd,&logical_origin)!=0,"physical to target logical mapping failed");
                const auto cx=int64_t(logical_screen.x)-logical_origin.x;
                const auto cy=int64_t(logical_screen.y)-logical_origin.y;
                need(cx>=0&&cy>=0&&cx<=32767&&cy<=32767,"visual click outside message coordinate range");
                client={LONG(cx),LONG(cy)};
                RECT r{};need(GetClientRect(hwnd,&r)!=0&&PtInRect(&r,client),"visual click outside client");
                POINT reported_origin{},reported_screen=client;
                need(ClientToScreen(hwnd,&reported_origin)!=0&&ClientToScreen(hwnd,&reported_screen)!=0&&
                    reported_origin.x==logical_origin.x&&reported_origin.y==logical_origin.y&&
                    reported_screen.x==logical_screen.x&&reported_screen.y==logical_screen.y,
                    "recipient client mapping mismatch");
                POINT roundtrip=logical_screen,origin_roundtrip=logical_origin;
                need(LogicalToPhysicalPointForPerMonitorDPI(hwnd,&roundtrip)!=0&&
                    LogicalToPhysicalPointForPerMonitorDPI(hwnd,&origin_roundtrip)!=0,"target logical to physical mapping failed");
                need(std::abs(int64_t(origin_roundtrip.x)-origin.x)<=2&&std::abs(int64_t(origin_roundtrip.y)-origin.y)<=2,
                    "visual client origin roundtrip mismatch");
                need(std::abs(int64_t(roundtrip.x)-x)<=2&&std::abs(int64_t(roundtrip.y)-y)<=2,"visual coordinate roundtrip mismatch");
            }
            require_mapping_epoch();
            POINT current_origin{};
            need(ClientToScreen(hwnd,&current_origin)!=0&&current_origin.x==origin.x&&current_origin.y==origin.y&&
                 MonitorFromPoint(screen,MONITOR_DEFAULTTONULL)==point_monitor,
                 "client origin or point output changed during mapping");
            need(!(GetAsyncKeyState(VK_LBUTTON)&0x8000)&&!(GetAsyncKeyState(VK_RBUTTON)&0x8000)&&!(GetAsyncKeyState(VK_SHIFT)&0x8000)&&!(GetAsyncKeyState(VK_CONTROL)&0x8000)&&!(GetAsyncKeyState(VK_MENU)&0x8000),"visual click concurrent user input");
        };
        validate(x,y);auto lparam=MAKELPARAM(client.x,client.y);DWORD_PTR reply=0;
        // Win32 translates mouse LPARAMs between the sender and recipient.
        // Send recipient-logical points from a matching thread context.
        auto mouse=[&](UINT msg,WPARAM flags,LPARAM point,UINT timeout){
            require_mapping_epoch();
            Dpi receiver(target_context);
            return SendMessageTimeoutW(hwnd,msg,flags,point,SMTO_ABORTIFHUNG|SMTO_BLOCK,timeout,&reply);
        };
        // Four bounded intermediate positions; validate the entire sampled path before mutation.
        POINT path[5]{};
        if(drag){
            need(ex>=sx&&ey>=sy&&int64_t(ex)<int64_t(sx)+w&&int64_t(ey)<int64_t(sy)+h,"drag destination outside frame");
            need(std::max(std::abs(int64_t(ex)-x),std::abs(int64_t(ey)-y))>=8,"drag endpoints too close");
            for(int i=0;i<5;++i){
                path[i]={LONG(int64_t(x)+(int64_t(ex)-x)*(i+1)/5),LONG(int64_t(y)+(int64_t(ey)-y)*(i+1)/5)};
                validate(path[i].x,path[i].y);
            }
            validate(x,y);
            need(MAKELPARAM(client.x,client.y)==lparam,"drag source mapping changed");
        }
        phase="dispatch";auto start=Clock::now();
        // Targeted messages are not equivalent to trusted hardware clicks.
        // If dispatch becomes uncertain, do not send a second click.
        if(foreground){
            // Opt-in only, never retry a targeted message with global input.
            // Refuse capture, modal loops, focus drift or a displaced cursor.
            need(foreground==1&&!text_len&&!drag,"unsupported foreground operation");
            GUITHREADINFO info{sizeof(GUITHREADINFO)};
            POINT cursor{};
            need(GetForegroundWindow()==hwnd&&GetGUIThreadInfo(0,&info)&&
                info.hwndActive==hwnd&&info.hwndFocus==hwnd&&!info.hwndCapture&&
                !(info.flags&(GUI_INMENUMODE|GUI_INMOVESIZE|GUI_POPUPMENUMODE|GUI_SYSTEMMENUMODE))&&
                GetCursorPos(&cursor)&&cursor.x==x&&cursor.y==y&&WindowFromPoint(cursor)==hwnd&&
                !(GetAsyncKeyState(VK_LWIN)&0x8000)&&!(GetAsyncKeyState(VK_RWIN)&0x8000)&&
                !(GetAsyncKeyState(VK_MBUTTON)&0x8000),"foreground pointer scope unavailable");
            INPUT events[2]{};
            events[0].type=events[1].type=INPUT_MOUSE;
            events[0].mi.dwFlags=wheel_delta?MOUSEEVENTF_WHEEL:MOUSEEVENTF_LEFTDOWN;
            events[0].mi.mouseData=DWORD(wheel_delta);
            events[1].mi.dwFlags=MOUSEEVENTF_LEFTUP;
            UINT count=wheel_delta?1:2;
            auto sent=SendInput(count,events,sizeof(INPUT));
            if(count==2&&sent==1)SendInput(1,&events[1],sizeof(INPUT)); // release only
            need(sent==count,"foreground input incomplete; outcome uncertain");
        }else if(text_len){
            // Never establish focus or redirect keyboard input to another HWND.
            // This is an explicit, already-focused custom Unicode client only.
            auto focused=[&]{
                GUITHREADINFO info{};info.cbSize=sizeof(info);
                DWORD owner=0;auto thread=GetWindowThreadProcessId(hwnd,&owner);
                need(thread&&owner==pid&&IsWindowUnicode(hwnd)&&GetForegroundWindow()==hwnd
                    &&GetGUIThreadInfo(thread,&info)&&info.hwndFocus==hwnd&&info.hwndActive==hwnd
                    &&!(info.flags&(GUI_INMENUMODE|GUI_INMOVESIZE|GUI_POPUPMENUMODE|GUI_SYSTEMMENUMODE)),
                    "visual type requires already-focused approved client");
            };
            focused();
            for(uint32_t i=0;i<text_len;++i){
                validate(x,y);focused();
                need(SendMessageTimeoutW(hwnd,WM_CHAR,WPARAM(text[i]),1,SMTO_ABORTIFHUNG|SMTO_BLOCK,25,&reply)!=0,
                    "visual text dispatch failed; outcome uncertain");
            }
            focused();
        }else if(drag){
            auto send=[&](UINT message,WPARAM flags,LPARAM point){
                need(mouse(message,flags,point,25)!=0,"visual drag dispatch failed; outcome uncertain");
            };
            try{
                send(WM_LBUTTONDOWN,MK_LBUTTON,lparam);
                for(auto const& pt:path){
                    validate(pt.x,pt.y);
                    send(WM_MOUSEMOVE,MK_LBUTTON,MAKELPARAM(client.x,client.y));
                }
                validate(ex,ey);
                send(WM_LBUTTONUP,0,MAKELPARAM(client.x,client.y));
            }catch(...){
                // Never release at a different target or retry the drag.
                // Best-effort cancellation only on the original owned HWND.
                DWORD owner=0;GetWindowThreadProcessId(hwnd,&owner);
                if(owner==pid)SendMessageTimeoutW(hwnd,WM_CANCELMODE,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,25,&reply);
                throw;
            }
        }else if(wheel_delta!=0){
            // WM_MOUSEWHEEL uses signed screen coordinates, unlike clicks.
            need(logical_screen.x>=-32768&&logical_screen.x<=32767&&logical_screen.y>=-32768&&logical_screen.y<=32767,"wheel screen point outside message range");
            need(mouse(WM_MOUSEWHEEL,MAKEWPARAM(0,short(wheel_delta)),MAKELPARAM(logical_screen.x,logical_screen.y),250)!=0,"visual wheel dispatch failed");
        }else{
            need(mouse(WM_LBUTTONDOWN,MK_LBUTTON,lparam,250)!=0,"visual button down failed");
            validate(x,y);need(MAKELPARAM(client.x,client.y)==lparam,"visual click client mapping changed");
            need(mouse(WM_LBUTTONUP,0,lparam,750)!=0,"visual button up failed; outcome uncertain");
        }
        *dispatch=uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count());
        phase="post-scope";
        require_mapping_epoch();
        need(same(approved,geometry(hwnd,pid)),"visual click scope changed after input");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[240];std::snprintf(msg,sizeof(msg),"visual client click refused or outcome uncertain (%s): %.150s",phase,e.what());return msg;}
    catch(...){return "visual client click failed or outcome uncertain";}
}


// Bring the chosen window to the front, as pictures and clicks need it there.
extern "C" const char* od_visual_front(uintptr_t handle,uint32_t pid) noexcept{
    try{
        HWND hwnd=reinterpret_cast<HWND>(handle);DWORD owner=0;GetWindowThreadProcessId(hwnd,&owner);
        need(IsWindow(hwnd)&&owner==pid&&IsWindowVisible(hwnd)&&!IsIconic(hwnd),"the window is not on screen");
        need(bring_front(hwnd),"the window could not be brought to the front");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[160];std::snprintf(msg,sizeof(msg),"%.150s",e.what());return msg;}
    catch(...){return "the window could not be brought to the front";}
}
// One real left click at a place that was just seen, inside the front window or a control
// of it. The pointer is put back. It reports that input was sent, never what it did.
extern "C" const char* od_visual_press(uintptr_t handle,uint32_t pid,int32_t sx,int32_t sy,uint32_t w,uint32_t h,int32_t x,int32_t y) noexcept{
    try{
        Dpi dpi;HWND hwnd=reinterpret_cast<HWND>(handle);
        Geometry approved{sx,sy,int32_t(w),int32_t(h)};
        POINT point{x,y},before{};
        need(same(approved,geometry(hwnd,pid))&&IsWindowEnabled(hwnd),"the window moved or cannot be used");
        need(x>=sx&&y>=sy&&int64_t(x)<int64_t(sx)+w&&int64_t(y)<int64_t(sy)+h,"the place is outside the window");
        HWND at=WindowFromPoint(point);
        need(at&&GetAncestor(at,GA_ROOT)==hwnd,"something else covers that place");
        DWORD owner=0;GetWindowThreadProcessId(at,&owner);need(owner==pid,"that place belongs to another program");
        LRESULT zone=0;DWORD_PTR hit=0;
        need(SendMessageTimeoutW(at,WM_NCHITTEST,0,MAKELPARAM(x,y),SMTO_ABORTIFHUNG|SMTO_BLOCK,200,&hit)!=0,"the window does not respond");zone=LRESULT(hit);
        need(zone==HTCLIENT,"that place is the frame of the window");
        for(int key:{VK_LBUTTON,VK_RBUTTON,VK_MBUTTON,VK_CONTROL,VK_MENU,VK_SHIFT,VK_LWIN,VK_RWIN})need(!(GetAsyncKeyState(key)&0x8000),"a key or mouse button is held down");
        need(GetCursorPos(&before)!=0,"the pointer is unavailable");
        const int left=GetSystemMetrics(SM_XVIRTUALSCREEN),top=GetSystemMetrics(SM_YVIRTUALSCREEN),wide=GetSystemMetrics(SM_CXVIRTUALSCREEN),high=GetSystemMetrics(SM_CYVIRTUALSCREEN);
        need(wide>1&&high>1,"the screen is unavailable");
        INPUT input[3]{};
        // Moving and clicking go as one, so that nothing comes in between.
        for(auto& one:input){one.type=INPUT_MOUSE;one.mi.dx=LONG((int64_t(x-left)*65536+wide/2)/wide);one.mi.dy=LONG((int64_t(y-top)*65536+high/2)/high);one.mi.dwFlags=MOUSEEVENTF_ABSOLUTE|MOUSEEVENTF_VIRTUALDESK|MOUSEEVENTF_MOVE;}
        input[1].mi.dwFlags|=MOUSEEVENTF_LEFTDOWN;input[2].mi.dwFlags|=MOUSEEVENTF_LEFTUP;
        UINT sent=SendInput(3,input,sizeof(INPUT));
        if(sent==2)SendInput(1,&input[2],sizeof(INPUT)); // release only
        Sleep(30);SetCursorPos(before.x,before.y);
        need(sent==3,"the click was not delivered completely");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[200];std::snprintf(msg,sizeof(msg),"no click: %.180s",e.what());return msg;}
    catch(...){return "the click failed; outcome uncertain";}
}

extern "C" {
struct OdReviewTextRegion {uint32_t line,x,y,w,h,matching_tokens;};
struct OdReviewTextToken {const uint16_t* units; size_t length;};
}

extern "C" int32_t od_review_text_regions(const uint8_t* data,size_t size,uint32_t w,uint32_t h,
    const OdReviewTextToken* tokens,uint32_t token_count,
    OdReviewTextRegion* output,uint32_t cap,uint32_t* count) noexcept{
    try{
        need(data&&output&&count&&cap>0&&cap<=512&&token_count<=8&&
            (token_count==0||tokens),"review OCR output budget");
        *count=0;
        need(w>0&&h>0&&w<=OcrEngine::MaxImageDimension()&&h<=OcrEngine::MaxImageDimension()&&
            uint64_t(w)*h<=1920*1080&&size==uint64_t(w)*h*4,"review OCR pixel budget");
        auto& r=resources();
        r.ensure_ocr();
        SoftwareBitmap image(BitmapPixelFormat::Bgra8,w,h,BitmapAlphaMode::Ignore);
        Close<SoftwareBitmap> close{image};
        DataWriter writer;
        writer.WriteBytes(array_view<const uint8_t>(data,data+size));
        image.CopyFromBuffer(writer.DetachBuffer());
        auto result=r.ocr.RecognizeAsync(image).get();
        const auto detected_angle=result.TextAngle();
        const double degrees=detected_angle?detected_angle.Value():0.0;
        // Review geometry supports near-horizontal text. The action matcher
        // uses its own OCR geometry and safety checks.
        if(!std::isfinite(degrees)||std::abs(degrees)>5.0)return -2;
        const double radians=degrees*(3.14159265358979323846/180.0);
        const double sine=std::sin(radians),cosine=std::cos(radians);
        const double cx=w/2.0,cy=h/2.0;
        uint32_t line_index=0;
        for(auto const& line:result.Lines()){
            for(auto const& word:line.Words()){
                if(*count==cap)return 1;
                const auto rect=word.BoundingRect();
                if(!std::isfinite(rect.X)||!std::isfinite(rect.Y)||!std::isfinite(rect.Width)||
                    !std::isfinite(rect.Height)||rect.X<0||rect.Y<0||rect.Width<=0||rect.Height<=0||
                    double(rect.X)+rect.Width>w||double(rect.Y)+rect.Height>h)continue;
                // WinRT word rectangles are expressed in unrotated image
                // coordinates. Project their corners around the frame center.
                double min_x=w,min_y=h,max_x=0,max_y=0;
                for(double px:{double(rect.X),double(rect.X)+rect.Width}){
                    for(double py:{double(rect.Y),double(rect.Y)+rect.Height}){
                        const double x=cx+(px-cx)*cosine-(py-cy)*sine;
                        const double y=cy+(px-cx)*sine+(py-cy)*cosine;
                        min_x=std::min(min_x,x);max_x=std::max(max_x,x);
                        min_y=std::min(min_y,y);max_y=std::max(max_y,y);
                    }
                }
                const auto x=uint32_t(std::floor(std::clamp(min_x,0.0,double(w))));
                const auto y=uint32_t(std::floor(std::clamp(min_y,0.0,double(h))));
                const auto right=uint32_t(std::ceil(std::clamp(max_x,0.0,double(w))));
                const auto bottom=uint32_t(std::ceil(std::clamp(max_y,0.0,double(h))));
                if(right<=x||bottom<=y)return 1;
                uint32_t mask=0;
                if(token_count){
                    const auto text=word.Text();
                    for(uint32_t i=0;i<token_count;++i){
                        if(text.size()==tokens[i].length){
                            if(std::memcmp(text.c_str(),tokens[i].units,tokens[i].length*sizeof(uint16_t))==0){
                                mask|=1u<<i;
                            }else if(CompareStringOrdinal(text.c_str(),int(text.size()),
                                reinterpret_cast<const wchar_t*>(tokens[i].units),int(tokens[i].length),TRUE)==CSTR_EQUAL){
                                mask|=1u<<(i+8);
                            }
                        }
                    }
                }
                output[(*count)++]={line_index,x,y,right-x,bottom-y,mask};
            }
            ++line_index;
        }
        return 0;
    }catch(...){return -1;}
}
