// Typed UIA adapter. Runs only in the supervised desktop worker.
// No arbitrary selectors, commands, global keyboard, coordinates, or replay.
#define NOMINMAX
#include <windows.h>
#include <UIAutomation.h>
#include <wrl/client.h>
#include <vector>
#include <string>
#include <algorithm>
#include <stdexcept>
#include <chrono>
#include <cstring>
#include <cstdint>
#include <cstdio>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
extern "C" {
struct OdNode { int32_t runtime[32],n,role,flags; uint16_t name[257],id[257],value[2049]; };
}
static_assert(sizeof(wchar_t)==2,"UTF16 Windows ABI");
void need(bool b,const char* message){if(!b)throw std::runtime_error(message);}
void hr(HRESULT h,const char* m){need(SUCCEEDED(h),m);}
struct Session {
    ComPtr<IUIAutomation> uia;
    Session(){hr(CoInitializeEx(nullptr,COINIT_MULTITHREADED),"UIA COM init failed");
        try{hr(CoCreateInstance(__uuidof(CUIAutomation),nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(uia.GetAddressOf())),"UIA unavailable");}
        catch(...){CoUninitialize();throw;}}
    ~Session(){uia.Reset();CoUninitialize();}
};
Session& session(){static thread_local Session s;return s;}
template<class T> ComPtr<T> pattern(IUIAutomationElement* e,int id){
    ComPtr<IUnknown> raw; if(FAILED(e->GetCurrentPattern(id,raw.GetAddressOf()))||!raw)return {};
    ComPtr<T> out;if(FAILED(raw.As(&out)))return {};return out;
}
template<size_t N> void copy_bstr(uint16_t (&out)[N],BSTR v){
    UINT n=SysStringLen(v);need(n<N,"UIA text budget exceeded");
    if(n){need(std::find(v,v+n,L'\0')==v+n,"UIA embedded NUL");std::memcpy(out,v,n*2);}
    out[n]=0;
}
struct Bstr{BSTR p=nullptr;~Bstr(){SysFreeString(p);}};
struct Array{SAFEARRAY* p=nullptr;~Array(){if(p)SafeArrayDestroy(p);}};
bool role_ok(int t){return t==50000||t==50002||t==50004||t==50007||t==50011||t==50013||t==50019||t==50020||t==50029;}
bool node(IUIAutomationElement* e,DWORD pid,OdNode& n,bool with_value){
    int p=0,t=0;BOOL password=TRUE,off=TRUE,enabled=FALSE;
    hr(e->get_CurrentProcessId(&p),"UIA PID query");
    if(DWORD(p)!=pid)return false;
    hr(e->get_CurrentControlType(&t),"UIA type query");if(!role_ok(t))return false;
    hr(e->get_CurrentIsPassword(&password),"UIA password query");if(password)return false;
    hr(e->get_CurrentIsOffscreen(&off),"UIA visibility query");if(off)return false;
    hr(e->get_CurrentIsEnabled(&enabled),"UIA enabled query");if(!enabled)return false;
    n={};n.role=t;n.flags=1;
    Array a;hr(e->GetRuntimeId(&a.p),"UIA runtime ID");need(a.p&&SafeArrayGetDim(a.p)==1,"bad UIA runtime ID");
    LONG lo=0,hi=-1;hr(SafeArrayGetLBound(a.p,1,&lo),"runtime lower bound");hr(SafeArrayGetUBound(a.p,1,&hi),"runtime upper bound");
    need(hi>=lo&&int64_t(hi)-lo<32,"runtime ID budget");n.n=hi-lo+1;
    for(LONG j=lo;j<=hi;++j)hr(SafeArrayGetElement(a.p,&j,&n.runtime[j-lo]),"runtime ID item");
    Bstr name,id;hr(e->get_CurrentName(&name.p),"UIA name");hr(e->get_CurrentAutomationId(&id.p),"UIA automation ID");
    copy_bstr(n.name,name.p);copy_bstr(n.id,id.p);
    if(with_value){
        if(t==50004){auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId);if(v){BOOL ro=TRUE;hr(v->get_CurrentIsReadOnly(&ro),"UIA read-only");if(!ro){Bstr value;hr(v->get_CurrentValue(&value.p),"UIA value");copy_bstr(n.value,value.p);n.flags|=2;}}}
        else if(t==50002){auto v=pattern<IUIAutomationTogglePattern>(e,UIA_TogglePatternId);if(v){ToggleState state;hr(v->get_CurrentToggleState(&state),"UIA toggle state");if(state==ToggleState_On||state==ToggleState_Off){n.value[0]=state==ToggleState_On?'1':'0';n.flags|=4;}}}
        else if(t==50020){std::memcpy(n.value,n.name,sizeof(n.name));n.flags|=8;}
        if(t==50007||t==50013||t==50019||t==50029){auto p=pattern<IUIAutomationSelectionItemPattern>(e,UIA_SelectionItemPatternId);if(p){BOOL selected=FALSE;hr(p->get_CurrentIsSelected(&selected),"selection state");n.value[0]=selected?'1':'0';n.flags|=32;}}
        if(t==50000||t==50011){if(pattern<IUIAutomationInvokePattern>(e,UIA_InvokePatternId))n.flags|=16;}
    }
    return true;
}
bool identity(const OdNode& a,const OdNode& b){
    return a.n==b.n&&a.role==b.role&&std::equal(a.runtime,a.runtime+a.n,b.runtime)&&
        std::memcmp(a.name,b.name,sizeof(a.name))==0&&std::memcmp(a.id,b.id,sizeof(a.id))==0;
}
struct Item{ComPtr<IUIAutomationElement> e;OdNode n;};
std::vector<Item> scan(HWND h,DWORD pid,bool values){
    DWORD owner=0;GetWindowThreadProcessId(h,&owner);
    need(IsWindow(h)&&IsWindowVisible(h)&&owner==pid,"UIA stale root");
    auto& u=session().uia;ComPtr<IUIAutomationElement> root;hr(u->ElementFromHandle(h,root.GetAddressOf()),"UIA root");
    need(bool(root),"UIA missing root");int p=0;hr(root->get_CurrentProcessId(&p),"root PID");need(DWORD(p)==pid,"foreign UIA root");
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"UIA walker");
    std::vector<std::pair<ComPtr<IUIAutomationElement>,int>> queue;queue.push_back({root,0});
    std::vector<Item> out;
    for(size_t i=0;i<queue.size();++i){
        auto current=queue[i].first;int depth=queue[i].second;
        int cp=0;hr(current->get_CurrentProcessId(&cp),"UIA scope PID");
        if(DWORD(cp)!=pid)continue; // no foreign-process subtree
        OdNode n{};if(i&&node(current.Get(),pid,n,values)){need(out.size()<64,"UIA result budget");out.push_back({current,n});}
        ComPtr<IUIAutomationElement> child;hr(walker->GetFirstChildElement(current.Get(),child.GetAddressOf()),"UIA child enumeration");
        while(child){
            need(depth<12&&queue.size()<256,"UIA tree incomplete");
            queue.push_back({child,depth+1});
            ComPtr<IUIAutomationElement> next;hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"UIA sibling enumeration");child=next;
        }
    }
    return out;
}
Item exact_from(const std::vector<Item>& v,DWORD pid,const OdNode& target){
    Item result{};int count=0;
    for(auto& x:v)if(identity(x.n,target)){result=x;++count;}
    need(count==1,"UIA target stale or ambiguous");
    need(node(result.e.Get(),pid,result.n,true)&&identity(result.n,target),"UIA target changed");
    return result;
}
Item exact(HWND root,DWORD pid,const OdNode& target){return exact_from(scan(root,pid,false),pid,target);}
void fresh_from(const std::vector<Item>& v,DWORD pid,const Item& old,const OdNode& target){
    auto x=exact_from(v,pid,target);BOOL same=FALSE;
    hr(session().uia->CompareElements(old.e.Get(),x.e.Get(),&same),"UIA comparison failed");need(same,"UIA target replaced");
}
// The initial bounded scan established a unique UIA identity. For native HWND
// elements, fresh membership can be checked via the actual child HWND without
// enumerating unrelated controls. Virtual/provider-only elements still scan.
bool native_fresh(HWND root,DWORD pid,const Item& old,const OdNode& target){
    UIA_HWND native=nullptr;
    if(FAILED(old.e->get_CurrentNativeWindowHandle(&native))||!native)return false;
    HWND h=reinterpret_cast<HWND>(native);
    DWORD owner=0;GetWindowThreadProcessId(h,&owner);
    if(!IsWindow(h)||!IsChild(root,h)||GetAncestor(h,GA_ROOT)!=root||owner!=pid)return false;
    ComPtr<IUIAutomationElement> current;
    hr(session().uia->ElementFromHandle(h,current.GetAddressOf()),"fresh HWND UIA element");
    need(bool(current),"missing fresh HWND UIA element");
    BOOL same=FALSE;hr(session().uia->CompareElements(old.e.Get(),current.Get(),&same),"fresh HWND comparison");
    if(!same)return false; // native handle may refer to a virtual element's container
    OdNode state{};
    need(node(current.Get(),pid,state,true)&&identity(state,target),"stale native UIA identity");
    return true;
}
void fresh(HWND root,DWORD pid,const Item& old,const OdNode& target){
    if(!native_fresh(root,pid,old,target))fresh_from(scan(root,pid,false),pid,old,target);
}
bool text_eq(const uint16_t* a,const uint16_t* b){return std::wcscmp(reinterpret_cast<const wchar_t*>(a),reinterpret_cast<const wchar_t*>(b))==0;}
extern "C" const char* od_uia_observe(uintptr_t root,uint32_t pid,OdNode* out,uint32_t cap,uint32_t* count) noexcept {
    try{auto v=scan(reinterpret_cast<HWND>(root),pid,true);need(v.size()<=cap,"UIA output budget");*count=static_cast<uint32_t>(v.size());for(size_t i=0;i<v.size();i++)out[i]=v[i].n;return nullptr;}
    catch(...){return "UIA observation failed or incomplete";}
}
// G4 physical DPI and native hit verification, adapted to G7's exact runtime-ID scan.
struct PhysicalDpiScope{
    DPI_AWARENESS_CONTEXT previous;
    PhysicalDpiScope():previous(SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)){
        need(previous!=nullptr,"physical DPI context unavailable");
    }
    ~PhysicalDpiScope(){SetThreadDpiAwarenessContext(previous);}
};
void hit_scope(HWND root,DWORD pid,POINT pt){
    DWORD owner=0;GetWindowThreadProcessId(root,&owner);
    need(owner==pid&&GetForegroundWindow()==root&&IsWindowVisible(root)&&IsWindowEnabled(root)&&!IsIconic(root),"foreground scope changed");
    HWND hit=WindowFromPoint(pt);DWORD hit_pid=0;
    if(hit)GetWindowThreadProcessId(hit,&hit_pid);
    need(hit&&hit_pid==pid&&GetAncestor(hit,GA_ROOT)==root,"native point outside approved foreground root");
}
void check_hit(HWND root,DWORD pid,const Item& t,POINT pt){
    hit_scope(root,pid,pt);
    RECT r{};hr(t.e->get_CurrentBoundingRectangle(&r),"target bounds");
    need(r.left<r.right&&r.top<r.bottom&&PtInRect(&r,pt),"point outside live target bounds");
    auto& u=session().uia;ComPtr<IUIAutomationElement> hit;
    hr(u->ElementFromPoint(pt,hit.GetAddressOf()),"point UIA observation");
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"hit walker");
    for(int depth=0;hit&&depth<=4;++depth){
        int owner=0;BOOL password=TRUE,off=TRUE;
        hr(hit->get_CurrentProcessId(&owner),"hit PID");hr(hit->get_CurrentIsPassword(&password),"hit password");
        hr(hit->get_CurrentIsOffscreen(&off),"hit visibility");
        need(DWORD(owner)==pid&&!password&&!off,"foreign or sensitive hit");
        BOOL same=FALSE;hr(u->CompareElements(t.e.Get(),hit.Get(),&same),"hit identity comparison");
        if(same){hit_scope(root,pid,pt);return;}
        // Only caption/icon descendants may be skipped. Never climb past a
        // competing actionable control to make an ambiguous point match.
        int role=0;hr(hit->get_CurrentControlType(&role),"hit role");
        need(role==50020||role==50006,"point resolves to a different actionable element");
        ComPtr<IUIAutomationElement> parent;hr(walker->GetParentElement(hit.Get(),parent.GetAddressOf()),"hit parent");hit=parent;
    }
    throw std::runtime_error("point does not identify the approved control");
}

// Resolve only an independently observed invokable native control. Never
// translate the model point into a mouse event or choose the nearest control.
extern "C" const char* od_uia_bind_vision(uintptr_t h,uint32_t pid,int32_t x,int32_t y,OdNode* out) noexcept{
    try{
        need(out!=nullptr,"missing native binding output");PhysicalDpiScope dpi;
        HWND root=reinterpret_cast<HWND>(h);POINT pt{x,y};DWORD affinity=0;
        need(GetWindowDisplayAffinity(root,&affinity)!=0&&affinity==WDA_NONE,"protected visual scope");
        hit_scope(root,pid,pt);auto controls=scan(root,pid,true);
        const Item* found=nullptr;
        for(const auto& c:controls){
            if(!(c.n.flags&16))continue;
            try{check_hit(root,pid,c,pt);}catch(...){continue;}
            need(found==nullptr,"ambiguous native visual binding");found=&c;
        }
        need(found!=nullptr,"visual point has no supported native invoke control");
        fresh(root,pid,*found,found->n);check_hit(root,pid,*found,pt);
        *out=found->n;return nullptr;
    }catch(...){return "native visual binding refused";}
}
extern "C" const char* od_uia_change(uintptr_t h,uint32_t pid,const OdNode* target,int op,const uint16_t* expected,const uint16_t* value,const uint16_t* postcondition,const OdNode* witness,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify_us,int32_t visual_hit,int32_t x,int32_t y) noexcept {
    try{
        HWND root=reinterpret_cast<HWND>(h);need(visual_hit==0||(visual_hit==1&&op==3),"invalid visual invoke mode");auto overall=Clock::now();auto initial=scan(root,pid,false);auto t=exact_from(initial,pid,*target);
        Item w{};if(op==3){need(witness&&t.n.flags&16,"invoke pattern unavailable");w=exact_from(initial,pid,*witness);need((w.n.flags&10)!=0&&text_eq(w.n.value,expected),"invoke witness precondition");}
        else{need((op==1&&(t.n.flags&2))||(op==2&&(t.n.flags&4))||(op==4&&(t.n.flags&32)),"UIA operation unsupported");need(text_eq(t.n.value,expected),"UIA precondition mismatch");}
        const bool fast_target=native_fresh(root,pid,t,*target);
        const bool fast_witness=op!=3||native_fresh(root,pid,w,*witness);
        if(!fast_target||!fast_witness){auto current=scan(root,pid,false);if(!fast_target)fresh_from(current,pid,t,*target);if(!fast_witness)fresh_from(current,pid,w,*witness); }
        // Re-read the precondition on the retained element immediately before dispatch.
        OdNode now{};need(node((op==3?w.e:t.e).Get(),pid,now,true)&&text_eq(now.value,expected),"UIA precondition changed");
        auto start=Clock::now();
        if(op==1){auto p=pattern<IUIAutomationValuePattern>(t.e.Get(),UIA_ValuePatternId);need(bool(p),"value pattern missing");BOOL ro=TRUE;hr(p->get_CurrentIsReadOnly(&ro),"readonly");need(!ro,"readonly");Bstr v;v.p=SysAllocString(reinterpret_cast<const wchar_t*>(value));need(v.p!=nullptr,"allocate UIA value");start=Clock::now();hr(p->SetValue(v.p),"set value failed");}
        else if(op==2){auto p=pattern<IUIAutomationTogglePattern>(t.e.Get(),UIA_TogglePatternId);need(bool(p),"toggle missing");start=Clock::now();hr(p->Toggle(),"toggle failed");}
        else if(op==4){auto p=pattern<IUIAutomationSelectionItemPattern>(t.e.Get(),UIA_SelectionItemPatternId);need(bool(p),"selection missing");BOOL old=TRUE;hr(p->get_CurrentIsSelected(&old),"selection precondition");need(!old,"already selected");ComPtr<IUIAutomationElement> parent;hr(p->get_CurrentSelectionContainer(parent.GetAddressOf()),"selection container");need(bool(parent),"missing selection container");int owner=0;hr(parent->get_CurrentProcessId(&owner),"container PID");need(DWORD(owner)==pid,"foreign selection container");auto container=pattern<IUIAutomationSelectionPattern>(parent.Get(),UIA_SelectionPatternId);need(bool(container),"container pattern missing");BOOL multi=TRUE;hr(container->get_CurrentCanSelectMultiple(&multi),"selection cardinality");need(!multi,"multi-select unsupported");start=Clock::now();hr(p->Select(),"select failed");}
        else if(op==3){auto p=pattern<IUIAutomationInvokePattern>(t.e.Get(),UIA_InvokePatternId);need(bool(p),"invoke missing");
            if(visual_hit){
                PhysicalDpiScope dpi;POINT pt{x,y};DWORD affinity=0;
                need(GetWindowDisplayAffinity(root,&affinity)!=0&&affinity==WDA_NONE,"protected or unverified visual invoke");
                // Re-resolve the native identity and point immediately before the
                // typed invoke. No global mouse/keyboard dispatch or replay.
                fresh(root,pid,t,*target);check_hit(root,pid,t,pt);
                OdNode state{};need(node(w.e.Get(),pid,state,true)&&text_eq(state.value,expected),"visual witness changed");
                hit_scope(root,pid,pt);start=Clock::now();hr(p->Invoke(),"invoke failed");
            }else{start=Clock::now();hr(p->Invoke(),"invoke failed");}
        }
        else throw std::runtime_error("invalid op");
        *dispatch=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
        auto dispatched=Clock::now();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        auto deadline=dispatched+std::chrono::milliseconds(700);
        do{
            OdNode after{};auto& verify=op==3?w:t;
            if(node(verify.e.Get(),pid,after,true)&&text_eq(after.value,postcondition)){
                // Text witness name may legitimately change. Its runtime ID,
                // role and automation ID must remain unchanged.
                OdNode key=op==3?*witness:*target;
                if(op==3&&key.role==50020)std::memcpy(key.name,after.name,sizeof(key.name));
                fresh(root,pid,verify,key);*verify_us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-dispatched).count();return nullptr;
            }
            Sleep(5);
        }while(Clock::now()<deadline);
        return "UIA postcondition failed; outcome uncertain";
    }catch(...){return "UIA action refused or failed; outcome uncertain";}
}


// Experimental root-client surface route. A distinct live UIA witness is
// mandatory. Do not target child HWNDs, accessibility controls or global input.
POINT surface_point(HWND root,DWORD pid,POINT screen){
    hit_scope(root,pid,screen);DWORD affinity=0;
    need(GetWindowDisplayAffinity(root,&affinity)!=0&&affinity==WDA_NONE,"protected surface");
    need(WindowFromPoint(screen)==root,"surface point belongs to a child or overlay");
    auto& u=session().uia;
    ComPtr<IUIAutomationElement> root_element,hit;
    hr(u->ElementFromHandle(root,root_element.GetAddressOf()),"surface root");
    hr(u->ElementFromPoint(screen,hit.GetAddressOf()),"surface hit");
    need(bool(root_element)&&bool(hit),"surface hit unavailable");
    BOOL same=FALSE,password=TRUE,enabled=FALSE,off=TRUE;int owner=0;
    hr(u->CompareElements(root_element.Get(),hit.Get(),&same),"surface identity");
    hr(hit->get_CurrentProcessId(&owner),"surface PID");
    hr(hit->get_CurrentIsPassword(&password),"surface password");
    hr(hit->get_CurrentIsEnabled(&enabled),"surface enabled");
    hr(hit->get_CurrentIsOffscreen(&off),"surface visibility");
    need(same&&DWORD(owner)==pid&&!password&&enabled&&!off,"point is not an unambiguous root surface");
    // Window messages consume recipient client units, not necessarily physical
    // pixels. Transform with the recipient's actual DPI context and verify the
    // physical round trip before dispatch. Keep hit-testing in physical space.
    POINT client=screen;RECT rect{};
    need(PhysicalToLogicalPointForPerMonitorDPI(root,&client)!=0,"surface physical-to-logical transform");
    auto context=GetWindowDpiAwarenessContext(root);
    need(context!=nullptr,"surface DPI context unavailable");
    struct RecipientDpi{
        DPI_AWARENESS_CONTEXT prior;
        explicit RecipientDpi(DPI_AWARENESS_CONTEXT c):prior(SetThreadDpiAwarenessContext(c)){need(prior!=nullptr,"surface recipient DPI context unavailable");}
        ~RecipientDpi(){SetThreadDpiAwarenessContext(prior);}
    };
    POINT round{};
    {
        RecipientDpi recipient(context);
        need(ScreenToClient(root,&client)&&GetClientRect(root,&rect)&&PtInRect(&rect,client),"surface point outside client");
        round=client;need(ClientToScreen(root,&round)!=0,"surface client round trip");
    }
    need(LogicalToPhysicalPointForPerMonitorDPI(root,&round)!=0,"surface logical-to-physical transform");
    need(std::abs(round.x-screen.x)<=2&&std::abs(round.y-screen.y)<=2,"surface DPI round trip mismatch");
    need(client.x>=0&&client.y>=0&&client.x<=32767&&client.y<=32767,"surface coordinate budget");
    return client;
}
extern "C" const char* od_surface_invoke(uintptr_t h,uint32_t pid,int32_t x,int32_t y,const OdNode* witness,const uint16_t* expected,const uint16_t* after,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify) noexcept{
    bool attempted=false;const char* phase="initial";
    try{
        need(witness&&dispatch&&prepare&&verify,"surface parameters missing");
        auto overall=Clock::now();PhysicalDpiScope dpi;
        HWND root=reinterpret_cast<HWND>(h);POINT screen{x,y};
        phase="witness preflight";auto initial=scan(root,pid,false);auto w=exact_from(initial,pid,*witness);
        need((w.n.flags&10)!=0&&text_eq(w.n.value,expected),"surface witness precondition");
        fresh(root,pid,w,*witness);
        phase="surface hit";auto pt=surface_point(root,pid,screen);
        OdNode state{};need(node(w.e.Get(),pid,state,true)&&text_eq(state.value,expected),"surface witness changed");
        // Last scope check immediately before sending to this specific HWND.
        pt=surface_point(root,pid,screen);
        LPARAM packed=MAKELPARAM(pt.x,pt.y);DWORD_PTR response=0;
        auto start=Clock::now();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        phase="down";attempted=true;
        need(SendMessageTimeoutW(root,WM_LBUTTONDOWN,MK_LBUTTON,packed,SMTO_ABORTIFHUNG|SMTO_BLOCK|SMTO_ERRORONEXIT,200,&response)!=0,"surface down delivery uncertain");
        // Do not send another message if the window or point changed after down.
        phase="after down scope";auto next=surface_point(root,pid,screen);
        need(next.x==pt.x&&next.y==pt.y,"surface changed after down");
        phase="up";need(SendMessageTimeoutW(root,WM_LBUTTONUP,0,packed,SMTO_ABORTIFHUNG|SMTO_BLOCK|SMTO_ERRORONEXIT,200,&response)!=0,"surface up delivery uncertain");
        auto sent=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(sent-start).count();
        auto deadline=sent+std::chrono::milliseconds(700);
        phase="witness verification";
        do{
            // Fresh bounded tree, unique stable identity and original element.
            auto current=scan(root,pid,false);const Item* candidate=nullptr;
            for(const auto& c:current){
                if(c.n.n!=witness->n||c.n.role!=witness->role||
                   !std::equal(c.n.runtime,c.n.runtime+c.n.n,witness->runtime)||
                   std::memcmp(c.n.id,witness->id,sizeof(c.n.id))!=0)continue;
                need(candidate==nullptr,"surface witness ambiguous");candidate=&c;
            }
            if(candidate){
                BOOL same=FALSE;hr(session().uia->CompareElements(w.e.Get(),candidate->e.Get(),&same),"surface witness comparison");
                need(same,"surface witness replaced");
                OdNode actual{};
                if(node(candidate->e.Get(),pid,actual,true)&&text_eq(actual.value,after)){
                    OdNode key=*witness;if(key.role==50020)std::memcpy(key.name,actual.name,sizeof(key.name));
                    need(identity(actual,key),"surface witness identity changed");
                    fresh(root,pid,*candidate,key);
                    *verify=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-sent).count();return nullptr;
                }
            }
            Sleep(5);
        }while(Clock::now()<deadline);
        return "surface witness postcondition failed; outcome uncertain";
     }catch(const std::exception& e){
        static thread_local char msg[240];
        std::snprintf(msg,sizeof(msg),"surface %s at %s: %.110s",attempted?"outcome uncertain":"preflight refused",phase,e.what());
        return msg;
    }catch(...){return attempted?"surface dispatch failed; outcome uncertain":"surface preflight refused";}
}
