// Optional Windows communications capture. No network, storage or action authority.
#include <windows.h>
#include <audioclient.h>
#include <mmdeviceapi.h>
#include <wrl/client.h>
#include <array>
#include <cwchar>
#include <cstdio>

#if defined(__IAudioEffectsManager_INTERFACE_DEFINED__) && defined(__IAcousticEchoCancellationControl_INTERFACE_DEFINED__)
namespace {
using Microsoft::WRL::ComPtr;
constexpr GUID echo_effect{0x6f64adbe,0x8211,0x11e2,{0x8c,0x70,0x2c,0x27,0xd7,0xf0,0x01,0xfa}};
constexpr UINT32 sample_rate=16000;

struct Failure { const char* step; HRESULT code; };
void check(const char* step,HRESULT hr) { if (FAILED(hr)) throw Failure{step,hr}; }
struct Apartment {
    Apartment(){check("COM",CoInitializeEx(nullptr,COINIT_MULTITHREADED));}
    ~Apartment(){CoUninitialize();}
};
template<typename T> struct TaskMemory {
    T* ptr=nullptr;
    ~TaskMemory(){CoTaskMemFree(ptr);}
};

bool echo_on(IAudioEffectsManager* manager) {
    TaskMemory<AUDIO_EFFECT> effects;
    UINT32 count=0;
    check("effects",manager->GetAudioEffects(&effects.ptr,&count));
    for (UINT32 i=0;i<count;++i)
        if (IsEqualGUID(effects.ptr[i].id,echo_effect) &&
            effects.ptr[i].state==AUDIO_EFFECT_STATE_ON) return true;
    return false;
}

int capture(bool probe) {
    Apartment apartment;
    ComPtr<IMMDeviceEnumerator> devices;
    check("endpoint enumerator",CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_INPROC_SERVER,
        IID_PPV_ARGS(&devices)));
    ComPtr<IMMDevice> microphone,render,media_render;
    check("communications microphone",devices->GetDefaultAudioEndpoint(eCapture,eCommunications,&microphone));
    check("default render endpoint",devices->GetDefaultAudioEndpoint(eRender,eConsole,&render));
    check("multimedia render endpoint",devices->GetDefaultAudioEndpoint(eRender,eMultimedia,&media_render));
    TaskMemory<wchar_t> render_id,media_id;
    check("render identity",render->GetId(&render_id.ptr));
    check("multimedia identity",media_render->GetId(&media_id.ptr));
    if (std::wcscmp(render_id.ptr,media_id.ptr)!=0) throw Failure{"split default playback endpoints",E_FAIL};

    ComPtr<IAudioClient2> client;
    check("communications activation",microphone->Activate(__uuidof(IAudioClient2),CLSCTX_INPROC_SERVER,
        nullptr,reinterpret_cast<void**>(client.GetAddressOf())));
    AudioClientProperties settings{};
    settings.cbSize=sizeof(settings);
    settings.eCategory=AudioCategory_Communications;
    check("communications properties",client->SetClientProperties(&settings));
    WAVEFORMATEX format{WAVE_FORMAT_PCM,1,sample_rate,sample_rate*2,2,16,0};
    check("shared capture format",client->Initialize(AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM|AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        1000000,0,&format,nullptr));

    ComPtr<IAcousticEchoCancellationControl> echo;
    check("AEC reference control",client->GetService(IID_PPV_ARGS(&echo)));
    check("AEC render reference",echo->SetEchoCancellationRenderEndpoint(render_id.ptr));
    ComPtr<IAudioEffectsManager> effects;
    check("AEC effects service",client->GetService(IID_PPV_ARGS(&effects)));
    if (!echo_on(effects.Get())) throw Failure{"AEC effect is not active",E_FAIL};
    if (probe) {
        std::puts("AEC_AVAILABLE capture_started=false");
        return 0;
    }
    const HANDLE sink=GetStdHandle(STD_OUTPUT_HANDLE);
    if (GetFileType(sink)!=FILE_TYPE_PIPE) throw Failure{"PCM sink must be a private pipe",E_INVALIDARG};

    ComPtr<IAudioCaptureClient> stream;
    check("capture service",client->GetService(IID_PPV_ARGS(&stream)));
    check("capture start",client->Start());
    std::fputs("AEC_READY\n",stderr);
    std::fflush(stderr);
    const ULONGLONG started=GetTickCount64();
    ULONGLONG last_effect=started;
    std::array<BYTE,sample_rate*2> silence{};
    while (GetTickCount64()-started<305000) {
        const ULONGLONG now=GetTickCount64();
        if (now-last_effect>=500) {
            if (!echo_on(effects.Get())) throw Failure{"AEC became inactive",E_FAIL};
            ComPtr<IMMDevice> current;
            check("active render",devices->GetDefaultAudioEndpoint(eRender,eConsole,&current));
            TaskMemory<wchar_t> current_id;
            check("active render identity",current->GetId(&current_id.ptr));
            if (std::wcscmp(current_id.ptr,render_id.ptr)!=0) throw Failure{"render endpoint changed",E_FAIL};
            last_effect=now;
        }
        UINT32 available=0;
        check("capture packet count",stream->GetNextPacketSize(&available));
        if (!available) { Sleep(4); continue; }
        BYTE* buffer=nullptr;
        DWORD flags=0;
        UINT32 frames=0;
        check("capture packet",stream->GetBuffer(&buffer,&frames,&flags,nullptr,nullptr));
        if (frames>sample_rate || (!buffer && !(flags&AUDCLNT_BUFFERFLAGS_SILENT))) {
            stream->ReleaseBuffer(frames);
            throw Failure{"invalid capture packet",E_FAIL};
        }
        DWORD written=0;
        const DWORD bytes=frames*2;
        const bool ok=WriteFile(sink,(flags&AUDCLNT_BUFFERFLAGS_SILENT)?silence.data():buffer,bytes,&written,nullptr);
        check("capture release",stream->ReleaseBuffer(frames));
        if (!ok || written!=bytes) break;
    }
    client->Stop();
    return 0;
}
}
#endif

extern "C" int od_aec_capture(int probe) noexcept {
#if defined(__IAudioEffectsManager_INTERFACE_DEFINED__) && defined(__IAcousticEchoCancellationControl_INTERFACE_DEFINED__)
    try {return capture(probe!=0);}
    catch (const Failure& error) {
        std::fprintf(stderr,"AEC_UNAVAILABLE %s (0x%08lX)\n",error.step,static_cast<unsigned long>(error.code));
        return 1;
    }
    catch (...) {std::fputs("AEC_UNAVAILABLE unexpected audio error\n",stderr);return 1;}
#else
    std::fputs("AEC_UNAVAILABLE SDK lacks Windows audio effect APIs\n",stderr);
    return 1;
#endif
}
