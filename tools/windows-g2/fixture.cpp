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
HANDLE changed_event=nullptr;
constexpr UINT FIXTURE_CHANGE_TARGET=WM_APP+17;
constexpr wchar_t TITLE[]=L"OpenDive disposable UIA fixture";
void need(bool ok,const char* msg){if(!ok)throw std::runtime_error(msg);}
void hr(HRESULT h,const char* msg){if(FAILED(h))throw std::runtime_error(std::string(msg)+" HRESULT "+std::to_string(static_cast<unsigned long>(h)));}
LRESULT CALLBACK proc(HWND w,UINT msg,WPARAM wp,LPARAM lp){
    static int count=0;
    // Test-fixture-only control of the target state; not a runtime action.
    if(msg==FIXTURE_CHANGE_TARGET){
        HWND target=GetDlgItem(w,BUTTON);
        SetWindowTextW(target,wp==1?L"Changed target":L"Count action");
        EnableWindow(target,wp!=2);ShowWindow(target,wp==3?SW_HIDE:SW_SHOW);
        return 1;
    }
    if(msg==WM_COMMAND&&LOWORD(wp)==BUTTON&&HIWORD(wp)==BN_CLICKED){
        SetWindowTextW(GetDlgItem(w,COUNTER),std::to_wstring(++count).c_str());
        if(changed_event)SetEvent(changed_event);return 0;
    }
    if(msg==WM_COMMAND&&changed_event&&((LOWORD(wp)==CHECK&&HIWORD(wp)==BN_CLICKED)||((LOWORD(wp)==SINGLE||LOWORD(wp)==MULTI)&&HIWORD(wp)==EN_CHANGE)))SetEvent(changed_event);
    if(msg==WM_DESTROY){PostQuitMessage(0);return 0;}
    return DefWindowProcW(w,msg,wp,lp);
}
int fixture(const wchar_t* event_name){
    changed_event=OpenEventW(EVENT_MODIFY_STATE,FALSE,event_name);need(changed_event!=nullptr,"open change event");
    HINSTANCE inst=GetModuleHandleW(nullptr);
    WNDCLASSW wc{};wc.lpfnWndProc=proc;wc.hInstance=inst;wc.lpszClassName=L"OpenDiveUIAFixtureClass";
    wc.hCursor=LoadCursor(nullptr,IDC_ARROW);wc.hbrBackground=reinterpret_cast<HBRUSH>(COLOR_WINDOW+1);
    need(RegisterClassW(&wc)!=0,"fixture class");
    HWND w=CreateWindowExW(0,wc.lpszClassName,TITLE,WS_OVERLAPPEDWINDOW,100,100,480,465,nullptr,nullptr,inst,nullptr);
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
    HWND list=add(L"LISTBOX",L"",WS_BORDER|WS_TABSTOP|LBS_NOTIFY,107,275,100);
    SendMessageW(list,LB_ADDSTRING,0,reinterpret_cast<LPARAM>(L"Alpha"));
    SendMessageW(list,LB_ADDSTRING,0,reinterpret_cast<LPARAM>(L"Beta"));
    SendMessageW(list,LB_SETCURSEL,0,0);
    ShowWindow(w,SW_SHOW);UpdateWindow(w);
    MSG msg{};while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    CloseHandle(changed_event);return 0;
}
struct Child{
    PROCESS_INFORMATION pi{};
    HANDLE event=nullptr;
    Child(){
        std::wstring event_name=L"Local\\OpenDiveG2-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
        event=CreateEventW(nullptr,FALSE,FALSE,event_name.c_str());need(event&&GetLastError()!=ERROR_ALREADY_EXISTS,"create unique change event");
        wchar_t exe[32768];DWORD n=GetModuleFileNameW(nullptr,exe,32768);need(n>0&&n<32768,"fixture exe");
        std::wstring cmd=L"\""+std::wstring(exe,n)+L"\" --fixture "+event_name;
        STARTUPINFOW si{};si.cb=sizeof(si);
        need(CreateProcessW(exe,cmd.data(),nullptr,nullptr,FALSE,0,nullptr,nullptr,&si,&pi)!=0,"spawn fixture");
    }
    ~Child(){if(pi.hProcess){TerminateProcess(pi.hProcess,0);WaitForSingleObject(pi.hProcess,3000);CloseHandle(pi.hProcess);}if(pi.hThread)CloseHandle(pi.hThread);if(event)CloseHandle(event);}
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
void verify(HWND w,const State& expected,HANDLE event,bool event_driven){
    if(!event_driven){
        for(int i=0;i<100;i++){if(equal(state(w),expected))return;Sleep(10);}
    }else{
        auto deadline=Clock::now()+std::chrono::seconds(1);
        while(true){
            if(equal(state(w),expected))return;
            auto left=std::chrono::duration_cast<std::chrono::milliseconds>(deadline-Clock::now()).count();
            if(left<=0)break;
            DWORD result=WaitForSingleObject(event,static_cast<DWORD>(left));
            if(result==WAIT_TIMEOUT)break;
            need(result==WAIT_OBJECT_0,"change event wait failed");
        }
        if(equal(state(w),expected))return;
    }
    throw std::runtime_error("independent fixture state mismatch");
}
struct ComInit{ComInit(){hr(CoInitializeEx(nullptr,COINIT_MULTITHREADED),"COM init");}~ComInit(){CoUninitialize();}};
class NativeSession{
    ComInit init;
    ComPtr<IUIAutomation> uia;
    HWND root;DWORD pid;HANDLE process;
public:
    NativeSession(HWND w,DWORD p,HANDLE proc):root(w),pid(p),process(proc){
        hr(CoCreateInstance(CLSID_CUIAutomation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(uia.GetAddressOf())),"create UIA");
        auto e=element(root);int observed=0;hr(e->get_CurrentProcessId(&observed),"root PID");need(static_cast<DWORD>(observed)==pid,"root PID mismatch");
    }
    ComPtr<IUIAutomationElement> element(HWND w){
        ComPtr<IUIAutomationElement> e;hr(uia->ElementFromHandle(w,e.GetAddressOf()),"element from handle");need(e.Get()!=nullptr,"missing element");return e;
    }
    ComPtr<IUIAutomationElement> select(int id,CONTROLTYPEID kind,DWORD expected_pid){
        need(expected_pid==pid&&WaitForSingleObject(process,0)==WAIT_TIMEOUT,"stale process");
        DWORD root_pid=0;GetWindowThreadProcessId(root,&root_pid);
        need(IsWindow(root)&&root_pid==pid,"stale root");
        HWND w=GetDlgItem(root,id);need(w&&IsWindow(w)&&GetParent(w)==root&&GetDlgCtrlID(w)==id,"stale control");
        need(IsWindowVisible(w)&&IsWindowEnabled(w),"hidden or disabled target");
        if(id==BUTTON||id==CHECK)need(read_text(w)==(id==BUTTON?L"Count action":L"Option"),"stale control label");
        DWORD actual=0;GetWindowThreadProcessId(w,&actual);need(actual==pid,"foreign HWND");
        auto e=element(w);int p=0;CONTROLTYPEID type=0;BOOL password=FALSE;
        hr(e->get_CurrentProcessId(&p),"control PID");hr(e->get_CurrentControlType(&type),"control type");
        hr(e->get_CurrentIsPassword(&password),"password state");
        BOOL enabled=FALSE;hr(e->get_CurrentIsEnabled(&enabled),"enabled state");
        need(static_cast<DWORD>(p)==pid&&type==kind&&!password&&id!=PASSWORD&&enabled,"control identity denied");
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
// Fixture-only optimization: exact known classic Win32 controls, never arbitrary
// windows or raw caller-supplied messages. No fallback/replay after dispatch.
class Win32Fast {
    HWND root;DWORD pid;HANDLE process;
    HWND handles[4]{};
    int ids[4]{BUTTON,CHECK,SINGLE,MULTI};
    HWND validate(int id,DWORD expected_pid){
        need(expected_pid==pid&&WaitForSingleObject(process,0)==WAIT_TIMEOUT,"stale process");
        int index=-1;for(int i=0;i<4;i++)if(ids[i]==id)index=i;
        need(index>=0,"unapproved control id");
        DWORD owner=0;GetWindowThreadProcessId(root,&owner);need(owner==pid&&IsWindow(root),"stale root");
        HWND w=GetDlgItem(root,id);
        need(w&&w==handles[index]&&IsWindow(w)&&GetParent(w)==root&&GetDlgCtrlID(w)==id,"stale control handle");
        GetWindowThreadProcessId(w,&owner);need(owner==pid,"foreign control");
        wchar_t cls[64]{};need(GetClassNameW(w,cls,64)>0,"class missing");
        LONG_PTR style=GetWindowLongPtrW(w,GWL_STYLE);
        need(IsWindowVisible(w)&&IsWindowEnabled(w),"disabled or hidden control");
        if(id==BUTTON||id==CHECK){
            need(std::wstring(cls)==L"Button"||std::wstring(cls)==L"BUTTON","unexpected button class");
            need((style&BS_TYPEMASK)==(id==BUTTON?BS_PUSHBUTTON:BS_AUTOCHECKBOX),"unexpected button style");
            need(read_text(w)==(id==BUTTON?L"Count action":L"Option"),"unexpected button label");
        }else{
            need(std::wstring(cls)==L"Edit"||std::wstring(cls)==L"EDIT","unexpected edit class");
            need(!(style&(ES_PASSWORD|ES_READONLY)),"protected edit");
            need(bool(style&ES_MULTILINE)==(id==MULTI),"unexpected edit style");
        }
        return w;
    }
    long long send(HWND w,UINT msg,LPARAM value){
        DWORD_PTR result=0;auto start=Clock::now();
        need(SendMessageTimeoutW(w,msg,0,value,SMTO_ABORTIFHUNG|SMTO_BLOCK,1000,&result)!=0,"native dispatch uncertain");
        auto elapsed=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
        if(msg==WM_SETTEXT)need(result!=0,"text dispatch failed");
        return elapsed;
    }
public:
    Win32Fast(HWND w,DWORD p,HANDLE proc):root(w),pid(p),process(proc){
        for(int i=0;i<4;i++)handles[i]=GetDlgItem(root,ids[i]);
        for(int i=0;i<4;i++)validate(ids[i],pid);
    }
    void reject_stale(){
        bool rejected=false;try{validate(BUTTON,pid^1);}catch(const std::exception&){rejected=true;}
        need(rejected,"stale PID accepted");
        rejected=false;try{validate(PASSWORD,pid);}catch(const std::exception&){rejected=true;}
        need(rejected,"password target accepted");
    }
    long long invoke(){return send(validate(BUTTON,pid),BM_CLICK,0);}
    long long toggle(bool expected){
        HWND w=validate(CHECK,pid);need(read_check(w)!=expected,"toggle precondition");
        need(validate(CHECK,pid)==w,"stale checkbox");
        return send(w,BM_CLICK,0);
    }
    long long set(int id,const std::wstring& text){
        need((id==SINGLE||id==MULTI)&&text.size()<=256,"unapproved text");
        return send(validate(id,pid),WM_SETTEXT,reinterpret_cast<LPARAM>(text.c_str()));
    }
};
int benchmark(const std::string& mode){
    Child child;HWND w=ready(child.pi.dwProcessId);NativeSession session(w,child.pi.dwProcessId,child.pi.hProcess);Win32Fast fast(w,child.pi.dwProcessId,child.pi.hProcess);
    bool native=mode=="win32_event",event_driven=mode!="uia_poll";
    State expected{L"0",L"",L"",false};verify(w,expected,child.event,event_driven);
    std::vector<long long> times,verified;
    for(int round=0;round<30;round++){
        session.reject_stale();fast.reject_stale();verify(w,expected,child.event,event_driven);
        for(int step=0;step<5;step++){
            ResetEvent(child.event);long long us=0;auto start=Clock::now();
            try{
                if(step==0){us=native?fast.invoke():session.invoke();expected.count=std::to_wstring(round+1);}
                if(step==1){us=native?fast.toggle(true):session.toggle(true);expected.checked=true;}
                if(step==2){expected.single=L"row-"+std::to_wstring(round);us=native?fast.set(SINGLE,expected.single):session.set(SINGLE,expected.single);}
                if(step==3){expected.multi=L"first "+std::to_wstring(round)+L"\r\nsecond";us=native?fast.set(MULTI,expected.multi):session.set(MULTI,expected.multi);}
                if(step==4){us=native?fast.toggle(false):session.toggle(false);expected.checked=false;}
                verify(w,expected,child.event,event_driven);
            }catch(const std::exception& e){
                std::cerr<<"G2_WINDOWS_FAILURE round="<<round<<" step="<<step<<" "<<e.what()<<std::endl;throw;
            }
            times.push_back(us);verified.push_back(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count());
            std::cout<<"G2_WINDOWS_TRIAL mode="<<mode<<" round="<<round<<" step="<<step<<" dispatch_us="<<us
                <<" verified_us="<<std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count()<<std::endl;
        }
    }
    // Exercise real identity changes on the SAME fixture HWND, not merely a
    // fabricated wrong PID. Both paths must refuse and the independent counter
    // and all other state must remain unchanged. Restore only via fixture IPC.
    auto change=[&](WPARAM value){DWORD_PTR result=0;need(SendMessageTimeoutW(w,FIXTURE_CHANGE_TARGET,value,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,1000,&result)!=0&&result==1,"fixture change failed");};
    for(WPARAM fault=1;fault<=3;fault++){
        change(fault);
        bool uia_denied=false,fast_denied=false;
        try{session.invoke();}catch(const std::exception&){uia_denied=true;}
        try{fast.invoke();}catch(const std::exception&){fast_denied=true;}
        change(0);
        need(uia_denied&&fast_denied,"changed target was accepted");
        verify(w,expected,child.event,event_driven);
        std::cout<<"G2_WINDOWS_TARGET_DENIAL mode="<<mode<<" fault="<<fault<<" uia=1 fast=1 oracle=unchanged"<<std::endl;
    }
    std::sort(times.begin(),times.end());std::sort(verified.begin(),verified.end());need(times.size()==150,"wrong trial count");
    std::cout<<"G2_WINDOWS_RESULT {\"trials\":150,\"verified\":150,\"operation_classes\":5,\"stale_pid_rejected\":30,\"dispatch_p95_us\":"<<times[142]
        <<",\"verified_p95_us\":"<<verified[142]<<",\"mode\":\""<<mode<<"\",\"persistent_uia_session\":true,\"scope\":\"disposable Win32 fixture only\"}"<<std::endl;return 0;
}
int wmain(int argc,wchar_t** argv){
    try{if(argc==3&&std::wstring(argv[1])==L"--fixture")return fixture(argv[2]);
        for(const auto* mode:{"uia_poll","uia_event","win32_event"})benchmark(mode);return 0;}
    catch(const std::exception& e){std::cerr<<"G2_WINDOWS_ERROR "<<e.what()<<std::endl;return 1;}
}
