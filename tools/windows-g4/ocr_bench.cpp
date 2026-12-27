// Offline benchmark only: public screenshot pixels via stdin, no desktop
// capture or action capability. Persistent local Windows OCR engine.
#define NOMINMAX
#include <windows.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Globalization.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>
#include <fcntl.h>
#include <io.h>
#include <iostream>
#include <vector>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <string>
using namespace winrt;
using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Media::Ocr;
using namespace winrt::Windows::Storage::Streams;
using Clock=std::chrono::steady_clock;
std::string hex(const std::string& s){
    static constexpr char digits[]="0123456789abcdef";
    std::string out;out.reserve(s.size()*2);
    for(unsigned char c:s){out.push_back(digits[c>>4]);out.push_back(digits[c&15]);}return out;
}
int main(){
    _setmode(_fileno(stdin),_O_BINARY);
    try{
        init_apartment(apartment_type::multi_threaded);
        auto engine=OcrEngine::TryCreateFromLanguage(winrt::Windows::Globalization::Language(L"en-US"));
        if(!engine){std::cerr<<"local OCR unavailable\n";return 1;}
        while(true){
            uint32_t dims[2]{};
            if(!std::cin.read(reinterpret_cast<char*>(dims),sizeof(dims)))return std::cin.eof()&&std::cin.gcount()==0?0:2;
            auto w=dims[0],h=dims[1];auto n=uint64_t(w)*h;
            if(!w||!h||n>1920*1080||w>4096||h>4096||w>OcrEngine::MaxImageDimension()||h>OcrEngine::MaxImageDimension())return 3;
            std::vector<uint8_t> pixels(size_t(n)*4);
            if(!std::cin.read(reinterpret_cast<char*>(pixels.data()),pixels.size()))return 4;
            auto start=Clock::now();
            SoftwareBitmap image(BitmapPixelFormat::Bgra8,w,h,BitmapAlphaMode::Ignore);
            DataWriter data;data.WriteBytes(array_view<const uint8_t>(pixels.data(),pixels.data()+pixels.size()));image.CopyFromBuffer(data.DetachBuffer());
            auto recognized=engine.RecognizeAsync(image).get();
            std::string words;unsigned line=0,count=0;bool valid=true;
            for(auto const& l:recognized.Lines()){
                if(line>=128){valid=false;break;}
                for(auto const& word:l.Words()){
                    auto t=to_string(word.Text());auto r=word.BoundingRect();
                    if(++count>512||t.empty()||t.size()>256||!std::isfinite(r.X)||!std::isfinite(r.Y)||!std::isfinite(r.Width)||!std::isfinite(r.Height)||r.X<0||r.Y<0||r.Width<=0||r.Height<=0||r.X+r.Width>w||r.Y+r.Height>h){valid=false;break;}
                    auto x=uint32_t(std::floor(r.X)),y=uint32_t(std::floor(r.Y));
                    auto right=uint32_t(std::ceil(r.X+r.Width)),bottom=uint32_t(std::ceil(r.Y+r.Height));
                    if(!words.empty())words+=",";
                    words+="["+std::to_string(line)+",\""+hex(t)+"\","+std::to_string(x)+","+std::to_string(y)+","+std::to_string(right-x)+","+std::to_string(bottom-y)+"]";
                }
                if(!valid)break;++line;
            }
            auto us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
            image.Close();
            if(!valid)std::cout<<"{\"ok\":false,\"reason\":\"OCR metadata budget\",\"perception_us\":"<<us<<"}"<<std::endl;
            else std::cout<<"{\"ok\":true,\"perception_us\":"<<us<<",\"words\":["<<words<<"]}"<<std::endl;
        }
    }catch(const hresult_error& e){std::cerr<<"OCR HRESULT "<<std::hex<<unsigned(e.code().value)<<"\n";return 5;}
}
