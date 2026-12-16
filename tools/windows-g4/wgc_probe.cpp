// Development-only WGC probe. Captures only its own freshly created
// disposable window, never the desktop or another application's pixels.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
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
static constexpr int W=1920,H=1080;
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
struct WindowGuard{HWND h=nullptr;~WindowGuard(){if(h)DestroyWindow(h);}};
struct EventGuard{HANDLE h=nullptr;~EventGuard(){if(h)CloseHandle(h);}};
struct Mapped{
    ID3D11DeviceContext* ctx;ID3D11Texture2D* tex;
    ~Mapped(){ctx->Unmap(tex,0);}
};
int main(){
    try{
        init_apartment(apartment_type::multi_threaded);
        require(GraphicsCaptureSession::IsSupported(),"WGC unsupported by hosted environment");
        WNDCLASSW cls{};cls.lpfnWndProc=paint;cls.hInstance=GetModuleHandleW(nullptr);cls.lpszClassName=L"OpenDiveG4WgcOwnedProbe";
        require(RegisterClassW(&cls)!=0,"register probe class");
        WindowGuard window{CreateWindowExW(WS_EX_TOOLWINDOW,cls.lpszClassName,L"OpenDive disposable WGC probe",WS_POPUP|WS_VISIBLE,0,0,W,H,nullptr,nullptr,cls.hInstance,nullptr)};
        require(window.h!=nullptr,"create probe window");
        ShowWindow(window.h,SW_SHOW);SetForegroundWindow(window.h);UpdateWindow(window.h);
        DWORD pid=0,affinity=0;GetWindowThreadProcessId(window.h,&pid);
        require(pid==GetCurrentProcessId()&&GetWindowDisplayAffinity(window.h,&affinity)&&affinity==WDA_NONE,"capture ownership or protection check failed");
        // No monitor fallback. Explicitly select the known, owned HWND.
        auto factory=get_activation_factory<GraphicsCaptureItem,IGraphicsCaptureItemInterop>();
        GraphicsCaptureItem item{nullptr};
        check_hresult(factory->CreateForWindow(window.h,guid_of<GraphicsCaptureItem>(),put_abi(item)));
        auto size=item.Size();
        require(size.Width==W&&size.Height==H,"capture item is not exactly 1920x1080");
        com_ptr<ID3D11Device> device;com_ptr<ID3D11DeviceContext> context;
        D3D_FEATURE_LEVEL level{};
        HRESULT hr=D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,device.put(),&level,context.put());
        bool hardware=SUCCEEDED(hr);
        if(!hardware){
            device=nullptr;context=nullptr;
            check_hresult(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_WARP,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,device.put(),&level,context.put()));
        }
        auto dxgi=device.as<IDXGIDevice>();com_ptr<::IInspectable> inspectable;
        check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(),inspectable.put()));
        auto graphics=inspectable.as<IDirect3DDevice>();
        auto pool=Direct3D11CaptureFramePool::CreateFreeThreaded(graphics,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,size);
        // The event only wakes the consumer; no frame or HWND is accessed on
        // the callback thread. Shared ownership keeps HANDLE lifetime safe.
        auto signal=std::make_shared<EventGuard>();signal->h=CreateEventW(nullptr,FALSE,FALSE,nullptr);
        require(signal->h!=nullptr,"create capture wake event");
        auto arrived=pool.FrameArrived(auto_revoke,[signal](auto const&,auto const&){SetEvent(signal->h);});
        auto session=pool.CreateCaptureSession(item);
        session.IsCursorCaptureEnabled(false);
        D3D11_TEXTURE2D_DESC desc{};desc.Width=W;desc.Height=H;desc.MipLevels=1;desc.ArraySize=1;desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;desc.SampleDesc.Count=1;desc.Usage=D3D11_USAGE_STAGING;desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        com_ptr<ID3D11Texture2D> staging;check_hresult(device->CreateTexture2D(&desc,nullptr,staging.put()));
        // Two WGC frames + one staging buffer; no files, full-frame readback
        // exactly once per consumed frame. Every frame timestamp is counted.
        std::vector<uint8_t> rgb(size_t(W)*H*3);
        std::vector<long long> copy_us;copy_us.reserve(512);
        session.StartCapture();
        const auto start=Clock::now();auto next_paint=start;
        long long previous=-1;unsigned frames=0,color_changes=0;int last=-1;
        while(Clock::now()-start<std::chrono::seconds(4)){
            MSG msg;while(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){TranslateMessage(&msg);DispatchMessageW(&msg);}
            auto now=Clock::now();
            if(now>=next_paint){++tick;InvalidateRect(window.h,nullptr,FALSE);UpdateWindow(window.h);next_paint=now+std::chrono::milliseconds(10);}
            require(IsWindow(window.h)&&!IsIconic(window.h),"probe window no longer usable");
            DWORD current=0;GetWindowThreadProcessId(window.h,&current);
            require(current==pid&&GetWindowDisplayAffinity(window.h,&affinity)&&affinity==WDA_NONE,"capture scope changed");
            DWORD wait=MsgWaitForMultipleObjects(1,&signal->h,FALSE,5,QS_ALLINPUT);
            require(wait!=WAIT_FAILED,"capture event wait failed");
            if(wait!=WAIT_OBJECT_0)continue;
            // Drain at most two entries (the bounded pool capacity).
            for(int i=0;i<2;i++){
                auto frame=pool.TryGetNextFrame();if(!frame)break;
                auto content=frame.ContentSize();require(content.Width==W&&content.Height==H,"frame geometry changed");
                auto timestamp=frame.SystemRelativeTime().count();
                require(timestamp>previous,"nonmonotonic frame timestamp");previous=timestamp;
                auto begin=Clock::now();
                auto access=frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                com_ptr<ID3D11Texture2D> texture;check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D),texture.put_void()));
                D3D11_TEXTURE2D_DESC actual{};texture->GetDesc(&actual);
                require(actual.Width==W&&actual.Height==H&&actual.Format==desc.Format&&actual.ArraySize==1&&actual.MipLevels==1,"unexpected WGC texture");
                context->CopyResource(staging.get(),texture.get());
                D3D11_MAPPED_SUBRESOURCE mapped{};check_hresult(context->Map(staging.get(),0,D3D11_MAP_READ,0,&mapped));
                {
                    Mapped guard{context.get(),staging.get()};require(mapped.RowPitch>=W*4,"invalid row pitch");
                    for(int y=0;y<H;y++){
                        auto* src=static_cast<const uint8_t*>(mapped.pData)+size_t(y)*mapped.RowPitch;
                        auto* dst=rgb.data()+size_t(y)*W*3;
                        for(int x=0;x<W;x++){dst[x*3]=src[x*4+2];dst[x*3+1]=src[x*4+1];dst[x*3+2]=src[x*4];}
                    }
                }
                size_t center=(size_t(H/2)*W+W/2)*3;
                // The known G/B channels distinguish the fixture from blank
                // or unrelated screen content. Do not store actual frames.
                require(rgb[center+1]==70&&rgb[center+2]==120&&rgb[center]>=32&&rgb[center]<=221,"capture pixel oracle mismatch");
                if(last>=0&&rgb[center]!=last)++color_changes;
                last=rgb[center];++frames;
                copy_us.push_back(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-begin).count());
                frame.Close();
            }
        }
        double seconds=std::chrono::duration<double>(Clock::now()-start).count();
        arrived.revoke();session.Close();pool.Close();
        require(frames>=2&&color_changes>0,"no verified changing capture frames");
        std::sort(copy_us.begin(),copy_us.end());
        auto p95=copy_us[(copy_us.size()*95+99)/100-1];
        std::printf("G4_WGC_PROBE {\"width\":1920,\"height\":1080,\"frames\":%u,\"seconds\":%.6f,\"consumed_fps\":%.3f,\"copy_p95_us\":%lld,\"changed_center_samples\":%u,\"hardware_device\":%s,\"raw_frame_files_retained\":0,\"qualification\":false}\n",frames,seconds,frames/seconds,p95,color_changes,hardware?"true":"false");
        return 0;
    }catch(const hresult_error& e){std::fprintf(stderr,"G4_WGC_BLOCKED HRESULT=0x%08X %ls\n",unsigned(e.code().value),e.message().c_str());return 1;}
    catch(const std::exception& e){std::fprintf(stderr,"G4_WGC_BLOCKED %s\n",e.what());return 1;}
}
