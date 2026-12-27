// Local OCR feasibility probe on our own in-memory GDI-rendered text.
// No user screenshots, network requests, input actions, or raw image files.
#define NOMINMAX
#include <windows.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Globalization.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>
#include <chrono>
#include <vector>
#include <algorithm>
#include <cstdio>
#include <stdexcept>
#include <string>
using namespace winrt;
using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Media::Ocr;
using namespace winrt::Windows::Storage::Streams;
using Clock=std::chrono::steady_clock;
void need(bool b,const char* why){if(!b)throw std::runtime_error(why);}
struct Canvas{
    HDC dc=nullptr;HBITMAP bitmap=nullptr;HGDIOBJ previous=nullptr;HFONT font=nullptr;HGDIOBJ old_font=nullptr;void* bits=nullptr;
    ~Canvas(){if(dc&&old_font)SelectObject(dc,old_font);if(dc&&previous)SelectObject(dc,previous);if(font)DeleteObject(font);if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);}
    void init(int w,int h){
        dc=CreateCompatibleDC(nullptr);need(dc!=nullptr,"create memory DC");
        BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);info.bmiHeader.biWidth=w;info.bmiHeader.biHeight=-h;info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
        bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&bits,nullptr,0);need(bitmap&&bits,"create memory image");
        previous=SelectObject(dc,bitmap);need(previous&&previous!=HGDI_ERROR,"select bitmap");
        font=CreateFontW(-36,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Segoe UI");need(font!=nullptr,"create font");
        old_font=SelectObject(dc,font);need(old_font&&old_font!=HGDI_ERROR,"select font");
    }
};
int main(){
    const char* phase="initialize";
    try{
        init_apartment(apartment_type::multi_threaded);
        phase="local English OCR engine";
        auto engine=OcrEngine::TryCreateFromLanguage(winrt::Windows::Globalization::Language(L"en-US"));
        need(bool(engine),"English OCR model unavailable");
        constexpr int W=960,H=540;
        need(OcrEngine::MaxImageDimension()>=W,"OCR image budget");
        Canvas c;c.init(W,H);
        const wchar_t* labels[]={L"Export",L"Search",L"Settings",L"Document",L"Cancel",L"Apply"};
        std::vector<long long> timings;
        unsigned success=0;
        // Fixed development trials. Randomized positions, not a blind holdout.
        for(unsigned i=0;i<24;i++){
            phase="render independent fixture";
            RECT whole{0,0,W,H};FillRect(c.dc,&whole,(HBRUSH)GetStockObject(WHITE_BRUSH));
            SetTextColor(c.dc,RGB(10,10,10));SetBkMode(c.dc,TRANSPARENT);
            const wchar_t* label=labels[i%6];
            int x=30+(i*79)%640,y=30+(i*53)%180;
            int count=i%3==0?2:i%3==1?1:0;
            if(count>=1)need(TextOutW(c.dc,x,y,label,int(wcslen(label)))!=0,"render label");
            if(count==2)need(TextOutW(c.dc,x,y+180,label,int(wcslen(label)))!=0,"render duplicate");
            need(TextOutW(c.dc,30,480,L"Other",5)!=0,"render distractor");
            GdiFlush();
            phase="in-memory bitmap and OCR";
            auto start=Clock::now();
            SoftwareBitmap image(BitmapPixelFormat::Bgra8,W,H,BitmapAlphaMode::Ignore);
            DataWriter writer;
            const auto* bytes=static_cast<const uint8_t*>(c.bits);
            writer.WriteBytes(array_view<const uint8_t>(bytes,bytes+size_t(W)*H*4));
            image.CopyFromBuffer(writer.DetachBuffer());
            auto result=engine.RecognizeAsync(image).get();
            unsigned matched=0;bool geometry=true;
            for(auto const& line:result.Lines()){
                for(auto const& word:line.Words()){
                    if(word.Text()!=hstring(label))continue;
                    ++matched;auto r=word.BoundingRect();
                    const double cx=r.X+r.Width/2,cy=r.Y+r.Height/2;
                    bool first=cx>=x&&cx<=x+240&&cy>=y&&cy<=y+50;
                    bool second=count==2&&cx>=x&&cx<=x+240&&cy>=y+180&&cy<=y+230;
                    geometry=geometry&&(first||second);
                }
            }
            auto us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();timings.push_back(us);
            bool ok=matched==unsigned(count)&&geometry;
            success+=ok;
            std::printf("G4_OCR_TRIAL seed=%u expected=%d recognized=%u geometry=%d verified=%d perception_us=%lld qualification=false\n",i,count,matched,geometry,ok,us);
        }
        std::sort(timings.begin(),timings.end());
        std::printf("G4_OCR_COMPONENT planned=24 verified=%u p95_us=%lld qualification=false real_screen_holdout=false raw_frame_files_retained=0\n",success,timings[(timings.size()*95+99)/100-1]);
        return success==24?0:1;
    }catch(const hresult_error& e){std::fprintf(stderr,"G4_OCR_BLOCKED phase=%s HRESULT=0x%08X %ls\n",phase,unsigned(e.code().value),e.message().c_str());return 1;}
    catch(const std::exception& e){std::fprintf(stderr,"G4_OCR_BLOCKED phase=%s %s\n",phase,e.what());return 1;}
}
