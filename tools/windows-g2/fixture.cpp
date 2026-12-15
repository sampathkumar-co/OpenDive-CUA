// Native UIA COM experiment, only against a separately spawned disposable fixture.
// This is not the production desktop adapter or G2 qualification.
#define UNICODE
#define _UNICODE
#define NOMINMAX
#include <windows.h>
#include <UIAutomation.h>
#include <wrl/client.h>
#include <chrono>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>
#include <algorithm>
#include <cmath>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
constexpr int BUTTON=101,CHECK=102,SINGLE=103,MULTI=104,COUNTER=105,PASSWORD=106;
constexpr wchar_t TITLE[]=L"OpenDive disposable UIA fixture";
void need(bool ok,const char* msg){if(!ok)throw std::runtime_error(msg);}
void hr(HRESULT h,const char* msg){if(FAILED(h))throw std::runtime_error(std::string(msg)+" HRESULT "+std::to_string(static_cast<unsigned long>(h)));}
LRESULT CALLBACK proc(HWND w,UINT msg,WPARAM wp,LPARAM lp){
    static int count=0;
    if(msg==WM_COMMAND&&LOWORD(wp)==BUTTON&&HIWORD(wp)==BN_CLICKED){
        SetWindowTextW(GetDlgItem(w,COUNTER),std::to_wstring(++count).c_str());return 0;
    }
    if(msg==WM_DESTROY){PostQuitMessage(0);return 0;}
    return DefWindowProcW(w,msg,wp,lp);
}
int fixture(){
    HINSTANCE inst=GetModuleHandleW(nullptr);
    WNDCLASSW wc{};wc.lpfnWndProc=proc;wc.hInstance=inst;wc.lpszClassName=L"OpenDiveUIAFixtureClass";
    wc.hCursor=LoadCursor(nullptr,IDC_ARROW);wc.hbrBackground=reinterpret_cast<HBRUSH>(COLOR_WINDOW+1);
    need(RegisterClassW(&wc)!=0,"fixture class");
    HWND w=CreateWindowExW(0,wc.lpszClassName,TITLE,WS_OVERLAPPEDWINDOW,100,100,480,360,nullptr,nullptr,inst,nullptr);
    need(w!=nullptr,"fixture window");
    auto add=[&](const wchar_t* cls,const wchar_t* txt,DWORD style,int id,int y,int h){
        auto child=CreateWindowExW(0,cls,txt,WS_CHILD|WS_VISIBLE|style,20,y,400,h,w,
            reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)),inst,nullptr);
        need(child!=nullptr,"fixture control");return child;
    };
    add(L"BUTTON",L"Count action",BS_PUSHBUTTON|WS_TABSTOP,BUTTON,10,30);
    add(L"BUTTON",L"Option",BS_AUTOCHECKBOX|WS_TABSTOP,CHECK,45,30);
    add(L"EDIT",L"",WS_BORDER|WS_TABSTOP|ES_AUTOHSCROLL,SINGLE,80,30);
    add(L"EDIT",L"",WS_BORDER|WS_TABSTOP|ES_MULTILINE|ES_AUTOVSCROLL,MULTI,115,80);
    add(L"STATIC",L"0",SS_LEFT,COUNTER,200,30);
    add(L"EDIT",L"PRIVATE_WINDOWS_FIXTURE",WS_BORDER|ES_PASSWORD,PASSWORD,235,30);
    ShowWindow(w,SW_SHOW);UpdateWindow(w);
    MSG msg{};while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    return 0;
}
struct Child{
    PROCESS_INFORMATION pi{};
    Child(){
        wchar_t exe[32768];DWORD n=GetModuleFileNameW(nullptr,exe,32768);need(n>0&&n<32768,"fixture exe");
        std::wstring cmd=L"\""+std::wstring(exe,n)+L"\" --fixture";
        STARTUPINFOW si{};si.cb=sizeof(si);
        need(CreateProcessW(exe,cmd.data(),nullptr,nullptr,FALSE,0,nullptr,nullptr,&si,&pi)!=0,"spawn fixture");
    }
    ~Child(){if(pi.hProcess){TerminateProcess(pi.hProcess,0);WaitForSingleObject(pi.hProcess,3000);CloseHandle(pi.hProcess);}if(pi.hThread)CloseHandle(pi.hThread);}
};
struct Search{DWORD pid;HWND hwnd;};
BOOL CALLBACK search(HWND w,LPARAM p){
    auto* s=reinterpret_cast<Search*>(p);DWORD pid=0;GetWindowThreadProcessId(w,&pid);
    wchar_t title[128]{};GetWindowTextW(w,title,128);
    if(pid==s->pid&&IsWindowVisible(w)&&std::wstring(title)==TITLE){s->hwnd=w;return FALSE;}return TRUE;
}
HWND ready(DWORD pid){
    for(int i=0;i<100;i++){Search s{pid,nullptr};EnumWindows(search,reinterpret_cast<LPARAM>(&s));if(s.hwnd)return s.hwnd;Sleep(50);}
    throw std::runtime_error("fixture window not visible; interactive desktop unavailable");
}
std::wstring read_text(HWND w){
    wchar_t buf[1024]{};DWORD_PTR r=0;
    need(SendMessageTimeoutW(w,WM_GETTEXT,1024,reinterpret_cast<LPARAM>(buf),SMTO_ABORTIFHUNG|SMTO_BLOCK,1000,&r)!=0,"independent text read failed");
    need(r<1023,"text truncated");return std::wstring(buf);
}
bool read_check(HWND w){
    DWORD_PTR r=0;need(SendMessageTimeoutW(w,BM_GETCHECK,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,1000,&r)!=0,"independent check read failed");return r==BST_CHECKED;
}
struct State{std::wstring count,single,multi;bool checked;};
State state(HWND w){return {read_text(GetDlgItem(w,COUNTER)),read_text(GetDlgItem(w,SINGLE)),read_text(GetDlgItem(w,MULTI)),read_check(GetDlgItem(w,CHECK))};}
bool equal(const State& a,const State& b){return a.count==b.count&&a.single==b.single&&a.multi==b.multi&&a.checked==b.checked;}
void verify(HWND w,const State& expected){
    for(int i=0;i<100;i++){if(equal(state(w),expected))return;Sleep(10);}
    throw std::runtime_error("independent fixture state mismatch");
}
struct ComInit{ComInit(){hr(CoInitializeEx(nullptr,COINIT_MULTITHREADED),"COM init");}~ComInit(){CoUninitialize();}};
class NativeSession{
    ComInit init;
    ComPtr<IUIAutomation> uia;
    HWND root;DWORD pid;
public:
    NativeSession(HWND w,DWORD p):root(w),pid(p){
        hr(CoCreateInstance(CLSID_CUIAutomation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(uia.GetAddressOf())),"create UIA");
        auto e=element(root);int observed=0;hr(e->get_CurrentProcessId(&observed),"root PID");need(static_cast<DWORD>(observed)==pid,"root PID mismatch");
    }
    ComPtr<IUIAutomationElement> element(HWND w){
        ComPtr<IUIAutomationElement> e;hr(uia->ElementFromHandle(w,e.GetAddressOf()),"element from handle");need(e.Get()!=nullptr,"missing element");return e;
    }
    ComPtr<IUIAutomationElement> select(int id,CONTROLTYPEID kind,DWORD expected_pid){
        need(expected_pid==pid,"stale PID");
        HWND w=GetDlgItem(root,id);need(w&&IsWindow(w),"stale control");
        DWORD actual=0;GetWindowThreadProcessId(w,&actual);need(actual==pid,"foreign HWND");
        auto e=element(w);int p=0;CONTROLTYPEID type=0;BOOL password=FALSE;
        hr(e->get_CurrentProcessId(&p),"control PID");hr(e->get_CurrentControlType(&type),"control type");
        hr(e->get_CurrentIsPassword(&password),"password state");
        need(static_cast<DWORD>(p)==pid&&type==kind&&!password&&id!=PASSWORD,"control identity denied");
        return e;
    }
    template<class T> ComPtr<T> pattern(IUIAutomationElement* e,PATTERNID id){
        ComPtr<IUnknown> raw;hr(e->GetCurrentPattern(id,raw.GetAddressOf()),"get pattern");need(raw.Get()!=nullptr,"pattern unavailable");
        ComPtr<T> result;hr(raw.As(&result),"pattern interface");return result;
    }
    void same(IUIAutomationElement* e,int id,CONTROLTYPEID kind){
        auto fresh=select(id,kind,pid);BOOL same=FALSE;hr(uia->CompareElements(e,fresh.Get(),&same),"compare element");need(same,"stale UIA element");
    }
    void reject_stale(){
        bool rejected=false;try{select(BUTTON,UIA_ButtonControlTypeId,pid^1);}catch(const std::exception&){rejected=true;}
        need(rejected,"stale PID accepted");
    }
    long long invoke(){
        auto e=select(BUTTON,UIA_ButtonControlTypeId,pid);auto p=pattern<IUIAutomationInvokePattern>(e.Get(),UIA_InvokePatternId);same(e.Get(),BUTTON,UIA_ButtonControlTypeId);
        auto start=Clock::now();hr(p->Invoke(),"invoke");
        return std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
    }
    long long toggle(bool expected){
        auto e=select(CHECK,UIA_CheckBoxControlTypeId,pid);auto p=pattern<IUIAutomationTogglePattern>(e.Get(),UIA_TogglePatternId);
        ToggleState old{};hr(p->get_CurrentToggleState(&old),"toggle state");need(old==(expected?ToggleState_Off:ToggleState_On),"toggle precondition");
        same(e.Get(),CHECK,UIA_CheckBoxControlTypeId);auto start=Clock::now();hr(p->Toggle(),"toggle");
        return std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
    }
    long long set(int id,const std::wstring& text){
        auto e=select(id,UIA_EditControlTypeId,pid);auto p=pattern<IUIAutomationValuePattern>(e.Get(),UIA_ValuePatternId);
        BOOL ro=TRUE;hr(p->get_CurrentIsReadOnly(&ro),"readonly");need(!ro,"readonly control");
        same(e.Get(),id,UIA_EditControlTypeId);
        struct ValueString{BSTR value;explicit ValueString(const std::wstring& s):value(SysAllocStringLen(s.data(),static_cast<UINT>(s.size()))){need(value!=nullptr,"allocate BSTR");}~ValueString(){SysFreeString(value);}} value(text);
        auto start=Clock::now();hr(p->SetValue(value.value),"set value");
        return std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
    }
};
int benchmark(){
    Child child;HWND w=ready(child.pi.dwProcessId);NativeSession session(w,child.pi.dwProcessId);
    State expected{L"0",L"",L"",false};verify(w,expected);
    std::vector<long long> times;
    for(int round=0;round<30;round++){
        session.reject_stale();verify(w,expected);
        for(int step=0;step<5;step++){
            long long us=0;auto start=Clock::now();
            try{
                if(step==0){us=session.invoke();expected.count=std::to_wstring(round+1);}
                if(step==1){us=session.toggle(true);expected.checked=true;}
                if(step==2){expected.single=L"row-"+std::to_wstring(round);us=session.set(SINGLE,expected.single);}
                if(step==3){expected.multi=L"first "+std::to_wstring(round)+L"\r\nsecond";us=session.set(MULTI,expected.multi);}
                if(step==4){us=session.toggle(false);expected.checked=false;}
                verify(w,expected);
            }catch(const std::exception& e){
                std::cerr<<"G2_WINDOWS_FAILURE round="<<round<<" step="<<step<<" "<<e.what()<<std::endl;throw;
            }
            times.push_back(us);
            std::cout<<"G2_WINDOWS_TRIAL round="<<round<<" step="<<step<<" dispatch_us="<<us
                <<" verified_us="<<std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count()<<std::endl;
        }
    }
    std::sort(times.begin(),times.end());need(times.size()==150,"wrong trial count");
    std::cout<<"G2_WINDOWS_RESULT {\"trials\":150,\"verified\":150,\"operation_classes\":5,\"stale_pid_rejected\":30,\"dispatch_p95_us\":"<<times[142]
        <<",\"persistent_uia_session\":true,\"scope\":\"disposable Win32 fixture only\"}"<<std::endl;return 0;
}
int wmain(int argc,wchar_t** argv){
    try{return argc==2&&std::wstring(argv[1])==L"--fixture"?fixture():benchmark();}
    catch(const std::exception& e){std::cerr<<"G2_WINDOWS_ERROR "<<e.what()<<std::endl;return 1;}
}
