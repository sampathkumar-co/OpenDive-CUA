// Typed UIA adapter. Runs only in the supervised desktop worker.
// No arbitrary selectors, commands, global keyboard, coordinates, or replay.
#define NOMINMAX
#include <windows.h>
#include <commctrl.h>
#include <UIAutomation.h>
#include <oleacc.h>
#include <wrl/client.h>
#include <vector>
#include <string>
#include <algorithm>
#include <stdexcept>
#include <chrono>
#include <cstring>
#include <cwchar>
#include <cstdio>
#include <cstdint>
#include <cmath>
#include "windows_front.h"
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
extern "C" {
struct OdNode { uint64_t hwnd,container; int32_t runtime[32],n,role,flags; uint16_t name[257],id[257],value[2049]; uint32_t path[24],path_len; uint32_t capabilities; double range_value,range_min,range_max,scroll_h,scroll_v,expand_state,toggle_state,selected_state; };
}
static_assert(sizeof(wchar_t)==2,"UTF16 Windows ABI");
void need(bool b,const char* message){if(!b)throw std::runtime_error(message);}
void hr(HRESULT h,const char* m){need(SUCCEEDED(h),m);}
// Preserve the provider-compatible COM class. The supervised worker still
// enforces its existing action deadline; per-call UIA8 timeouts remain an
// experimental recovery candidate until provider compatibility is proven.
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
template<size_t N> bool bounded_bstr(uint16_t (&out)[N],BSTR v){
    UINT n=SysStringLen(v);if(n>=N||(n&&std::find(v,v+n,L'\0')!=v+n))return false;
    copy_bstr(out,v);return true;
}
bool value_string(OdNode& n,BSTR v,bool generic){
    if(generic&&!bounded_bstr(n.value,v)){n.flags|=128;return false;}
    if(!generic)copy_bstr(n.value,v);return true;
}
struct Array{SAFEARRAY* p=nullptr;~Array(){if(p)SafeArrayDestroy(p);}};
struct IdentityUnavailable:std::runtime_error{using std::runtime_error::runtime_error;};
struct MissingRuntime:IdentityUnavailable{using IdentityUnavailable::IdentityUnavailable;};
constexpr int runtime_from_property=0x40000000;
// Only accept a nonempty provider-issued integer array. A missing direct
// accessor is not itself proof that the runtime property is unavailable.
bool copy_runtime_id(SAFEARRAY* a,OdNode& n){
    if(!a)return false;
    need(SafeArrayGetDim(a)==1,"malformed runtime ID dimensions");
    LONG lo=0,hi=-1;
    hr(SafeArrayGetLBound(a,1,&lo),"runtime ID lower bound");
    hr(SafeArrayGetUBound(a,1,&hi),"runtime ID upper bound");
    if(hi<lo)return false;
    auto count=int64_t(hi)-lo+1;
    if(count>32)throw IdentityUnavailable("UIA runtime ID exceeds 32");
    VARTYPE type=VT_EMPTY;
    need(SUCCEEDED(SafeArrayGetVartype(a,&type))&&type==VT_I4&&SafeArrayGetElemsize(a)==sizeof(LONG),"malformed runtime ID type");
    int32_t ids[32]{};
    for(int j=0;j<count;++j){
        LONG index=lo+j;
        hr(SafeArrayGetElement(a,&index,&ids[j]),"runtime ID item");
    }
    n.n=static_cast<int32_t>(count);
    std::copy(ids,ids+n.n,n.runtime);
    return true;
}
void runtime_property(IUIAutomationElement* e,OdNode& n,HRESULT direct){
    struct Property { VARIANT v{}; ~Property(){VariantClear(&v);} } prop;
    const auto property=e->GetCurrentPropertyValueEx(UIA_RuntimeIdPropertyId,TRUE,&prop.v);
    if(SUCCEEDED(property)&&prop.v.vt==(VT_ARRAY|VT_I4)&&copy_runtime_id(prop.v.parray,n)){
        n.flags|=runtime_from_property;
        return;
    }
    // Transport and stale-element failures must never authorize negotiation.
    need(SUCCEEDED(direct)||direct==E_NOTIMPL||direct==UIA_E_NOTSUPPORTED,"runtime ID provider error");
    need(SUCCEEDED(property)||property==E_NOTIMPL||property==UIA_E_NOTSUPPORTED,"runtime property provider error");
    if(SUCCEEDED(property)&&prop.v.vt!=VT_EMPTY&&prop.v.vt!=(VT_ARRAY|VT_I4)){
        BOOL unsupported=FALSE;
        hr(session().uia->CheckNotSupported(prop.v,&unsupported),"runtime property representation");
        need(unsupported,"malformed runtime property");
    }
    // Never substitute a label, index, MSAA child ID, or generated hash.
    // The independent negotiated-provider path handles unavailable identity.
    throw MissingRuntime("empty or unavailable UIA runtime ID");
}

void runtime_id(IUIAutomationElement* e,OdNode& n){
    Array a;
    const auto direct=e->GetRuntimeId(&a.p);
    if(SUCCEEDED(direct)&&copy_runtime_id(a.p,n))return;
    runtime_property(e,n,direct);
}

uint64_t physical_handle(HWND root,DWORD pid,IUIAutomationElement* e);
bool child_hwnd(HWND root,DWORD pid,HWND h);
// A native fallback is not an inferred capability from a class substring.
// Require a live mapped UIA element and OS-confirmed standard combo semantics.
bool native_combo_state(HWND root,DWORD pid,HWND h,bool& expanded){
    if(!h||!child_hwnd(root,pid,h)||!IsWindowVisible(h)||!IsWindowEnabled(h))return false;
    wchar_t cls[64]{};
    if(!RealGetWindowClassW(h,cls,64)||_wcsicmp(cls,L"ComboBox")!=0)return false;
    auto style=GetWindowLongPtrW(h,GWL_STYLE)&3;
    if(style!=CBS_DROPDOWN&&style!=CBS_DROPDOWNLIST)return false;
    COMBOBOXINFO info{};info.cbSize=sizeof(info);
    if(!GetComboBoxInfo(h,&info)||info.hwndCombo!=h||!info.hwndList||!IsWindow(info.hwndList))return false;
    DWORD list_pid=0;GetWindowThreadProcessId(info.hwndList,&list_pid);
    if(list_pid!=pid)return false;
    DWORD_PTR state=0;
    if(!SendMessageTimeoutW(h,CB_GETDROPPEDSTATE,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,500,&state)||state>1)return false;
    expanded=state!=0;return true;
}
bool mapped_combo_state(IUIAutomationElement* e,DWORD pid,bool& expanded){
    UIA_HWND raw=nullptr;
    if(FAILED(e->get_CurrentNativeWindowHandle(&raw))||!raw)return false;
    HWND h=reinterpret_cast<HWND>(raw),root=GetAncestor(h,GA_ROOT);
    if(!root||physical_handle(root,pid,e)!=reinterpret_cast<uintptr_t>(h))return false;
    return native_combo_state(root,pid,h,expanded);
}
bool role_ok(int t){return t==50000||t==50002||t==50003||t==50004||t==50007||t==50011||t==50013||t==50019||t==50020||t==50024||t==50029||t==UIA_DocumentControlTypeId;}
bool node(IUIAutomationElement* e,DWORD pid,OdNode& n,bool with_value,bool generic=false,bool include_document=true){
    int p=0,t=0;BOOL password=TRUE,off=TRUE,enabled=FALSE;
    hr(e->get_CurrentProcessId(&p),"UIA PID query");
    if(DWORD(p)!=pid)return false;
    hr(e->get_CurrentControlType(&t),"UIA type query");if(t==UIA_DocumentControlTypeId&&!include_document)return false;
    if(!role_ok(t)&&!(generic&&t>=50000&&t<=50040))return false;
    hr(e->get_CurrentIsPassword(&password),"UIA password query");if(password)return false;
    hr(e->get_CurrentIsOffscreen(&off),"UIA visibility query");if(off)return false;
    hr(e->get_CurrentIsEnabled(&enabled),"UIA enabled query");if(!enabled)return false;
    n={};n.role=t;n.flags=1;
    runtime_id(e,n);
    Bstr name,id;hr(e->get_CurrentName(&name.p),"UIA name");hr(e->get_CurrentAutomationId(&id.p),"UIA automation ID");
    if(generic){if(!bounded_bstr(n.name,name.p)||!bounded_bstr(n.id,id.p))return false;}else{copy_bstr(n.name,name.p);copy_bstr(n.id,id.p);}
    if(with_value){
        if(t==50004||t==UIA_DocumentControlTypeId){
            auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId);
            if(v){BOOL ro=TRUE;hr(v->get_CurrentIsReadOnly(&ro),"UIA read-only");
                if(!ro||t==UIA_DocumentControlTypeId){
                    Bstr value;hr(v->get_CurrentValue(&value.p),"UIA value");
                    if(value_string(n,value.p,generic||t==UIA_DocumentControlTypeId))n.flags|=ro?8:2;
                }
            }
        }
        else if(t==50002){auto v=pattern<IUIAutomationTogglePattern>(e,UIA_TogglePatternId);if(v){ToggleState state;hr(v->get_CurrentToggleState(&state),"UIA toggle state");if(state==ToggleState_On||state==ToggleState_Off){n.value[0]=state==ToggleState_On?'1':'0';n.flags|=4;}}}
        else if(t==50003||t==50011){auto p=pattern<IUIAutomationExpandCollapsePattern>(e,UIA_ExpandCollapsePatternId);if(p){ExpandCollapseState s;hr(p->get_CurrentExpandCollapseState(&s),"expand state");if(s==ExpandCollapseState_Collapsed||s==ExpandCollapseState_Expanded){n.value[0]=s==ExpandCollapseState_Expanded?'1':'0';n.flags|=64;}}
            else if(t==50003){bool state=false;if(mapped_combo_state(e,pid,state)){n.value[0]=state?'1':'0';n.flags|=64;}}}
        else if(t==50020){std::memcpy(n.value,n.name,sizeof(n.name));n.flags|=8;}
        if(t==50007||t==50013||t==50019||t==50024||t==50029){auto p=pattern<IUIAutomationSelectionItemPattern>(e,UIA_SelectionItemPatternId);if(p){BOOL selected=FALSE;hr(p->get_CurrentIsSelected(&selected),"selection state");n.value[0]=selected?'1':'0';n.flags|=32;}}
        if(t==50000||t==50011||generic){if(pattern<IUIAutomationInvokePattern>(e,UIA_InvokePatternId))n.flags|=16;}
        if(generic&&!(n.flags&(2|4|8|32|64|128))){auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId);if(v){BOOL ro=TRUE;Bstr value;if(SUCCEEDED(v->get_CurrentIsReadOnly(&ro))&&SUCCEEDED(v->get_CurrentValue(&value.p))&&value_string(n,value.p,true))n.flags|=ro?8:2;}}
    }
    return true;
}
bool identity(const OdNode& a,const OdNode& b){
    return a.n==b.n&&a.role==b.role&&std::equal(a.runtime,a.runtime+a.n,b.runtime)&&
        std::memcmp(a.name,b.name,sizeof(a.name))==0&&std::memcmp(a.id,b.id,sizeof(a.id))==0;
}
struct Item{ComPtr<IUIAutomationElement> e;OdNode n;};
bool child_hwnd(HWND root,DWORD pid,HWND h){
    DWORD owner=0;GetWindowThreadProcessId(h,&owner);
    return IsWindow(h)&&IsChild(root,h)&&GetAncestor(h,GA_ROOT)==GetAncestor(root,GA_ROOT)&&owner==pid;
}
uint64_t physical_handle(HWND root,DWORD pid,IUIAutomationElement* e){
    UIA_HWND native=nullptr;
    if(FAILED(e->get_CurrentNativeWindowHandle(&native))||!native)return 0;
    HWND h=reinterpret_cast<HWND>(native);
    if(!child_hwnd(root,pid,h))return 0;
    ComPtr<IUIAutomationElement> fresh;
    if(FAILED(session().uia->ElementFromHandle(h,fresh.GetAddressOf()))||!fresh)return 0;
    BOOL same=FALSE;
    if(FAILED(session().uia->CompareElements(e,fresh.Get(),&same))||!same)return 0;
    return reinterpret_cast<uintptr_t>(h);
}
uint64_t selection_container(HWND root,DWORD pid,IUIAutomationElement* e){
    auto p=pattern<IUIAutomationSelectionItemPattern>(e,UIA_SelectionItemPatternId);
    if(!p)return 0;
    ComPtr<IUIAutomationElement> container;
    if(FAILED(p->get_CurrentSelectionContainer(container.GetAddressOf()))||!container)return 0;
    int owner=0;if(FAILED(container->get_CurrentProcessId(&owner))||DWORD(owner)!=pid)return 0;
    return physical_handle(root,pid,container.Get());
}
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
        OdNode n{};if(i&&node(current.Get(),pid,n,values,false,false)){
            // Only snapshots cross the 192-result ABI. Resolution needs every candidate
            // within the bounded tree so ambiguity checks see later matches too.
            if(values){need(out.size()<192,"UIA result budget");n.hwnd=physical_handle(h,pid,current.Get());if(!n.hwnd&&(n.flags&32))n.container=selection_container(h,pid,current.Get());}out.push_back({current,n});}
        ComPtr<IUIAutomationElement> child;hr(walker->GetFirstChildElement(current.Get(),child.GetAddressOf()),"UIA child enumeration");
        while(child){
            need(depth<16&&queue.size()<512,"UIA tree incomplete");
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
Item physical_exact(HWND root,DWORD pid,const OdNode& target){
    need(target.hwnd!=0,"missing physical HWND identity");
    HWND h=reinterpret_cast<HWND>(static_cast<uintptr_t>(target.hwnd));
    need(child_hwnd(root,pid,h),"stale physical HWND scope");
    Item result{};
    hr(session().uia->ElementFromHandle(h,result.e.GetAddressOf()),"physical HWND UIA lookup");
    need(bool(result.e),"missing physical UIA element");
    need(node(result.e.Get(),pid,result.n,true),"physical UIA element not actionable");
    need(result.n.n==target.n&&std::equal(result.n.runtime,result.n.runtime+result.n.n,target.runtime),"stale physical UIA runtime");
    need(result.n.role==target.role,"stale physical UIA role");
    need(std::memcmp(result.n.id,target.id,sizeof(target.id))==0,"stale physical UIA automation ID");
    need(std::memcmp(result.n.name,target.name,sizeof(target.name))==0,"stale physical UIA name");
    need(physical_handle(root,pid,result.e.Get())==target.hwnd,"physical UIA mapping changed");
    result.n.hwnd=target.hwnd;return result;
}
std::vector<Item> scan_role(HWND,DWORD,int,const uint16_t*);
Item scoped_exact(HWND root,DWORD pid,const OdNode& target){
    need(target.container!=0&&!target.hwnd,"invalid selection container identity");
    HWND h=reinterpret_cast<HWND>(static_cast<uintptr_t>(target.container));
    need(child_hwnd(root,pid,h),"stale selection container scope");
    // Narrow enumeration to the exact approved role and name. Resolve
    // again on each check and require full identity and container equality.
    auto item=exact_from(scan_role(h,pid,target.role,target.name),pid,target);
    need((item.n.flags&32)&&selection_container(root,pid,item.e.Get())==target.container,"selection container changed");
    item.n.container=target.container;return item;
}
// Bounded control-view traversal. Every ancestor is within the approved
// PID; password subtrees are never entered. Indices are discovery hints,
// not identity or authorization.
ComPtr<IUIAutomationElement> path_element(HWND root,DWORD pid,const uint32_t* path,uint32_t length){
    need(length<=24,"UIA path depth");
    DWORD owner=0;GetWindowThreadProcessId(root,&owner);
    need(IsWindow(root)&&IsWindowVisible(root)&&owner==pid,"stale path root");
    auto& u=session().uia;ComPtr<IUIAutomationElement> cur;
    hr(u->ElementFromHandle(root,cur.GetAddressOf()),"path root");
    need(bool(cur),"missing path root");
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"path walker");
    auto scope=[&](IUIAutomationElement* e){int p=0;BOOL password=TRUE;hr(e->get_CurrentProcessId(&p),"path PID");need(DWORD(p)==pid,"foreign path ancestor");hr(e->get_CurrentIsPassword(&password),"path password");need(!password,"password subtree denied");};
    scope(cur.Get());
    for(uint32_t depth=0;depth<length;++depth){
        need(path[depth]<512,"UIA path index");
        ComPtr<IUIAutomationElement> child;hr(walker->GetFirstChildElement(cur.Get(),child.GetAddressOf()),"path child");
        for(uint32_t i=0;i<path[depth]&&child;++i){
            ComPtr<IUIAutomationElement> next;hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"path sibling");child=next;
        }
        need(bool(child),"stale UIA path");scope(child.Get());cur=child;
    }
    return cur;
}
Item path_exact(HWND root,DWORD pid,const OdNode& target){
    need(target.path_len>0,"empty action path");
    Item x{};x.e=path_element(root,pid,target.path,target.path_len);
    need(node(x.e.Get(),pid,x.n,true,true)&&identity(x.n,target),"stale path identity");
    if(target.hwnd)need(physical_handle(root,pid,x.e.Get())==target.hwnd,"path physical mapping changed");
    if(target.container)need(selection_container(root,pid,x.e.Get())==target.container,"path selection container changed");
    x.n.path_len=target.path_len;std::copy(target.path,target.path+target.path_len,x.n.path);
    return x;
}
// Capture the actual parent BEFORE dispatch. A sibling index is not an
// identity. After a successful action only, locate the same live element
// within that same parent at its original prefix. A recreated element,
// changed parent, runtime, name/ID or native mapping is still refused.
// Freeze every ancestor before the mutation. Indices may change, but
// no ancestor substitution or cross-container relocation is permitted.
using ActionAncestry=std::vector<ComPtr<IUIAutomationElement>>;
ActionAncestry pin_action_ancestry(HWND root,DWORD pid,const OdNode& target,IUIAutomationElement* element){
    ActionAncestry chain;
    if(!target.path_len)return chain;
    auto& u=session().uia;ComPtr<IUIAutomationTreeWalker> walker;
    hr(u->get_ControlViewWalker(walker.GetAddressOf()),"action ancestry walker");
    ComPtr<IUIAutomationElement> current(element);
    for(uint32_t depth=target.path_len;;--depth){
        auto at=path_element(root,pid,target.path,depth);
        BOOL same=FALSE;
        hr(u->CompareElements(at.Get(),current.Get(),&same),"action ancestry comparison");
        need(same,"action ancestry changed");
        chain.push_back(current);
        if(depth==0)break;
        ComPtr<IUIAutomationElement> parent;
        hr(walker->GetParentElement(current.Get(),parent.GetAddressOf()),"action ancestry parent");
        need(bool(parent),"action ancestor absent");current=parent;
    }
    std::reverse(chain.begin(),chain.end());return chain;
}
Item post_same_ancestry(HWND root,DWORD pid,OdNode& key,IUIAutomationElement* retained,const ActionAncestry& approved){
    need(key.path_len>0&&approved.size()==key.path_len+1,"missing approved post ancestry");
    // Mostly nothing moved. Then the first place is enough, however wide the window is.
    try{
        auto here=path_exact(root,pid,key);BOOL equal=FALSE;
        hr(session().uia->CompareElements(retained,here.e.Get(),&equal),"post same place");
        auto chain=pin_action_ancestry(root,pid,key,here.e.Get());bool kept=equal&&chain.size()==approved.size();
        for(size_t i=0;kept&&i<chain.size();++i){hr(session().uia->CompareElements(approved[i].Get(),chain[i].Get(),&equal),"post same ancestor");kept=equal;}
        if(kept)return here;
    }catch(const std::exception&){}
    auto parent=path_element(root,pid,nullptr,0);
    auto& u=session().uia;BOOL same=FALSE;
    hr(u->CompareElements(parent.Get(),approved.front().Get(),&same),"post root comparison");
    need(same,"post root replaced");
    ComPtr<IUIAutomationTreeWalker> walker;
    hr(u->get_ControlViewWalker(walker.GetAddressOf()),"post ancestry walker");
    auto deadline=Clock::now()+std::chrono::milliseconds(2000);
    uint32_t examined=0;
    for(uint32_t depth=0;depth<key.path_len;++depth){
        ComPtr<IUIAutomationElement> child,match;
        hr(walker->GetFirstChildElement(parent.Get(),child.GetAddressOf()),"post first sibling");
        uint32_t found=0,count=0;
        for(uint32_t i=0;child;++i){
            need(++examined<=6000&&Clock::now()<deadline,"post ancestry inventory incomplete");
            same=FALSE;
            hr(u->CompareElements(approved[depth+1].Get(),child.Get(),&same),"post sibling identity");
            if(same){found=i;match=child;++count;need(count==1,"post sibling identity ambiguous");}
            ComPtr<IUIAutomationElement> next;
            hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"post next sibling");child=next;
        }
        need(count==1&&found<512,"retained element or ancestor absent");
        key.path[depth]=found;parent=match;
    }
    auto after=path_exact(root,pid,key);
    same=FALSE;hr(u->CompareElements(retained,after.e.Get(),&same),"post retained identity");
    need(same,"post target replaced");
    auto recheck=pin_action_ancestry(root,pid,key,after.e.Get());
    need(recheck.size()==approved.size(),"post ancestry depth changed");
    for(size_t i=0;i<approved.size();++i){
        same=FALSE;hr(u->CompareElements(approved[i].Get(),recheck[i].Get(),&same),"post final ancestry identity");
        need(same,"post ancestor changed");
    }
    return after;
}
Item exact(HWND root,DWORD pid,const OdNode& target){
    if(target.path_len)return path_exact(root,pid,target);

    if(target.hwnd)return physical_exact(root,pid,target);
    if(target.container)return scoped_exact(root,pid,target);
    return exact_from(scan(root,pid,false),pid,target);
}
void fresh_from(const std::vector<Item>& v,DWORD pid,const Item& old,const OdNode& target){
    auto x=exact_from(v,pid,target);BOOL same=FALSE;
    hr(session().uia->CompareElements(old.e.Get(),x.e.Get(),&same),"UIA comparison failed");need(same,"UIA target replaced");
}
// The initial bounded scan established a unique UIA identity. For native HWND
// elements, fresh membership can be checked via the actual child HWND without
// enumerating unrelated controls. Virtual/provider-only elements still scan.
bool native_fresh(HWND root,DWORD pid,const Item& old,const OdNode& target){
    if(target.path_len||target.hwnd||target.container){auto x=exact(root,pid,target);BOOL same=FALSE;hr(session().uia->CompareElements(old.e.Get(),x.e.Get(),&same),"physical UIA comparison");need(same,"physical UIA target replaced");return true;}
    UIA_HWND native=nullptr;
    if(FAILED(old.e->get_CurrentNativeWindowHandle(&native))||!native)return false;
    HWND h=reinterpret_cast<HWND>(native);
    DWORD owner=0;GetWindowThreadProcessId(h,&owner);
    if(!IsWindow(h)||!IsChild(root,h)||GetAncestor(h,GA_ROOT)!=GetAncestor(root,GA_ROOT)||owner!=pid)return false;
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
bool within_root(HWND root,DWORD pid,IUIAutomationElement* element);
// Scope a provider query to one approved window and control type. No unrelated
// value reads. Never accept partial output or silently drop missing identities.
std::vector<Item> scan_role(HWND h,DWORD pid,int role,const uint16_t* label){
    need(role_ok(role),"unsupported role");
    auto& u=session().uia;
    ComPtr<IUIAutomationElement> root;
    hr(u->ElementFromHandle(h,root.GetAddressOf()),"role query root");
    int owner=0;hr(root->get_CurrentProcessId(&owner),"role query PID");
    need(DWORD(owner)==pid,"role root changed");
    VARIANT v{};v.vt=VT_I4;v.lVal=role;
    ComPtr<IUIAutomationCondition> by_type,control,both;
    hr(u->CreatePropertyCondition(UIA_ControlTypePropertyId,v,by_type.GetAddressOf()),"role filter");
    hr(u->get_ControlViewCondition(control.GetAddressOf()),"role control view");
    hr(u->CreateAndCondition(by_type.Get(),control.Get(),both.GetAddressOf()),"role conditions");
    ComPtr<IUIAutomationElementArray> items;
    // Match metadata before resolving identities. Unrelated controls must
    // not block an exact lookup. Every returned candidate still needs a live ID.
    ComPtr<IUIAutomationCondition> named,combined;
    if(label){
        Bstr name;name.p=SysAllocString(reinterpret_cast<const wchar_t*>(label));
        need(name.p!=nullptr,"allocate exact label");
        VARIANT text{};text.vt=VT_BSTR;text.bstrVal=name.p;
        hr(u->CreatePropertyCondition(UIA_NamePropertyId,text,named.GetAddressOf()),"name filter");
        hr(u->CreateAndCondition(both.Get(),named.Get(),combined.GetAddressOf()),"name and role");
    }
    hr(root->FindAll(TreeScope_Descendants,label?combined.Get():both.Get(),items.GetAddressOf()),"role enumeration");
    int count=0;hr(items->get_Length(&count),"role count");
    // Some providers omit meaningful descendants from ControlView. Only
    // consider exact role/name pairs, then validate their approved ancestry.
    if(count==0&&label){
        ComPtr<IUIAutomationCondition> exact;
        hr(u->CreateAndCondition(by_type.Get(),named.Get(),exact.GetAddressOf()),"exact raw filter");
        items.Reset();
        hr(root->FindAll(TreeScope_Descendants,exact.Get(),items.GetAddressOf()),"raw role enumeration");
        hr(items->get_Length(&count),"raw role count");
    }
    need(count>=0&&count<=64,"role budget exceeded");
    std::vector<Item> out;
    for(int i=0;i<count;++i){
        Item x{};hr(items->GetElement(i,x.e.GetAddressOf()),"role item");
        need(x.e&&within_root(h,pid,x.e.Get()),"role item outside approved scope");
        BOOL off=TRUE,enabled=FALSE;
        hr(x.e->get_CurrentIsOffscreen(&off),"role visibility");
        hr(x.e->get_CurrentIsEnabled(&enabled),"role enabled");
        if(off||!enabled)continue;
        need(node(x.e.Get(),pid,x.n,true,true),"role identity unavailable");
        need(x.n.role==role,"role changed");
        x.n.hwnd=physical_handle(h,pid,x.e.Get());
        if(!x.n.hwnd&&(x.n.flags&32))x.n.container=selection_container(h,pid,x.e.Get());
        out.push_back(x);
    }
    return out;
}
extern "C" const char* od_uia_observe(uintptr_t root,uint32_t pid,int role,const uint16_t* label,OdNode* out,uint32_t cap,uint32_t* count,uint32_t* missing) noexcept {
    *missing=0;
    try{auto v=role?scan_role(reinterpret_cast<HWND>(root),pid,role,label):scan(reinterpret_cast<HWND>(root),pid,true);need(v.size()<=cap,"UIA output budget");*count=static_cast<uint32_t>(v.size());for(size_t i=0;i<v.size();i++)out[i]=v[i].n;return nullptr;}
    catch(const MissingRuntime&){*missing=1;return "UIA observation failed or incomplete: empty or unavailable UIA runtime ID";}
    catch(const std::exception& e){
        static thread_local char msg[256];
        std::snprintf(msg,sizeof(msg),"UIA observation failed or incomplete: %.180s",e.what());
        return msg;
    }
    catch(...){return "UIA observation failed or incomplete";}
}
// Never confuse an omitted/unavailable value with an observed empty string.
bool valid_transition_state(const OdNode& n,int op){
    int flag=op==1?2:op==2?4:op==3?10:op==4?32:(op==5||op==6)?64:0;
    return !(n.flags&128)&&(n.flags&flag)!=0;
}
// Some standard Win32 auto-radio providers expose SelectionItem state
// but no SelectionContainer. Only bridge exact UIA-to-HWND mappings backed
// by the OS auto-button styles, never owner-drawn or manual controls.
struct AutoButton {
    HWND hwnd=nullptr,parent=nullptr;
    LONG_PTR style=0;
    int id=0;
    bool checked=false;
};
AutoButton auto_button(HWND root,DWORD pid,const OdNode& key,IUIAutomationElement* element){
    if(!key.hwnd||(key.role!=UIA_CheckBoxControlTypeId&&key.role!=UIA_RadioButtonControlTypeId))return {};
    auto h=reinterpret_cast<HWND>(static_cast<uintptr_t>(key.hwnd));
    wchar_t cls[32]{};
    if(!GetClassNameW(h,cls,32)||_wcsicmp(cls,L"Button"))return {};
    auto style=GetWindowLongPtrW(h,GWL_STYLE);
    auto wanted=key.role==UIA_RadioButtonControlTypeId?BS_AUTORADIOBUTTON:BS_AUTOCHECKBOX;
    if((style&BS_TYPEMASK)!=wanted)return {};
    need(physical_handle(root,pid,element)==key.hwnd,"auto-button mapping mismatch");
    auto parent=GetParent(h);
    need(parent&&(parent==root||child_hwnd(root,pid,parent)),"auto-button parent outside scope");
    auto id=GetDlgCtrlID(h);
    need(IsWindowEnabled(root)&&IsWindowEnabled(parent)&&IsWindowEnabled(h)&&IsWindowVisible(h),
        "auto-button disabled or hidden");
    DWORD_PTR value=0;
    need(SendMessageTimeoutW(h,BM_GETCHECK,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK|SMTO_ERRORONEXIT,250,&value)
        &&(value==BST_CHECKED||value==BST_UNCHECKED),"invalid auto-button state");
    need(child_hwnd(root,pid,h)&&GetParent(h)==parent&&GetDlgCtrlID(h)==id&&GetWindowLongPtrW(h,GWL_STYLE)==style,
        "auto-button changed during observation");
    return {h,parent,style,id,value==BST_CHECKED};
}
// The system transfers WS_TABSTOP to the checked auto-radio as part
// of BM_CLICK. Pre-dispatch validation still requires complete style equality.
constexpr bool valid_button_style(const AutoButton& a,const AutoButton& b,bool expected){
    return a.style==b.style || (!a.checked && expected && b.checked &&
        (a.style&BS_TYPEMASK)==BS_AUTORADIOBUTTON && b.style==(a.style|WS_TABSTOP));
}
constexpr AutoButton radio_test{nullptr,nullptr,BS_AUTORADIOBUTTON,1,false};
static_assert(valid_button_style(radio_test,{nullptr,nullptr,BS_AUTORADIOBUTTON|WS_TABSTOP,1,true},true));
static_assert(!valid_button_style(radio_test,{nullptr,nullptr,BS_AUTORADIOBUTTON|WS_TABSTOP|WS_GROUP,1,true},true));
static_assert(!valid_button_style(radio_test,{nullptr,nullptr,BS_AUTORADIOBUTTON|WS_TABSTOP,1,false},false));
void confirm_button(const AutoButton& a,const AutoButton& b,bool expected){
    need(a.hwnd&&a.hwnd==b.hwnd&&a.parent==b.parent&&a.id==b.id&&valid_button_style(a,b,expected)&&b.checked==expected,
        "auto-button identity or state disagreement");
}
int box_kind(HWND box);
bool whole_messages(HWND box,WPARAM from,LPARAM to,const wchar_t* part);
bool box_fits(HWND box,int kind,size_t length);
bool box_holds(HWND box,const wchar_t* text);
extern "C" const char* od_uia_change(uintptr_t h,uint32_t pid,const OdNode* target,int op,const uint16_t* expected,const uint16_t* value,const uint16_t* postcondition,const OdNode* witness,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify_us,OdNode* post_target,int* edit_route) noexcept {
    const char* phase="resolve";
    try{
        HWND root=reinterpret_cast<HWND>(h);auto overall=Clock::now();std::vector<Item> initial;
        if((!target->path_len&&!target->hwnd&&!target->container)||(op==3&&witness&&!witness->path_len&&!witness->hwnd&&!witness->container))initial=scan(root,pid,false);
        auto t=(target->path_len||target->hwnd||target->container)?exact(root,pid,*target):exact_from(initial,pid,*target);
        Item w{};if(op==3){need(witness&&t.n.flags&16,"invoke pattern unavailable");w=(witness->path_len||witness->hwnd||witness->container)?exact(root,pid,*witness):exact_from(initial,pid,*witness);need((w.n.flags&10)!=0&&text_eq(w.n.value,expected),"invoke witness precondition");}
        else{need((op==1&&(t.n.flags&2))||(op==2&&(t.n.flags&4))||(op==4&&(t.n.flags&32))||((op==5||op==6)&&(t.n.flags&64)),"UIA operation unsupported");need(text_eq(t.n.value,expected),"UIA precondition mismatch");}
        AutoButton button{};
        if((op==2&&target->role==UIA_CheckBoxControlTypeId)||(op==4&&target->role==UIA_RadioButtonControlTypeId)){
            button=auto_button(root,pid,*target,t.e.Get());
            if(button.hwnd)need(button.checked==(expected[0]=='1'),"auto-button precondition disagrees with UIA");
        }
        phase="pre-dispatch revalidation";
        const bool fast_target=native_fresh(root,pid,t,*target);
        const bool fast_witness=op!=3||native_fresh(root,pid,w,*witness);
        if(!fast_target||!fast_witness){auto current=scan(root,pid,false);if(!fast_target)fresh_from(current,pid,t,*target);if(!fast_witness)fresh_from(current,pid,w,*witness); }
        // Re-read the precondition on the retained element immediately before dispatch.
        OdNode now{};need(node((op==3?w.e:t.e).Get(),pid,now,true,(op==3?witness:target)->path_len!=0)&&valid_transition_state(now,op)&&text_eq(now.value,expected),"UIA precondition changed");
        auto approved_parent=pin_action_ancestry(root,pid,op==3?*witness:*target,(op==3?w.e:t.e).Get());
        phase="native dispatch";
        ComPtr<IUIAutomationSelectionPattern> initially_empty;
        auto start=Clock::now();
        if(op==1){auto p=pattern<IUIAutomationValuePattern>(t.e.Get(),UIA_ValuePatternId);need(bool(p),"value pattern missing");BOOL ro=TRUE;hr(p->get_CurrentIsReadOnly(&ro),"readonly");need(!ro,"readonly");Bstr v;v.p=SysAllocString(reinterpret_cast<const wchar_t*>(value));need(v.p!=nullptr,"allocate UIA value");
            // A mapped, standard Win32 Edit still requires all UIA checks above.
            // Do not replay through another adapter after a timeout or refusal.
            HWND edit=reinterpret_cast<HWND>(target->hwnd);
            wchar_t cls[64]{};
            if(edit && target->role==50004 && GetClassNameW(edit,cls,64)>0 && _wcsicmp(cls,L"Edit")==0){
                need(child_hwnd(root,pid,edit)&&IsWindowVisible(edit)&&IsWindowEnabled(edit),
                     "native edit scope changed");
                const BOOL unicode=IsWindowUnicode(edit);
                if(!unicode){
                    // The target process may have a different active code page.
                    // Restrict legacy ANSI edits to invariant ASCII in both directions.
                    auto invariant=[](const uint16_t* s){
                        for(;*s;++s)if(*s>127)return false;
                        return true;
                    };
                    need(invariant(expected)&&invariant(value),"ANSI edit requires lossless ASCII");
                }
                auto style=GetWindowLongPtrW(edit,GWL_STYLE);
                need(style!=0 && !(style&(ES_READONLY|ES_PASSWORD)),"protected native edit");
                need(physical_handle(root,pid,t.e.Get())==target->hwnd,"edit provider changed");
                wchar_t prior[2050]{};DWORD_PTR count=0;
                constexpr UINT flags=SMTO_ABORTIFHUNG|SMTO_BLOCK|SMTO_ERRORONEXIT;
                need(SendMessageTimeoutW(edit,WM_GETTEXT,2050,reinterpret_cast<LPARAM>(prior),flags,500,&count)
                     && count<=2048 && count==std::wcslen(prior)
                     && std::wcscmp(prior,reinterpret_cast<const wchar_t*>(expected))==0,
                     "independent edit precondition changed");
                need(child_hwnd(root,pid,edit)&&GetWindowLongPtrW(edit,GWL_STYLE)==style&&IsWindowEnabled(edit)&&IsWindowVisible(edit)&&IsWindowUnicode(edit)==unicode,
                     "native edit changed");
                DWORD_PTR accepted=0;*edit_route=1;
                if(style&ES_MULTILINE)need(box_fits(edit,1,std::wcslen(v.p)),"this box takes only a shorter text");
                start=Clock::now();
                // A box with several lines tells its program nothing when its text is set.
                if(style&ES_MULTILINE)need(whole_messages(edit,0,-1,v.p),"native edit failed or timed out");
                else need(SendMessageTimeoutW(edit,WM_SETTEXT,0,reinterpret_cast<LPARAM>(v.p),flags,500,&accepted)
                     && accepted,"native edit failed or timed out");
                // The application is to know that there is something to save.
                DWORD_PTR marked=0;(void)SendMessageTimeoutW(edit,EM_SETMODIFY,TRUE,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,500,&marked);
            }else if(edit&&target->role==50004&&box_kind(edit)==1&&child_hwnd(root,pid,edit)&&!(GetWindowLongPtrW(edit,GWL_STYLE)&(ES_READONLY|ES_PASSWORD))){
                // A box of a toolkit. Its text is replaced as typing does, so its program learns of it.
                need(box_fits(edit,1,std::wcslen(v.p)),"this box takes only a shorter text");
                start=Clock::now();
                need(whole_messages(edit,0,-1,v.p),"native edit failed or timed out; outcome uncertain");
                DWORD_PTR undo=1;
                if(std::wcscmp(reinterpret_cast<const wchar_t*>(expected),v.p)!=0&&SendMessageTimeoutW(edit,EM_CANUNDO,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG,1000,&undo)&&!undo&&box_holds(edit,v.p)){
                    (void)whole_messages(edit,0,-1,reinterpret_cast<const wchar_t*>(expected));
                    throw std::runtime_error("this box did not take the text and can only be typed in by hand");
                }
            }else{
                start=Clock::now();hr(p->SetValue(v.p),"set value failed");
            }
        }
        else if(button.hwnd){
            need(op==2||(op==4&&expected[0]=='0'&&postcondition[0]=='1'),"invalid auto-button transition");
            confirm_button(button,auto_button(root,pid,*target,t.e.Get()),expected[0]=='1');
            DWORD_PTR result=0;*edit_route=2;
            start=Clock::now();
            need(SendMessageTimeoutW(button.hwnd,BM_CLICK,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK|SMTO_ERRORONEXIT,500,&result),
                "auto-button click failed or timed out; outcome uncertain");
        }
        else if(op==2){auto p=pattern<IUIAutomationTogglePattern>(t.e.Get(),UIA_TogglePatternId);need(bool(p),"toggle missing");start=Clock::now();hr(p->Toggle(),"toggle failed");}
        else if(op==4){auto p=pattern<IUIAutomationSelectionItemPattern>(t.e.Get(),UIA_SelectionItemPatternId);need(bool(p),"selection missing");BOOL old=TRUE;hr(p->get_CurrentIsSelected(&old),"selection precondition");need(!old,"already selected");ComPtr<IUIAutomationElement> parent;hr(p->get_CurrentSelectionContainer(parent.GetAddressOf()),"selection container");BOOL multi=FALSE;ComPtr<IUIAutomationSelectionPattern> container;/* A round choice button often names no container. It then stands for one choice of several. */need(bool(parent)||target->role==50013,"missing selection container");if(parent){int owner=0;hr(parent->get_CurrentProcessId(&owner),"container PID");need(DWORD(owner)==pid,"foreign selection container");container=pattern<IUIAutomationSelectionPattern>(parent.Get(),UIA_SelectionPatternId);need(bool(container)||target->role==50013,"container pattern missing");if(container){multi=TRUE;hr(container->get_CurrentCanSelectMultiple(&multi),"selection cardinality");}}if(multi){
                // Preserve concurrent selection. Never replace an existing set.
                ComPtr<IUIAutomationElementArray> prior;
                hr(container->GetCurrentSelection(prior.GetAddressOf()),"selection snapshot");
                int n=-1;need(bool(prior),"selection absent");
                hr(prior->get_Length(&n),"selection size");
                need(n==0,"nonempty multi-selection requires separate consent");
                initially_empty=container;
                start=Clock::now();hr(p->AddToSelection(),"add selection failed");
            }else{
                start=Clock::now();hr(p->Select(),"select failed");
            }
        }
        else if(op==5||op==6){
            auto p=pattern<IUIAutomationExpandCollapsePattern>(t.e.Get(),UIA_ExpandCollapsePatternId);
            if(p){ExpandCollapseState s;hr(p->get_CurrentExpandCollapseState(&s),"expand precondition");need((expected[0]=='0'&&s==ExpandCollapseState_Collapsed)||(expected[0]=='1'&&s==ExpandCollapseState_Expanded),"expand state changed");}
            auto mapped=reinterpret_cast<HWND>(static_cast<uintptr_t>(target->hwnd));
            bool old=false;
            bool standard=target->role==50003&&mapped&&physical_handle(root,pid,t.e.Get())==target->hwnd&&native_combo_state(root,pid,mapped,old);
            // Route chosen before dispatch; no replay after a failed mutation.
            if(op==5&&!standard){need(bool(p),"expand pattern missing");start=Clock::now();if(value[0]=='1')hr(p->Expand(),"expand failed");else hr(p->Collapse(),"collapse failed");}
            else{
                need(standard,"physical combo fast path required");
                need(old==(expected[0]=='1'),"native combo precondition");
                DWORD_PTR out=0;start=Clock::now();
                need(SendMessageTimeoutW(mapped,CB_SHOWDROPDOWN,value[0]=='1',0,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,500,&out)!=0&&out!=0,"native combo dispatch failed");
            }
        }
        else if(op==3){auto p=pattern<IUIAutomationInvokePattern>(t.e.Get(),UIA_InvokePatternId);need(bool(p),"invoke missing");start=Clock::now();hr(p->Invoke(),"invoke failed");}
        else throw std::runtime_error("invalid op");
        *dispatch=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
        phase="post-dispatch verification";
        auto dispatched=Clock::now();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        auto deadline=dispatched+std::chrono::milliseconds(700);
        do{
            OdNode after{};auto& verify=op==3?w:t;
            if(node(verify.e.Get(),pid,after,true,(op==3?witness:target)->path_len!=0)&&valid_transition_state(after,op)&&text_eq(after.value,postcondition)){
                if(initially_empty){
                    ComPtr<IUIAutomationElementArray> selected;
                    hr(initially_empty->GetCurrentSelection(selected.GetAddressOf()),"selection readback");
                    int n=-1;need(bool(selected),"selection missing");
                    hr(selected->get_Length(&n),"selected item count");
                    need(n==1,"selection changed concurrently");
                    ComPtr<IUIAutomationElement> chosen;
                    hr(selected->GetElement(0,chosen.GetAddressOf()),"selected item");
                    BOOL same=FALSE;need(bool(chosen),"selected item absent");
                    hr(session().uia->CompareElements(chosen.Get(),verify.e.Get(),&same),"selected item comparison");
                    need(same,"selection identity mismatch");
                }
                // Text witness name may legitimately change. Its runtime ID,
                // role and automation ID must remain unchanged.
                OdNode key=op==3?*witness:*target;
                if((op==3&&(key.role==50020||key.path_len))||(op==1&&key.path_len))std::memcpy(key.name,after.name,sizeof(key.name));
                // Expansion can legitimately change the combo provider name.
                // Only AFTER dispatch, bind the new name to the same physical
                // HWND, runtime ID, role and AutomationId. No additional action
                // is authorized. Return the new exact selector for fresh consent.
                if(op==6)need(key.hwnd&&key.role==50003,"physical combo required");
                if((op==5||op==6)&&key.role==50003&&key.hwnd)
                    std::memcpy(key.name,after.name,sizeof(key.name));
                if(key.path_len){
                    auto current=post_same_ancestry(root,pid,key,verify.e.Get(),approved_parent);
                    need(valid_transition_state(current.n,op)&&text_eq(current.n.value,postcondition),"post relocated state mismatch");
                }else fresh(root,pid,verify,key);
                if((op==5||op==6)&&key.role==50003&&key.hwnd){
                    HWND combo=reinterpret_cast<HWND>(static_cast<uintptr_t>(key.hwnd));bool state=false;
                    if(op==6||!pattern<IUIAutomationExpandCollapsePattern>(verify.e.Get(),UIA_ExpandCollapsePatternId))
                        need(native_combo_state(root,pid,combo,state)&&state==(postcondition[0]=='1'),"native combo readback mismatch");
                }
                if(button.hwnd)confirm_button(button,auto_button(root,pid,*target,verify.e.Get()),postcondition[0]=='1');
                *post_target=key;*verify_us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-dispatched).count();return nullptr;
            }
            Sleep(5);
        }while(Clock::now()<deadline);
        return "UIA postcondition failed; outcome uncertain";
    }catch(const std::exception& e){static thread_local char message[256];std::snprintf(message,sizeof(message),"UIA action refused or failed; outcome uncertain (%s): %.150s",phase,e.what());return message;}
    catch(...){return "UIA action refused or failed; outcome uncertain";}
}

// Window-scoped, visible ControlView witness lookup. No text/value
// reads on unrelated controls, and no assumption of absence if traversal
// is incomplete. Paths remain relative to the same pinned window.
std::vector<Item> appearance_witnesses(HWND root,DWORD pid,const uint16_t* id){
    struct Pending{ComPtr<IUIAutomationElement> e;std::vector<uint32_t> path;};
    auto& u=session().uia;
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"appearance walker");
    std::vector<Pending> queue;queue.push_back({path_element(root,pid,nullptr,0),{}});
    std::vector<Item> result;
    const auto deadline=Clock::now()+std::chrono::seconds(2);
    for(size_t i=0;i<queue.size();++i){
        need(Clock::now()<deadline,"appearance traversal deadline");
        auto cur=queue[i].e;auto path=queue[i].path;
        int owner=0;BOOL secret=TRUE,hidden=TRUE;
        hr(cur->get_CurrentProcessId(&owner),"appearance PID");
        if(DWORD(owner)!=pid)continue;
        hr(cur->get_CurrentIsPassword(&secret),"appearance password");
        if(secret)continue;
        hr(cur->get_CurrentIsOffscreen(&hidden),"appearance visibility");
        if(i&&!hidden){
            Bstr current_id;hr(cur->get_CurrentAutomationId(&current_id.p),"appearance ID");
            size_t len=0;while(id[len])++len;
            if(SysStringLen(current_id.p)==len&&(len==0||std::memcmp(current_id.p,id,len*2)==0)){
                OdNode n{};
                need(node(cur.Get(),pid,n,false,true),"appearance witness identity unavailable");
                need(text_eq(n.id,id),"appearance witness changed during discovery");
                n.path_len=static_cast<uint32_t>(path.size());std::copy(path.begin(),path.end(),n.path);
                result.push_back({cur,n});need(result.size()<=1,"ambiguous appearance witness");
            }
        }
        ComPtr<IUIAutomationElement> child;hr(walker->GetFirstChildElement(cur.Get(),child.GetAddressOf()),"appearance children");
        uint32_t sibling=0;
        while(child){
            need(path.size()<24&&sibling<512&&queue.size()<512&&Clock::now()<deadline,"appearance traversal incomplete");
            auto p=path;p.push_back(sibling++);queue.push_back({child,std::move(p)});
            ComPtr<IUIAutomationElement> next;hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"appearance sibling");child=next;
        }
    }
    return result;
}
// One activation, revalidated twice and never replayed. The outcome is not
// judged here: the caller compares complete observations before and after.
// how: 0 invoke, 1 open, 2 page down, 3 page up, 4 toggle, 5 select, 6 close.
// A classic list box marks an entry when asked to, but only a click tells the
// application. Send the notice that a click sends, or the selection has no effect.
void tell_list_owner(HWND root,DWORD pid,IUIAutomationElement* entry){
    ComPtr<IUIAutomationTreeWalker> up;if(FAILED(session().uia->get_ControlViewWalker(up.GetAddressOf())))return;
    ComPtr<IUIAutomationElement> list;UIA_HWND h=nullptr;wchar_t cls[64]{};
    if(FAILED(up->GetParentElement(entry,list.GetAddressOf()))||!list||FAILED(list->get_CurrentNativeWindowHandle(&h))||!h)return;
    auto box=reinterpret_cast<HWND>(h);
    if(!child_hwnd(root,pid,box)||!RealGetWindowClassW(box,cls,64)||_wcsicmp(cls,L"ListBox")!=0||!(GetWindowLongPtrW(box,GWL_STYLE)&LBS_NOTIFY))return;
    DWORD_PTR done=0;need(SendMessageTimeoutW(GetParent(box),WM_COMMAND,MAKEWPARAM(GetDlgCtrlID(box),LBN_SELCHANGE),reinterpret_cast<LPARAM>(box),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1500,&done)!=0,"the application did not take the selection; outcome uncertain");
}
extern "C" const char* od_uia_press(uintptr_t h,uint32_t pid,const OdNode* target,int how,uint64_t* dispatch,uint64_t* prepare) noexcept {
    const char* phase="resolve";
    try{
        HWND root=reinterpret_cast<HWND>(h);auto overall=Clock::now();
        auto t=exact(root,pid,*target);
        phase="pre-dispatch revalidation";
        fresh(root,pid,t,*target);
        OdNode now{};need(node(t.e.Get(),pid,now,true,target->path_len!=0)&&identity(now,*target),"control is no longer available");
        phase="dispatch";auto start=Clock::now();
        auto ready=[&]{start=Clock::now();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();};
        if(how==0){auto p=pattern<IUIAutomationInvokePattern>(t.e.Get(),UIA_InvokePatternId);need(bool(p),"invoke unavailable");ready();hr(p->Invoke(),"invoke failed");}
        else if(how==1||how==6){
            auto p=pattern<IUIAutomationExpandCollapsePattern>(t.e.Get(),UIA_ExpandCollapsePatternId);need(bool(p),"open unavailable");
            ExpandCollapseState state;hr(p->get_CurrentExpandCollapseState(&state),"open state");
            need(state==(how==1?ExpandCollapseState_Collapsed:ExpandCollapseState_Expanded),"it is already so");
            ready();hr(how==1?p->Expand():p->Collapse(),"open failed");
        }
        else if(how==2||how==3){
            auto p=pattern<IUIAutomationScrollPattern>(t.e.Get(),UIA_ScrollPatternId);need(bool(p),"scroll unavailable");
            ready();hr(p->Scroll(ScrollAmount_NoAmount,how==2?ScrollAmount_LargeIncrement:ScrollAmount_LargeDecrement),"scroll failed");
        }
        else if(how==4){auto p=pattern<IUIAutomationTogglePattern>(t.e.Get(),UIA_TogglePatternId);need(bool(p),"toggle unavailable");ready();hr(p->Toggle(),"toggle failed");}
        else if(how==5){auto p=pattern<IUIAutomationSelectionItemPattern>(t.e.Get(),UIA_SelectionItemPatternId);need(bool(p),"select unavailable");ready();hr(p->Select(),"select failed");}
        else if(how==7){
            // The one key that goes to whatever has the keyboard, so that has to be this field.
            BOOL secret=TRUE;hr(t.e->get_CurrentIsPassword(&secret),"field state");need(!secret,"password field refused");
            HWND top=GetAncestor(root,GA_ROOT);
            bring_front(top);
            hr(t.e->SetFocus(),"focus failed");
            bool focused=false;
            for(int tries=0;tries<40&&!focused;++tries){
                ComPtr<IUIAutomationElement> now_focused;BOOL equal=FALSE;
                focused=GetForegroundWindow()==top&&SUCCEEDED(session().uia->GetFocusedElement(now_focused.GetAddressOf()))&&now_focused
                    &&SUCCEEDED(session().uia->CompareElements(t.e.Get(),now_focused.Get(),&equal))&&equal;
                if(!focused)Sleep(10);
            }
            need(focused,"the field could not take the keyboard");
            for(int key:{VK_CONTROL,VK_MENU,VK_SHIFT,VK_LWIN,VK_RWIN})need(!(GetAsyncKeyState(key)&0x8000),"another key is held down");
            INPUT keys[2]{};keys[0].type=keys[1].type=INPUT_KEYBOARD;keys[0].ki.wVk=keys[1].ki.wVk=VK_RETURN;keys[1].ki.dwFlags=KEYEVENTF_KEYUP;
            ready();
            UINT sent=SendInput(2,keys,sizeof(INPUT));
            if(sent==1)SendInput(1,&keys[1],sizeof(INPUT)); // release only
            need(sent==2,"key delivery incomplete");
        }
        else throw std::runtime_error("unknown press");
        if(how==5)tell_list_owner(root,pid,t.e.Get());
        *dispatch=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-start).count();
        return nullptr;
    }catch(const std::exception& e){
        static thread_local char msg[320];
        std::snprintf(msg,sizeof(msg),"UIA press failed during %s: %.220s",phase,e.what());
        return msg;
    }catch(...){return "UIA press failed; outcome uncertain";}
}
extern "C" const char* od_uia_invoke_appear(uintptr_t h,uint32_t pid,const OdNode* target,const uint16_t* id,const uint16_t* expected,int disappear,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify_us) noexcept {
    const char* phase="resolve";
    try{
        HWND root=reinterpret_cast<HWND>(h);auto overall=Clock::now();
        need(disappear==0||disappear==1,"invalid appearance mode");
        need(!disappear||(target->path_len&&target->hwnd),"disappearance requires native path target");
        HWND trigger=reinterpret_cast<HWND>(static_cast<uintptr_t>(target->hwnd));
        if(disappear)need(child_hwnd(root,pid,trigger),"disappearance trigger scope");
        // Keep the established hosted/legacy route for selectors without a
        // path. Exact-path targets use bounded, dedicated witness discovery.
        if(target->path_len){
            auto approved_root=path_element(root,pid,nullptr,0);
            auto t=exact(root,pid,*target);
            need(t.n.role==50000&&(t.n.flags&16),"appearance target lacks invoke");
            need(appearance_witnesses(root,pid,id).empty(),"appearance witness already visible");
            phase="pre-dispatch revalidation";
            fresh(root,pid,t,*target);
            need(appearance_witnesses(root,pid,id).empty(),"appearance witness already visible");
            fresh(root,pid,t,*target);
            auto p=pattern<IUIAutomationInvokePattern>(t.e.Get(),UIA_InvokePatternId);need(bool(p),"appearance invoke unavailable");
            phase="dispatch";auto start=Clock::now();hr(p->Invoke(),"appearance invoke failed");
            auto done=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(done-start).count();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
            phase="verify";auto deadline=done+std::chrono::milliseconds(700);
            auto check_root=[&]{
                auto current=path_element(root,pid,nullptr,0);
                BOOL same=FALSE;hr(session().uia->CompareElements(approved_root.Get(),current.Get(),&same),"appearance root identity");
                need(same,"appearance root replaced");
            };
            do{
                check_root();
                // Do not enumerate a tree whose explicitly expected
                // destruction has not yet completed.
                if(disappear&&IsWindow(trigger)){Sleep(5);continue;}
                auto matches=appearance_witnesses(root,pid,id);
                if(matches.size()==1){
                    auto& witness=matches.front();
                    need(witness.n.role==50020&&text_eq(witness.n.name,expected),"appearance label mismatch");
                    if(disappear){
                        // The original native trigger must actually cease to
                        // exist. Hidden, moved, replaced-in-place, or merely
                        // renamed controls are not accepted as disappearance.
                        need(!IsWindow(trigger),"disappearance trigger returned");
                        // Appearance witness is a new observation, not an
                        // action selector. Confirm a second complete inventory
                        // and live identity instead of reusing a sibling index
                        // captured while the application changed its tree.
                        Sleep(15);
                        check_root();
                        auto current=appearance_witnesses(root,pid,id);
                        if(current.empty()){Sleep(5);continue;}
                        auto& next=current.front();
                        need(next.n.role==50020&&text_eq(next.n.name,expected),"appearance label mismatch");
                        BOOL same=FALSE;
                        hr(session().uia->CompareElements(witness.e.Get(),next.e.Get(),&same),"appearance witness stability");
                        if(!same||!identity(witness.n,next.n)){Sleep(5);continue;}
                        need(within_root(root,pid,next.e.Get()),"appearance witness outside approved root");
                        OdNode state{};
                        need(node(next.e.Get(),pid,state,false,true)&&identity(state,next.n),"appearance witness identity changed");
                        check_root();
                        need(!IsWindow(trigger),"disappearance trigger returned");
                    }else{fresh(root,pid,t,*target);fresh(root,pid,witness,witness.n);}
                    *verify_us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-done).count();return nullptr;
                }
                Sleep(5);
            }while(Clock::now()<deadline);
            return disappear?"trigger disappearance and witness not jointly verified; outcome uncertain":"appearance witness absent; outcome uncertain";
        }
        auto first=scan(root,pid,false);auto t=exact_from(first,pid,*target);
        need(t.n.role==50000&&(t.n.flags&16),"appearance target lacks invoke");
        auto absent=[&](const std::vector<Item>& items){for(auto& x:items)need(!text_eq(x.n.id,id),"appearance witness already visible");};
        absent(first);
        auto current=scan(root,pid,false);fresh_from(current,pid,t,*target);absent(current);
        auto p=pattern<IUIAutomationInvokePattern>(t.e.Get(),UIA_InvokePatternId);need(bool(p),"appearance invoke unavailable");
        phase="dispatch";auto start=Clock::now();hr(p->Invoke(),"appearance invoke failed");
        auto done=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(done-start).count();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        phase="verify";auto deadline=done+std::chrono::milliseconds(700);
        do{
            auto after=scan(root,pid,false);int count=0;Item witness{};
            for(auto& x:after)if(text_eq(x.n.id,id)){witness=x;++count;}
            need(count<=1,"ambiguous appearance witness");
            if(count==1){
                need(witness.n.role==50020&&text_eq(witness.n.name,expected),"appearance label mismatch");
                fresh_from(after,pid,t,*target);fresh_from(after,pid,witness,witness.n);
                *verify_us=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-done).count();return nullptr;
            }
            Sleep(5);
        }while(Clock::now()<deadline);
        return "appearance witness absent; outcome uncertain";
    }catch(const std::exception& e){static thread_local char message[256];std::snprintf(message,sizeof(message),"UIA appearance refused or failed; outcome uncertain (%s): %.150s",phase,e.what());return message;}
    catch(...){return "UIA appearance failed; outcome uncertain";}
}


// Pattern-specific state is separate from the legacy string value. A generic
// capability is advertised only when the corresponding provider state is valid.
bool available(IUIAutomationElement* e,PROPERTYID id){
    VARIANT v;VariantInit(&v);HRESULT h=e->GetCurrentPropertyValue(id,&v);bool yes=SUCCEEDED(h)&&v.vt==VT_BOOL&&v.boolVal==VARIANT_TRUE;VariantClear(&v);return yes;
}
// Upstream design references: Terminator tree_builder.rs (MIT),
// LocalDive a11y/uia.py (Apache-2.0). Adapted to one element at a time:
// no subtree prefetch, no cached labels, password values or mutation identity.
static constexpr PROPERTYID capability_properties[]={
    UIA_IsTextPatternAvailablePropertyId,UIA_IsGridPatternAvailablePropertyId,
    UIA_IsGridItemPatternAvailablePropertyId,UIA_IsTablePatternAvailablePropertyId,
    UIA_IsScrollItemPatternAvailablePropertyId,UIA_IsItemContainerPatternAvailablePropertyId,
    UIA_IsVirtualizedItemPatternAvailablePropertyId,UIA_IsLegacyIAccessiblePatternAvailablePropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,UIA_IsScrollPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId
};
ComPtr<IUIAutomationCacheRequest> capability_cache(){
    ComPtr<IUIAutomationCacheRequest> cache;
    hr(session().uia->CreateCacheRequest(cache.GetAddressOf()),"capability cache creation");
    hr(cache->put_TreeScope(TreeScope_Element),"capability cache scope");
    for(auto id:capability_properties)hr(cache->AddProperty(id),"capability cache property");
    return cache;
}
// Unknown cached properties never imply unsupported capabilities.
int cached_availability(IUIAutomationElement* e,PROPERTYID id){
    if(!e)return -1;
    VARIANT v;VariantInit(&v);auto h=e->GetCachedPropertyValueEx(id,TRUE,&v);
    int result=SUCCEEDED(h)&&v.vt==VT_BOOL?(v.boolVal==VARIANT_TRUE?1:0):-1;
    VariantClear(&v);return result;
}
void extended_patterns(IUIAutomationElement* e,OdNode& n,uint32_t mask=0xffffffffu,IUIAutomationElement* cached=nullptr){
    auto has=[&](PROPERTYID id){int v=cached_availability(cached,id);return v<0?available(e,id):v!=0;};
    auto possible=[&](PROPERTYID id){return cached_availability(cached,id)!=0;};

    if(mask&0xff00u){
        if(has(UIA_IsTextPatternAvailablePropertyId))n.capabilities|=256;
        if(has(UIA_IsGridPatternAvailablePropertyId))n.capabilities|=512;
        if(has(UIA_IsGridItemPatternAvailablePropertyId))n.capabilities|=1024;
        if(has(UIA_IsTablePatternAvailablePropertyId))n.capabilities|=2048;
        if(has(UIA_IsScrollItemPatternAvailablePropertyId))n.capabilities|=4096;
        if(has(UIA_IsItemContainerPatternAvailablePropertyId))n.capabilities|=8192;
        if(has(UIA_IsVirtualizedItemPatternAvailablePropertyId))n.capabilities|=16384;
        if(has(UIA_IsLegacyIAccessiblePatternAvailablePropertyId))n.capabilities|=32768;
    }
    if((mask&1)&&possible(UIA_IsRangeValuePatternAvailablePropertyId)){auto r=pattern<IUIAutomationRangeValuePattern>(e,UIA_RangeValuePatternId);
    if(r){BOOL ro=TRUE;double v=0,lo=0,hi=0;
        if(SUCCEEDED(r->get_CurrentIsReadOnly(&ro))&&!ro&&SUCCEEDED(r->get_CurrentValue(&v))&&SUCCEEDED(r->get_CurrentMinimum(&lo))&&SUCCEEDED(r->get_CurrentMaximum(&hi))&&std::isfinite(v)&&std::isfinite(lo)&&std::isfinite(hi)&&lo<=v&&v<=hi&&lo<hi){
            n.capabilities|=1;n.range_value=v;n.range_min=lo;n.range_max=hi;
        }
    }
    }
    if((mask&6)&&possible(UIA_IsScrollPatternAvailablePropertyId)){auto s=pattern<IUIAutomationScrollPattern>(e,UIA_ScrollPatternId);
    if(s){BOOL h=FALSE,v=FALSE;double hp=-1,vp=-1;
        if(SUCCEEDED(s->get_CurrentHorizontallyScrollable(&h))&&h&&SUCCEEDED(s->get_CurrentHorizontalScrollPercent(&hp))&&std::isfinite(hp)&&hp>=0&&hp<=100){n.capabilities|=2;n.scroll_h=hp;}
        if(SUCCEEDED(s->get_CurrentVerticallyScrollable(&v))&&v&&SUCCEEDED(s->get_CurrentVerticalScrollPercent(&vp))&&std::isfinite(vp)&&vp>=0&&vp<=100){n.capabilities|=4;n.scroll_v=vp;}
    }
    }
    if((mask&8)&&possible(UIA_IsExpandCollapsePatternAvailablePropertyId)){auto x=pattern<IUIAutomationExpandCollapsePattern>(e,UIA_ExpandCollapsePatternId);
    if(x){ExpandCollapseState st;if(SUCCEEDED(x->get_CurrentExpandCollapseState(&st))&&(st==ExpandCollapseState_Collapsed||st==ExpandCollapseState_Expanded)){n.capabilities|=8;n.expand_state=st==ExpandCollapseState_Expanded?1:0;}}
    }
    if((mask&16)&&possible(UIA_IsTogglePatternAvailablePropertyId)){auto p=pattern<IUIAutomationTogglePattern>(e,UIA_TogglePatternId);if(p){ToggleState state;if(SUCCEEDED(p->get_CurrentToggleState(&state))&&(state==ToggleState_On||state==ToggleState_Off)){n.capabilities|=16;n.toggle_state=state==ToggleState_On?1:0;}}}
    if((mask&32)&&possible(UIA_IsSelectionItemPatternAvailablePropertyId)){auto p=pattern<IUIAutomationSelectionItemPattern>(e,UIA_SelectionItemPatternId);if(p){BOOL selected=FALSE,multi=TRUE;ComPtr<IUIAutomationElement> container;
        if(SUCCEEDED(p->get_CurrentIsSelected(&selected))&&SUCCEEDED(p->get_CurrentSelectionContainer(container.GetAddressOf()))&&container){
            int ep=0,cp=0;auto sp=pattern<IUIAutomationSelectionPattern>(container.Get(),UIA_SelectionPatternId);
            if(sp&&SUCCEEDED(e->get_CurrentProcessId(&ep))&&SUCCEEDED(container->get_CurrentProcessId(&cp))&&ep==cp&&SUCCEEDED(sp->get_CurrentCanSelectMultiple(&multi))&&!multi){n.capabilities|=32;n.selected_state=selected?1:0;}
        }
    }}
}

bool classic_text(HWND root,DWORD pid,HWND h);
bool report_grid(HWND root,DWORD pid,HWND h);
// Read a single bounded sibling page, without enumerating unrelated branches.
// A page is not an atomic whole-tree snapshot. Parent identity is checked both
// before and after reading; excluded children still consume raw indices.
extern "C" const char* od_uia_page(uintptr_t h,uint32_t pid,const uint32_t* path,uint32_t length,const int32_t* parent_id,uint32_t parent_n,uint32_t offset,uint32_t limit,OdNode* out,uint32_t* count,uint32_t* next_offset,uint32_t* skipped,uint32_t* identity_skipped,OdNode* parent_out,uint32_t cached_mode,const uint16_t* const* exact_ids,uint32_t id_count,const uint16_t* exact_name) noexcept {
    try{
        need(length<24&&offset<512&&limit>0&&limit<=16&&parent_n<=32&&(length==0||parent_n>0),"invalid page bounds");
        HWND root=reinterpret_cast<HWND>(h);
        auto parent=path_element(root,pid,path,length);OdNode parent_node{};runtime_id(parent.Get(),parent_node);
        Bstr parent_name;hr(parent->get_CurrentName(&parent_name.p),"page parent name");if(!bounded_bstr(parent_node.name,parent_name.p))parent_node.flags|=256;
        if(parent_n)need(parent_node.n==int(parent_n)&&std::equal(parent_id,parent_id+parent_n,parent_node.runtime),"stale page parent");
        auto& u=session().uia;ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"page walker");
        ComPtr<IUIAutomationElement> child;hr(walker->GetFirstChildElement(parent.Get(),child.GetAddressOf()),"page first child");
        need(cached_mode<=3&&id_count<=4&&(!id_count||exact_ids),"unknown page discovery mode or filter budget");
        ComPtr<IUIAutomationCacheRequest> cache;if(cached_mode&1)cache=capability_cache();
        uint32_t i=0;*count=0;*skipped=0;*identity_skipped=0;
        while(child&&i<offset){ComPtr<IUIAutomationElement> next;hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"page skip");child=next;++i;}
        need(i==offset,"stale page offset");
        while(child&&i<offset+limit&&i<512){
            int cp=0;BOOL password=TRUE,off=TRUE;
            hr(child->get_CurrentProcessId(&cp),"page PID");
            if(DWORD(cp)==pid){hr(child->get_CurrentIsPassword(&password),"page password");hr(child->get_CurrentIsOffscreen(&off),"page visibility");}
            if(DWORD(cp)==pid&&!password&&!off){
              try{
                OdNode n{};bool candidate=true;
                if(id_count){
                    Bstr id;hr(child->get_CurrentAutomationId(&id.p),"search exact ID");
                    candidate=false;
                    for(uint32_t j=0;j<id_count;j++){
                        const uint16_t* exact_id=exact_ids[j];need(exact_id!=nullptr,"null exact ID filter");
                        size_t len=0;while(exact_id[len])++len;
                        if(SysStringLen(id.p)==len&&(len==0||std::memcmp(id.p,exact_id,len*2)==0)){candidate=true;break;}
                    }
                }
                if(candidate&&exact_name){
                    Bstr name;hr(child->get_CurrentName(&name.p),"search exact name");
                    size_t len=0;while(exact_name[len])++len;
                    candidate=SysStringLen(name.p)==len&&(len==0||std::memcmp(name.p,exact_name,len*2)==0);
                }
                if(!candidate){
                    // The exact ID/name filters have already excluded this
                    // element from EVERY query in this traversal. Keep the
                    // live structural identity and child-presence only;
                    // do not fetch unrelated label, value or pattern data.
                    // This is never an actionable target. The next page
                    // resolves its parent independently and reads its name.
                    hr(child->get_CurrentControlType(&n.role),"page role");
                    runtime_id(child.Get(),n);
                    n.flags|=2048;
                }else if(node(child.Get(),pid,n,true,true)){
                    ComPtr<IUIAutomationElement> cached;
                    if(cache)hr(child->BuildUpdatedCache(cache.Get(),cached.GetAddressOf()),"bounded capability cache refresh");
                    extended_patterns(child.Get(),n,0xffffffffu,cached.Get());
                    n.hwnd=physical_handle(root,pid,child.Get());if(!n.hwnd&&(n.flags&32))n.container=selection_container(root,pid,child.Get());
                    // Expose the mapped provider for role/ID-scoped structured goals.
                    // The normal SelectionItem contract requires a single-select
                    // container. Standard radio buttons instead have OS group semantics.
                    if(n.hwnd&&n.role==UIA_RadioButtonControlTypeId&&(n.flags&32)&&!(n.capabilities&32)){
                        auto b=auto_button(root,pid,n,child.Get());
                        if(b.hwnd){
                            need(b.checked==(n.value[0]=='1'),"radio observation disagrees with native state");
                            n.capabilities|=32;n.selected_state=b.checked?1:0;
                        }
                    }
                    if(n.hwnd&&n.role==UIA_ComboBoxControlTypeId&&(n.flags&64)&&!(n.capabilities&8)){
                        bool state=false;
                        if(native_combo_state(root,pid,reinterpret_cast<HWND>(static_cast<uintptr_t>(n.hwnd)),state)){
                            need(state==(n.value[0]=='1'),"combo observation disagrees with native state");
                            n.capabilities|=8;n.expand_state=state?1:0;
                        }
                    }
                    if(n.hwnd){auto h=reinterpret_cast<HWND>(static_cast<uintptr_t>(n.hwnd));if(classic_text(root,pid,h))n.capabilities|=65536u;if(report_grid(root,pid,h))n.capabilities|=131072u;}
                }else{
                    // Structural metadata only. No Value or Text pattern read
                    // on unknown/disabled roles and no password labels.
                    n={};hr(child->get_CurrentControlType(&n.role),"page role");runtime_id(child.Get(),n);
                    Bstr name,id;hr(child->get_CurrentName(&name.p),"page name");hr(child->get_CurrentAutomationId(&id.p),"page ID");
                    if(!bounded_bstr(n.name,name.p)||!bounded_bstr(n.id,id.p)){n.flags|=256;std::memset(n.name,0,sizeof(n.name));std::memset(n.id,0,sizeof(n.id));}
                }
                if(!candidate)n.flags|=2048;
                if(cached_mode&2){ComPtr<IUIAutomationElement> first;hr(walker->GetFirstChildElement(child.Get(),first.GetAddressOf()),"search child presence");if(first)n.flags|=1024;}
                n.path_len=length+1;std::copy(path,path+length,n.path);n.path[length]=i;
                out[(*count)++]=n;
              }catch(const IdentityUnavailable&){
                // An invalid ID never becomes a target or a traversable parent.
                // Record the inaccessible branch explicitly; all other errors
                // still fail the entire page. Never substitute a synthetic ID.
                ++*skipped;++*identity_skipped;
              }
            }else ++*skipped;
            ComPtr<IUIAutomationElement> next;hr(walker->GetNextSiblingElement(child.Get(),next.GetAddressOf()),"page sibling");child=next;++i;
        }
        *next_offset=child?i:UINT32_MAX;*parent_out=parent_node;
        auto fresh=path_element(root,pid,path,length);OdNode after{};runtime_id(fresh.Get(),after);BOOL same=FALSE;
        hr(u->CompareElements(parent.Get(),fresh.Get(),&same),"page parent comparison");
        need(same&&after.n==parent_node.n&&std::equal(after.runtime,after.runtime+after.n,parent_node.runtime),"page parent replaced");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA page refused or incomplete: %.190s",e.what());return msg;}
    catch(...){return "UIA page failed or incomplete";}
}

bool close_number(double a,double b){return std::isfinite(a)&&std::isfinite(b)&&std::fabs(a-b)<=1e-7;}
double extended_value(const OdNode& n,int op){
    need(op>=1&&op<=6&&(n.capabilities&(1u<<(op-1))),"generic pattern unavailable");
    if(op==1)return n.range_value;if(op==2)return n.scroll_h;if(op==3)return n.scroll_v;if(op==4)return n.expand_state;if(op==5)return n.toggle_state;return n.selected_state;
}
// Verify a virtual selection container is inside the approved ControlView,
// not simply owned by the same process. Every ancestor is PID-bound.
bool within_root(HWND root,DWORD pid,IUIAutomationElement* element){
    auto& u=session().uia;auto top=path_element(root,pid,nullptr,0);
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"container walker");
    ComPtr<IUIAutomationElement> cur(element);
    for(int depth=0;cur&&depth<=24;++depth){
        int owner=0;BOOL password=TRUE;hr(cur->get_CurrentProcessId(&owner),"container PID");hr(cur->get_CurrentIsPassword(&password),"container password");
        if(DWORD(owner)!=pid||password)return false;
        BOOL same=FALSE;hr(u->CompareElements(cur.Get(),top.Get(),&same),"container ancestry comparison");if(same)return true;
        ComPtr<IUIAutomationElement> parent;hr(walker->GetParentElement(cur.Get(),parent.GetAddressOf()),"container parent");cur=parent;
    }return false;
}
ComPtr<IUIAutomationElement> single_container(HWND root,DWORD pid,IUIAutomationSelectionItemPattern* p){
    ComPtr<IUIAutomationElement> parent;hr(p->get_CurrentSelectionContainer(parent.GetAddressOf()),"generic selection container");
    need(parent&&within_root(root,pid,parent.Get()),"selection container outside approved root");
    auto sp=pattern<IUIAutomationSelectionPattern>(parent.Get(),UIA_SelectionPatternId);need(bool(sp),"selection container pattern missing");
    BOOL multi=TRUE;hr(sp->get_CurrentCanSelectMultiple(&multi),"generic selection cardinality");need(!multi,"multi-select unsupported");return parent;
}
extern "C" const char* od_uia_transition(uintptr_t h,uint32_t pid,const OdNode* target,int op,double expected,double value,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify,OdNode* post_target) noexcept{
    const char* phase="resolve";
    try{
        auto overall=Clock::now();HWND root=reinterpret_cast<HWND>(h);
        need(target->path_len&&std::isfinite(expected)&&std::isfinite(value)&&!close_number(expected,value),"invalid generic transition");
        need(op>=1&&op<=6,"invalid transition pattern");const uint32_t mask=(op==2||op==3)?6u:(1u<<(op-1));
        auto first=path_exact(root,pid,*target);
        // Keep the same action and permission protocol for structured goals.
        // Resolve the provider before mutation. Never replay an uncertain write.
        if(target->hwnd&&((op==5&&target->role==UIA_CheckBoxControlTypeId)||
                          (op==6&&target->role==UIA_RadioButtonControlTypeId)||
                          (op==4&&target->role==UIA_ComboBoxControlTypeId))){
            bool state=false;
            bool mapped=op==4?native_combo_state(root,pid,reinterpret_cast<HWND>(static_cast<uintptr_t>(target->hwnd)),state):
                auto_button(root,pid,*target,first.e.Get()).hwnd!=nullptr;
            if(mapped){
                need((expected==0||expected==1)&&(value==0||value==1)&&(op!=6||value==1),"invalid mapped transition");
                const uint16_t zero[]={'0',0},one[]={'1',0};
                int route=0;
                const auto before=Clock::now();
                auto err=od_uia_change(h,pid,target,op==4?6:op==5?2:4,expected?one:zero,value?one:zero,
                    value?one:zero,nullptr,dispatch,prepare,verify,post_target,&route);
                if(!err){
                    *prepare+=std::chrono::duration_cast<std::chrono::microseconds>(before-overall).count();
                    if(route==2)post_target->flags|=0x20000000;
                    if(op==4)post_target->flags|=0x10000000;
                }
                return err;
            }
        }
        extended_patterns(first.e.Get(),first.n,mask);
        need(close_number(extended_value(first.n,op),expected),"generic precondition mismatch");
        auto live=path_exact(root,pid,*target);BOOL same=FALSE;hr(session().uia->CompareElements(first.e.Get(),live.e.Get(),&same),"generic identity comparison");need(same,"generic target replaced");
        extended_patterns(live.e.Get(),live.n,mask);need(close_number(extended_value(live.n,op),expected),"generic precondition changed");
        auto approved_parent=pin_action_ancestry(root,pid,*target,live.e.Get());
        ComPtr<IUIAutomationElement> approved_container;
        phase="dispatch";auto start=Clock::now();
        if(op==1){
            need(value>=live.n.range_min&&value<=live.n.range_max,"range outside provider bounds");
            auto p=pattern<IUIAutomationRangeValuePattern>(live.e.Get(),UIA_RangeValuePatternId);need(bool(p),"range unavailable");
            start=Clock::now();hr(p->SetValue(value),"range set failed");
        }else if(op==2||op==3){
            need(value>=0&&value<=100,"scroll outside percentage range");
            auto p=pattern<IUIAutomationScrollPattern>(live.e.Get(),UIA_ScrollPatternId);need(bool(p),"scroll unavailable");
            start=Clock::now();hr(p->SetScrollPercent(op==2?value:-1.0,op==3?value:-1.0),"scroll set failed");
        }else if(op==4){
            need(value==0||value==1,"invalid expand state");
            auto p=pattern<IUIAutomationExpandCollapsePattern>(live.e.Get(),UIA_ExpandCollapsePatternId);need(bool(p),"expand unavailable");
            start=Clock::now();if(value==1)hr(p->Expand(),"generic expand failed");else hr(p->Collapse(),"generic collapse failed");
        }else if(op==5){
            need((expected==0||expected==1)&&(value==0||value==1),"invalid toggle transition");
            auto p=pattern<IUIAutomationTogglePattern>(live.e.Get(),UIA_TogglePatternId);need(bool(p),"toggle unavailable");
            start=Clock::now();hr(p->Toggle(),"generic toggle failed");
        }else if(op==6){
            need(expected==0&&value==1,"only explicit single-item selection supported");
            auto p=pattern<IUIAutomationSelectionItemPattern>(live.e.Get(),UIA_SelectionItemPatternId);need(bool(p),"selection unavailable");
            approved_container=single_container(root,pid,p.Get());
            BOOL old=TRUE;hr(p->get_CurrentIsSelected(&old),"generic selection precondition");need(!old,"selection precondition changed");
            start=Clock::now();hr(p->Select(),"generic selection failed");
        }else throw std::runtime_error("invalid generic pattern");
        auto done=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(done-start).count();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        phase="verify";
        do{
            OdNode state{};
            if(node(live.e.Get(),pid,state,false,true)){
                extended_patterns(live.e.Get(),state,mask);
                if(close_number(extended_value(state,op),value)){
                    OdNode key=*target;if(op==4)std::memcpy(key.name,state.name,sizeof(key.name));
                    auto after=post_same_ancestry(root,pid,key,live.e.Get(),approved_parent);
                    extended_patterns(after.e.Get(),after.n,mask);need(close_number(extended_value(after.n,op),value),"generic state changed");
                    if(op==2&&(live.n.capabilities&4))need((after.n.capabilities&4)&&close_number(after.n.scroll_v,live.n.scroll_v),"vertical scroll side effect");
                    if(op==3&&(live.n.capabilities&2))need((after.n.capabilities&2)&&close_number(after.n.scroll_h,live.n.scroll_h),"horizontal scroll side effect");
                    if(op==6){auto p=pattern<IUIAutomationSelectionItemPattern>(after.e.Get(),UIA_SelectionItemPatternId);need(bool(p),"selection disappeared");auto parent=single_container(root,pid,p.Get());BOOL same_container=FALSE;hr(session().uia->CompareElements(approved_container.Get(),parent.Get(),&same_container),"selection container comparison");need(same_container,"selection container replaced");}
                    *post_target=key;*verify=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-done).count();return nullptr;
                }
            }
            Sleep(5);
        }while(Clock::now()<done+std::chrono::milliseconds(700));
        return "generic postcondition failed; outcome uncertain";
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA generic transition (%s): %.180s",phase,e.what());return msg;}
    catch(...){return "generic transition failed; outcome uncertain";}
}

// Fresh exact state predicate for an explicitly approved whole-window
// transition. Raw FindAll includes duplicates hidden from ControlView;
// ambiguity or unavailable identity is terminal, not a fuzzy fallback.
Item state_predicate(HWND root,DWORD pid,const OdNode& key,IUIAutomationElement* approved_root,IUIAutomationElement* retained,bool* retained_match,int op,bool before_dispatch){
    auto top=path_element(root,pid,nullptr,0);
    auto& u=session().uia;BOOL same=FALSE;
    hr(u->CompareElements(top.Get(),approved_root,&same),"predicate root identity");
    need(same,"predicate root replaced");
    VARIANT role{};role.vt=VT_I4;role.lVal=key.role;
    Bstr name,id;name.p=SysAllocString(reinterpret_cast<const wchar_t*>(key.name));
    id.p=SysAllocString(reinterpret_cast<const wchar_t*>(key.id));
    need(name.p&&id.p,"predicate labels allocation");
    VARIANT nv{},iv{};nv.vt=VT_BSTR;nv.bstrVal=name.p;iv.vt=VT_BSTR;iv.bstrVal=id.p;
    ComPtr<IUIAutomationCondition> rc,nc,ic,rn,all;
    hr(u->CreatePropertyCondition(UIA_ControlTypePropertyId,role,rc.GetAddressOf()),"predicate role");
    hr(u->CreatePropertyCondition(UIA_NamePropertyId,nv,nc.GetAddressOf()),"predicate name");
    hr(u->CreatePropertyCondition(UIA_AutomationIdPropertyId,iv,ic.GetAddressOf()),"predicate ID");
    hr(u->CreateAndCondition(rc.Get(),nc.Get(),rn.GetAddressOf()),"predicate role and name");
    hr(u->CreateAndCondition(rn.Get(),ic.Get(),all.GetAddressOf()),"predicate identity filter");
    ComPtr<IUIAutomationElementArray> items;
    hr(top->FindAll(TreeScope_Descendants,all.Get(),items.GetAddressOf()),"predicate fresh search");
    int count=0;need(bool(items),"predicate inventory absent");
    hr(items->get_Length(&count),"predicate count");need(count>=0&&count<=64,"predicate target inventory budget");
    if(retained_match)*retained_match=false;
    if(count==0)return {};
    auto read_item=[&](int index){
        Item item{};hr(items->GetElement(index,item.e.GetAddressOf()),"predicate item");
        need(item.e&&within_root(root,pid,item.e.Get()),"predicate item outside approved root");
        need(node(item.e.Get(),pid,item.n,false,true),"predicate target not observable");
        need(item.n.role==key.role&&text_eq(item.n.name,key.name)&&text_eq(item.n.id,key.id),"predicate metadata changed");
        return item;
    };
    // Before dispatch, distinct logical targets are always ambiguous.
    // Some providers enumerate the very same native element more than
    // once. Collapse only entries with independent native-handle mapping,
    // exact full runtime identity, COM equality and agreeing live state.
    // Never collapse provider-only or conflicting representations.
    if(count==1)return read_item(0);
    need(retained&&retained_match,"predicate target ambiguous");
    Item match{};int matches=0;
    const uint32_t mask=1u<<(op-1);
    for(int i=0;i<count;++i){
        ComPtr<IUIAutomationElement> candidate;
        hr(items->GetElement(i,candidate.GetAddressOf()),"predicate candidate");
        need(bool(candidate),"predicate candidate missing");
        BOOL same=FALSE;hr(u->CompareElements(retained,candidate.Get(),&same),"predicate retained comparison");
        if(!same){need(!before_dispatch,"predicate target ambiguous");continue;}
        auto item=read_item(i);
        need(identity(item.n,key),"predicate retained identity changed");
        if(key.hwnd)need(physical_handle(root,pid,item.e.Get())==key.hwnd,"predicate retained native mapping changed");
        extended_patterns(item.e.Get(),item.n,mask);
        if(matches){
            need(key.hwnd!=0,"predicate retained identity ambiguous");
            same=FALSE;hr(u->CompareElements(match.e.Get(),item.e.Get(),&same),"predicate alias comparison");
            need(same&&identity(match.n,item.n)&&physical_handle(root,pid,match.e.Get())==key.hwnd
                &&close_number(extended_value(match.n,op),extended_value(item.n,op)),"predicate aliases disagree");
        }else match=item;
        ++matches;
    }
    need(matches>0,"predicate target ambiguous");
    if(before_dispatch)need(matches==count,"predicate target ambiguous");
    if(matches>1){
        // A fresh HWND lookup must independently confirm this group.
        ComPtr<IUIAutomationElement> native;
        hr(u->ElementFromHandle(reinterpret_cast<HWND>(static_cast<uintptr_t>(key.hwnd)),native.GetAddressOf()),"predicate alias native lookup");
        need(native&&within_root(root,pid,native.Get()),"predicate alias native scope");
        BOOL same=FALSE;hr(u->CompareElements(retained,native.Get(),&same),"predicate alias native comparison");
        OdNode fresh{};
        need(same&&node(native.Get(),pid,fresh,false,true)&&identity(fresh,key)&&physical_handle(root,pid,native.Get())==key.hwnd,"predicate alias native identity");
        extended_patterns(native.Get(),fresh,mask);
        need(close_number(extended_value(fresh,op),extended_value(match.n,op)),"predicate alias native state conflict");
        match={native,fresh};
    }
    *retained_match=true;
    return match;
}
extern "C" const char* od_uia_observed_transition(uintptr_t h,uint32_t pid,const OdNode* target,int op,double expected,double value,uint64_t* dispatch,uint64_t* prepare,uint64_t* verify) noexcept{
    const char* phase="resolve";
    try{
        auto overall=Clock::now();HWND root=reinterpret_cast<HWND>(h);
        need(target->path_len&&target->name[0]&&target->id[0]&&(op==4||op==5)&&(expected==0||expected==1)&&(value==0||value==1)&&expected!=value,"invalid observed transition");
        const uint32_t mask=1u<<(op-1);
        auto top=path_element(root,pid,nullptr,0);
        auto before=path_exact(root,pid,*target);
        auto check_before=[&]{
            bool aliases=false;
            auto p=state_predicate(root,pid,*target,top.Get(),before.e.Get(),&aliases,op,true);
            need(bool(p.e),"predicate target absent before dispatch");
            BOOL same=FALSE;hr(session().uia->CompareElements(before.e.Get(),p.e.Get(),&same),"predicate pre-action identity");
            need(same&&identity(p.n,*target),"predicate pre-action target changed");
            extended_patterns(p.e.Get(),p.n,mask);
            need(close_number(extended_value(p.n,op),expected),"predicate precondition mismatch");
        };
        check_before();phase="pre-dispatch revalidation";
        auto live=path_exact(root,pid,*target);BOOL same=FALSE;
        hr(session().uia->CompareElements(before.e.Get(),live.e.Get(),&same),"observed target comparison");
        need(same,"observed target replaced");
        check_before();
        extended_patterns(live.e.Get(),live.n,mask);
        need(close_number(extended_value(live.n,op),expected),"observed precondition changed");
        phase="dispatch";auto start=Clock::now();
        if(op==4){
            auto p=pattern<IUIAutomationExpandCollapsePattern>(live.e.Get(),UIA_ExpandCollapsePatternId);
            need(bool(p),"observed expand unavailable");
            start=Clock::now();if(value==1)hr(p->Expand(),"observed expand failed");else hr(p->Collapse(),"observed collapse failed");
        }else{
            auto p=pattern<IUIAutomationTogglePattern>(live.e.Get(),UIA_TogglePatternId);
            need(bool(p),"observed toggle unavailable");
            start=Clock::now();hr(p->Toggle(),"observed toggle failed");
        }
        auto done=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(done-start).count();*prepare=std::chrono::duration_cast<std::chrono::microseconds>(start-overall).count();
        // No reference to the pre-action element is used as a success
        // predicate. Verify the explicitly approved state twice on a
        // stable fresh element. Never send a second mutation.
        phase="verify window state";auto deadline=done+std::chrono::milliseconds(1000);
        do{
            bool retained_a=false;
            auto a=state_predicate(root,pid,*target,top.Get(),before.e.Get(),&retained_a,op,false);
            if(a.e){
                extended_patterns(a.e.Get(),a.n,mask);
                if(close_number(extended_value(a.n,op),value)){
                    Sleep(25);
                    bool retained_b=false;
                    auto b=state_predicate(root,pid,*target,top.Get(),before.e.Get(),&retained_b,op,false);
                    if(b.e){
                        extended_patterns(b.e.Get(),b.n,mask);
                        same=FALSE;hr(session().uia->CompareElements(a.e.Get(),b.e.Get(),&same),"predicate post stability");
                        if(same&&identity(a.n,b.n)&&retained_a==retained_b&&close_number(extended_value(b.n,op),value)){
                            *verify=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-done).count();return nullptr;
                        }
                    }
                }
            }
            Sleep(10);
        }while(Clock::now()<deadline);
        return "observed window state not established; outcome uncertain";
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA observed transition (%s): %.160s",phase,e.what());return msg;}
    catch(...){return "observed transition failed; outcome uncertain";}
}

// Short-lived, read-only WinEvent invalidation subscription. No global hook,
// text, keystroke or screen capture. Events are hints, never target identity.
extern "C" struct OdWatch {uint32_t seen,root_events,other_events,structure,state,overflow;};
struct WatchScope {HWND root;DWORD pid;OdWatch result{};};
static thread_local WatchScope* active_watch=nullptr;
void CALLBACK watch_callback(HWINEVENTHOOK,DWORD event,HWND hwnd,LONG,LONG,DWORD,DWORD){
    auto* s=active_watch;if(!s)return;
    auto& r=s->result;if(r.seen>=4096){r.overflow=1;return;}++r.seen;
    DWORD owner=0;if(hwnd)GetWindowThreadProcessId(hwnd,&owner);
    if(owner==s->pid&&(hwnd==s->root||IsChild(s->root,hwnd)))++r.root_events;
    else ++r.other_events; // destroyed/moved/other process-owned window: unknown
    if(event==EVENT_OBJECT_CREATE||event==EVENT_OBJECT_DESTROY||event==EVENT_OBJECT_SHOW||event==EVENT_OBJECT_HIDE||event==EVENT_OBJECT_REORDER)++r.structure;
    else ++r.state;
}
struct WatchGuard{
    HWINEVENTHOOK hook=nullptr;
    ~WatchGuard(){active_watch=nullptr;if(hook)UnhookWinEvent(hook);}
};
extern "C" const char* od_uia_watch(uintptr_t h,uint32_t pid,uint32_t duration,OdWatch* out) noexcept{
    try{
        need(duration>=100&&duration<=1500&&!active_watch,"invalid event watch");
        HWND root=reinterpret_cast<HWND>(h);DWORD owner=0;GetWindowThreadProcessId(root,&owner);
        need(IsWindow(root)&&owner==pid,"watch root stale");
        WatchScope scope{root,pid};WatchGuard guard;
        // Ensure the current worker thread has a message queue before hooking.
        MSG msg{};PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
        active_watch=&scope;
        guard.hook=SetWinEventHook(EVENT_OBJECT_CREATE,EVENT_OBJECT_VALUECHANGE,nullptr,watch_callback,pid,0,WINEVENT_OUTOFCONTEXT);
        need(guard.hook!=nullptr,"event subscription unavailable");
        auto end=Clock::now()+std::chrono::milliseconds(duration);
        while(Clock::now()<end&&!scope.result.overflow){
            unsigned pumped=0;
            while(pumped++<128&&PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){
                need(msg.message!=WM_QUIT,"event worker quitting");TranslateMessage(&msg);DispatchMessageW(&msg);
                if(Clock::now()>=end||scope.result.overflow)break;
            }
            if(Clock::now()>=end)break;
            auto remaining=std::chrono::duration_cast<std::chrono::milliseconds>(end-Clock::now()).count();
            need(MsgWaitForMultipleObjectsEx(0,nullptr,static_cast<DWORD>(std::max<int64_t>(1,std::min<int64_t>(remaining,25))),QS_ALLINPUT,MWMO_INPUTAVAILABLE)!=WAIT_FAILED,"event message wait failed");
        }
        *out=scope.result;
        active_watch=nullptr;need(UnhookWinEvent(guard.hook)!=0,"event unhook failed");guard.hook=nullptr;
        GetWindowThreadProcessId(root,&owner);need(IsWindow(root)&&owner==pid,"watch root lost");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"event watch failed: %.190s",e.what());return msg;}
    catch(...){return "event watch failed";}
}

extern "C" struct OdRead{int32_t dimensions[4];uint32_t truncated,route;uint16_t text[2049];};
// Scalar native queries only, except system-marshalled WM_GETTEXT.
// No arbitrary message, remote allocation, pointer-valued ListView requests,
// or application-name dispatch. Require the exact discovered physical HWND.
bool native_class(HWND root,DWORD pid,HWND h,const wchar_t* expected){
    wchar_t cls[128]{};return child_hwnd(root,pid,h)&&IsWindowVisible(h)&&IsWindowEnabled(h)&&GetClassNameW(h,cls,128)>0&&_wcsicmp(cls,expected)==0;
}
DWORD_PTR read_message(HWND h,UINT msg,WPARAM w=0,LPARAM l=0){
    DWORD_PTR value=0;need(SendMessageTimeoutW(h,msg,w,l,SMTO_BLOCK|SMTO_ABORTIFHUNG,500,&value)!=0,"native read timeout or failure");return value;
}
bool classic_text(HWND root,DWORD pid,HWND h){
    return native_class(root,pid,h,L"Edit")&&!(GetWindowLongPtrW(h,GWL_STYLE)&ES_PASSWORD);
}
bool report_grid(HWND root,DWORD pid,HWND h){
    if(!native_class(root,pid,h,WC_LISTVIEWW))return false;
    return (GetWindowLongPtrW(h,GWL_STYLE)&LVS_TYPEMASK)==LVS_REPORT;
}
void native_read(HWND root,DWORD pid,const OdNode& target,int op,OdRead& out){
    need(target.hwnd!=0,"native read requires approved physical control");
    HWND h=reinterpret_cast<HWND>(static_cast<uintptr_t>(target.hwnd));
    if(op==1){
        need(classic_text(root,pid,h),"no supported native text reader");
        wchar_t first[2050]{},second[2050]{};
        auto n=read_message(h,WM_GETTEXT,2050,reinterpret_cast<LPARAM>(first));
        need(n<=2049&&first[n]==0&&std::find(first,first+n,L'\0')==first+n,"invalid native text reply");
        need(classic_text(root,pid,h),"native edit identity changed");
        auto m=read_message(h,WM_GETTEXT,2050,reinterpret_cast<LPARAM>(second));
        need(m==n&&std::equal(first,first+n+1,second)&&classic_text(root,pid,h),"native text changed during read");
        out.truncated=n>2048;size_t take=std::min<size_t>(n,2048);
        if(take<n&&take&&first[take-1]>=0xD800&&first[take-1]<=0xDBFF)--take;
        std::memcpy(out.text,first,take*2);out.route=2;
    }else if(op==2||op==4){
        need(report_grid(root,pid,h),"no supported native report-grid reader");
        auto counts=[&](){
            need(report_grid(root,pid,h),"native report identity changed");
            HWND header=reinterpret_cast<HWND>(read_message(h,LVM_GETHEADER));
            need(header&&native_class(root,pid,header,WC_HEADERW)&&IsChild(h,header),"unverified report header");
            auto rows=read_message(h,LVM_GETITEMCOUNT),cols=read_message(header,HDM_GETITEMCOUNT);
            need(rows<=INT32_MAX&&cols<=INT32_MAX,"invalid native report dimensions");
            need(reinterpret_cast<HWND>(read_message(h,LVM_GETHEADER))==header&&report_grid(root,pid,h),"report structure changed");
            return std::make_pair(static_cast<int32_t>(rows),static_cast<int32_t>(cols));
        };
        auto a=counts(),b=counts();need(a==b,"report dimensions changed during read");
        out.dimensions[0]=a.first;out.dimensions[1]=a.second;
        // Report view has rows of items and header-defined columns. This
        // is a native layout observation, NOT a TablePattern claim.
        out.dimensions[2]=0;out.route=3;
    }else throw std::runtime_error("no native fallback for requested pattern");
}
extern "C" const char* od_uia_read_pattern(uintptr_t h,uint32_t pid,const OdNode* target,int op,OdRead* out) noexcept{
    try{
        need(target->path_len>0,"read requires a discovered path");HWND root=reinterpret_cast<HWND>(h);
        auto t=path_exact(root,pid,*target);*out={};out->route=1;
        if(op==1){
            auto p=pattern<IUIAutomationTextPattern>(t.e.Get(),UIA_TextPatternId);
            if(!p){native_read(root,pid,*target,op,*out);}else{
            ComPtr<IUIAutomationTextRange> range;hr(p->get_DocumentRange(range.GetAddressOf()),"document range");need(bool(range),"document range absent");
            Bstr text;hr(range->GetText(2049,&text.p),"bounded text read");
            UINT n=SysStringLen(text.p);need(n<=2049,"provider exceeded bounded text request");
            out->truncated=n>2048;UINT take=std::min<UINT>(n,2048);
            if(take&&take<n&&text.p[take-1]>=0xD800&&text.p[take-1]<=0xDBFF)--take;
            if(take){need(std::find(text.p,text.p+take,L'\0')==text.p+take,"embedded NUL in text");std::memcpy(out->text,text.p,take*2);}
            }
        }else if(op==2||op==4){
            auto p=pattern<IUIAutomationGridPattern>(t.e.Get(),UIA_GridPatternId);
            auto table=op==4?pattern<IUIAutomationTablePattern>(t.e.Get(),UIA_TablePatternId):ComPtr<IUIAutomationTablePattern>{};
            if(!p||(op==4&&!table)){native_read(root,pid,*target,op,*out);}else{
            int rows=0,cols=0;hr(p->get_CurrentRowCount(&rows),"grid rows");hr(p->get_CurrentColumnCount(&cols),"grid columns");need(rows>=0&&cols>=0,"invalid grid dimensions");
            out->dimensions[0]=rows;out->dimensions[1]=cols;
            if(op==4){
                RowOrColumnMajor order;hr(table->get_CurrentRowOrColumnMajor(&order),"table orientation");out->dimensions[2]=static_cast<int32_t>(order);
            }
            }
        }else if(op==3){
            auto p=pattern<IUIAutomationGridItemPattern>(t.e.Get(),UIA_GridItemPatternId);need(bool(p),"GridItemPattern unavailable");
            int row=0,col=0,rs=0,cs=0;
            hr(p->get_CurrentRow(&row),"item row");hr(p->get_CurrentColumn(&col),"item column");hr(p->get_CurrentRowSpan(&rs),"item rowspan");hr(p->get_CurrentColumnSpan(&cs),"item colspan");
            need(row>=0&&col>=0&&rs>0&&cs>0,"invalid grid item coordinates");
            ComPtr<IUIAutomationElement> grid;hr(p->get_CurrentContainingGrid(grid.GetAddressOf()),"containing grid");need(grid&&within_root(root,pid,grid.Get()),"grid item outside approved root");
            out->dimensions[0]=row;out->dimensions[1]=col;out->dimensions[2]=rs;out->dimensions[3]=cs;
        }else throw std::runtime_error("unsupported read pattern");
        auto fresh=path_exact(root,pid,*target);BOOL same=FALSE;hr(session().uia->CompareElements(t.e.Get(),fresh.e.Get(),&same),"read identity comparison");need(same,"read target replaced");return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA bounded pattern read: %.190s",e.what());return msg;}
    catch(...){return "UIA bounded pattern read failed";}
}

// Exact, read-only GridPattern coordinate query. No explicit realization,
// scrolling, selection, or cell mutation. Virtual/hidden/unverified cells
// are not returned as executable selectors.
Item grid_item_at(HWND root,DWORD pid,const Item& grid,int row,int col){
    auto p=pattern<IUIAutomationGridPattern>(grid.e.Get(),UIA_GridPatternId);need(bool(p),"grid query pattern unavailable");
    int rows=0,cols=0;hr(p->get_CurrentRowCount(&rows),"grid query rows");hr(p->get_CurrentColumnCount(&cols),"grid query columns");
    need(row>=0&&col>=0&&row<rows&&col<cols,"grid coordinate outside live dimensions");
    Item x{};hr(p->GetItem(row,col,x.e.GetAddressOf()),"grid coordinate query failed");
    need(x.e&&within_root(root,pid,x.e.Get()),"grid item outside approved root");
    need(node(x.e.Get(),pid,x.n,false,true),"grid item is hidden, disabled, sensitive, or unsupported");
    auto item=pattern<IUIAutomationGridItemPattern>(x.e.Get(),UIA_GridItemPatternId);need(bool(item),"grid item identity unavailable");
    int actual_row=-1,actual_col=-1;hr(item->get_CurrentRow(&actual_row),"grid item row");hr(item->get_CurrentColumn(&actual_col),"grid item column");
    need(actual_row==row&&actual_col==col,"grid item coordinate mismatch or merged cell");
    ComPtr<IUIAutomationElement> parent;hr(item->get_CurrentContainingGrid(parent.GetAddressOf()),"grid item container");
    BOOL same=FALSE;need(bool(parent),"grid item container absent");
    hr(session().uia->CompareElements(grid.e.Get(),parent.Get(),&same),"grid container comparison");need(same,"grid item belongs to different grid");
    auto value=pattern<IUIAutomationValuePattern>(x.e.Get(),UIA_ValuePatternId);
    if(value){Bstr v;hr(value->get_CurrentValue(&v.p),"grid item value");
        if(value_string(x.n,v.p,true))x.n.flags|=8;
    }
    return x;
}
extern "C" const char* od_uia_grid_cell(uintptr_t h,uint32_t pid,const OdNode* target,int row,int col,int reveal,OdNode* out) noexcept{
    try{
        HWND root=reinterpret_cast<HWND>(h);need(target->path_len>0,"grid query requires discovered path");
        auto grid=path_exact(root,pid,*target);
        if(reveal){
            // Only an explicitly approved viewport operation may scroll.
            // Reject placeholders that cannot establish their scope before acting.
            auto gp=pattern<IUIAutomationGridPattern>(grid.e.Get(),UIA_GridPatternId);
            need(bool(gp),"grid pattern unavailable");
            int rows=0,cols=0;
            hr(gp->get_CurrentRowCount(&rows),"grid rows");
            hr(gp->get_CurrentColumnCount(&cols),"grid columns");
            need(row>=0&&col>=0&&row<rows&&col<cols,"outside grid");
            ComPtr<IUIAutomationElement> cell;
            hr(gp->GetItem(row,col,cell.GetAddressOf()),"grid lookup");
            need(cell&&within_root(root,pid,cell.Get()),"unscoped virtual cell");
            auto item=pattern<IUIAutomationGridItemPattern>(cell.Get(),UIA_GridItemPatternId);
            need(bool(item),"unidentified virtual cell");
            int r=-1,c=-1;
            hr(item->get_CurrentRow(&r),"virtual row");
            hr(item->get_CurrentColumn(&c),"virtual column");
            need(row==r&&col==c,"virtual coordinate changed");
            ComPtr<IUIAutomationElement> parent;
            hr(item->get_CurrentContainingGrid(parent.GetAddressOf()),"virtual grid");
            BOOL same=FALSE,off=TRUE;
            need(bool(parent),"missing grid");
            hr(session().uia->CompareElements(grid.e.Get(),parent.Get(),&same),"grid comparison");
            need(same,"foreign grid");
            hr(cell->get_CurrentIsOffscreen(&off),"virtual visibility");
            if(off){
                auto scroll=pattern<IUIAutomationScrollItemPattern>(cell.Get(),UIA_ScrollItemPatternId);
                if(scroll)hr(scroll->ScrollIntoView(),"scroll uncertain");
                else{
                    auto virt=pattern<IUIAutomationVirtualizedItemPattern>(cell.Get(),UIA_VirtualizedItemPatternId);
                    need(bool(virt),"no scoped reveal provider");
                    hr(virt->Realize(),"realization uncertain");
                }
            }
            auto current=path_exact(root,pid,*target);same=FALSE;
            hr(session().uia->CompareElements(grid.e.Get(),current.e.Get(),&same),"post reveal grid");
            need(same,"grid replaced after reveal");
        }
        auto first=grid_item_at(root,pid,grid,row,col);
        auto fresh=path_exact(root,pid,*target);BOOL same=FALSE;hr(session().uia->CompareElements(grid.e.Get(),fresh.e.Get(),&same),"grid identity comparison");need(same,"grid replaced");
        auto again=grid_item_at(root,pid,fresh,row,col);same=FALSE;hr(session().uia->CompareElements(first.e.Get(),again.e.Get(),&same),"cell identity comparison");
        // Provider identity is distinct from the logical row/column address.
        // Report the precise mismatch, without exposing cell content.
        // This operation observes a logical address, not an actionable element.
        // A provider can return fresh ephemeral objects for the same cell.
        // Keep the exact container, coordinates, role and content requirements.
        // Never export such a runtime ID as a mutation selector.
        const bool stable=same&&first.n.n==again.n.n&&std::equal(first.n.runtime,first.n.runtime+first.n.n,again.n.runtime);
        need(first.n.role==again.n.role,"grid cell role changed");
        need(std::memcmp(first.n.name,again.n.name,sizeof(first.n.name))==0,"grid cell name changed");
        need(std::memcmp(first.n.id,again.n.id,sizeof(first.n.id))==0,"grid cell AutomationId changed");
        need(first.n.flags==again.n.flags,"grid cell value availability changed");
        need(std::memcmp(first.n.value,again.n.value,sizeof(first.n.value))==0,"grid cell value changed");
        *out=again.n;if(stable)out->flags|=512;return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA grid cell query: %.190s",e.what());return msg;}
    catch(...){return "UIA grid cell query failed";}
}

// Design references: OpenSky app/controls/windows.js (MIT) and DeskDive
// src/desktop/win32/gdi.rs (MIT OR Apache-2.0). Observation only.
// No pointer movement, focus change, capture, or input injection.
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
// A writable property can label a selectable parent. It is never a direct
// hit on the parent. Only a non-focusable property with the exact label
// is evidence, and only the parent's SelectionItem pattern may be used.
void selection_label(IUIAutomationElement* child,const Item& row,POINT pt){
    auto& u=session().uia;
    BOOL focused=TRUE,focusable=TRUE;
    UIA_HWND native=nullptr;
    hr(child->get_CurrentHasKeyboardFocus(&focused),"label focus");
    hr(child->get_CurrentIsKeyboardFocusable(&focusable),"label focusability");
    hr(child->get_CurrentNativeWindowHandle(&native),"label handle");
    need(!focused&&!focusable&&!native,"independent editor");
    RECT rect{};hr(child->get_CurrentBoundingRectangle(&rect),"label bounds");
    need(PtInRect(&rect,pt),"point outside property");
    for(auto id:{UIA_InvokePatternId,UIA_TogglePatternId,UIA_SelectionItemPatternId,
                 UIA_ExpandCollapsePatternId,UIA_RangeValuePatternId,UIA_TextPatternId}){
        ComPtr<IUnknown> p;hr(child->GetCurrentPattern(id,p.GetAddressOf()),"label pattern");
        need(!p,"competing property action");
    }
    auto select=pattern<IUIAutomationSelectionItemPattern>(row.e.Get(),UIA_SelectionItemPatternId);
    auto value=pattern<IUIAutomationValuePattern>(child,UIA_ValuePatternId);
    need(select&&value,"missing selection or property value");
    Bstr a,b;hr(row.e->get_CurrentName(&a.p),"row label");hr(value->get_CurrentValue(&b.p),"property value");
    need(SysStringLen(a.p)>0&&SysStringLen(a.p)<=256&&SysStringLen(a.p)==SysStringLen(b.p)&&
         !std::memcmp(a.p,b.p,SysStringLen(a.p)*sizeof(wchar_t)),"selection label mismatch");
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"label walker");
    ComPtr<IUIAutomationElement> parent;hr(walker->GetParentElement(child,parent.GetAddressOf()),"label parent");
    BOOL same=FALSE;need(bool(parent),"missing label parent");
    hr(u->CompareElements(row.e.Get(),parent.Get(),&same),"label owner identity");
    need(same,"foreign property owner");
}
void check_hit(HWND root,DWORD pid,const Item& t,POINT pt,ComPtr<IUIAutomationElement>* label=nullptr){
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
        if(label&&depth==0&&role==UIA_EditControlTypeId){
            selection_label(hit.Get(),t,pt);
            hit_scope(root,pid,pt);
            *label=hit;
            return;
        }
        if(role!=50020&&role!=50006)throw std::runtime_error(
            "point resolves to a different actionable element (UIA role "+std::to_string(role)+
            ", depth "+std::to_string(depth)+")");
        ComPtr<IUIAutomationElement> parent;hr(walker->GetParentElement(hit.Get(),parent.GetAddressOf()),"hit parent");hit=parent;
    }
    throw std::runtime_error("point does not identify the approved control");
}
extern "C" const char* od_uia_hit(uintptr_t h,uint32_t pid,const OdNode* target,int32_t x,int32_t y,int32_t* label) noexcept{
    try{
        need(target->path_len>0,"hit requires discovered path");PhysicalDpiScope dpi;
        HWND root=reinterpret_cast<HWND>(h);POINT pt{x,y};
        ComPtr<IUIAutomationElement> first,second;
        hit_scope(root,pid,pt);auto a=path_exact(root,pid,*target);check_hit(root,pid,a,pt,label?std::addressof(first):nullptr);
        auto b=path_exact(root,pid,*target);BOOL same=FALSE;
        hr(session().uia->CompareElements(a.e.Get(),b.e.Get(),&same),"fresh hit comparison");need(same,"hit target replaced");
        check_hit(root,pid,b,pt,label?std::addressof(second):nullptr);
        if(label){
            need(bool(first)==bool(second),"hit relationship changed");
            if(first){
                BOOL stable=FALSE;
                hr(session().uia->CompareElements(first.Get(),second.Get(),&stable),"fresh property identity");
                need(stable,"property replaced");
            }
            *label=first?1:0;
        }
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA hit verification: %.190s",e.what());return msg;}
    catch(...){return "UIA hit verification failed";}
}

// Reacquire only the already approved native identity, then confirm that
// its centre still resolves to it in the foreground. No coordinate is
// exported if the provider reports offscreen, unstable or occluded bounds.
extern "C" const char* od_uia_visual_bounds(uintptr_t h,uint32_t pid,const OdNode* target,int32_t* bounds) noexcept{
    try{
        need(target&&bounds&&target->path_len>0,"bounds require discovered path");PhysicalDpiScope dpi;
        HWND root=reinterpret_cast<HWND>(h);
        auto a=path_exact(root,pid,*target);RECT first{};
        hr(a.e->get_CurrentBoundingRectangle(&first),"first bounds");
        need(first.right>first.left&&first.bottom>first.top,"empty target bounds");
        POINT center{LONG((int64_t(first.left)+first.right)/2),LONG((int64_t(first.top)+first.bottom)/2)};
        check_hit(root,pid,a,center,nullptr);
        auto b=path_exact(root,pid,*target);BOOL same=FALSE;
        hr(session().uia->CompareElements(a.e.Get(),b.e.Get(),&same),"bounds identity");
        need(same,"bounds target replaced");
        RECT second{};hr(b.e->get_CurrentBoundingRectangle(&second),"current bounds");
        need(EqualRect(&first,&second),"target bounds changed");
        check_hit(root,pid,b,center,nullptr);
        bounds[0]=second.left;bounds[1]=second.top;bounds[2]=second.right;bounds[3]=second.bottom;
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"UIA visual bounds: %.190s",e.what());return msg;}
    catch(...){return "UIA visual bounds failed";}
}

// Adapted from DeskDive's MIT-licensed Win32 DIB resource management.
// Copyright (c) 2026 DeskDive contributors.
// Unlike the upstream desktop capture, use only a memory DC and the approved
// window's PrintWindow renderer. Never read the desktop DC or fall back to it.
// See third_party/deskdive/LICENSE-MIT.
struct PreviewDib{
    HDC dc=nullptr;HBITMAP bitmap=nullptr;HGDIOBJ previous=nullptr;void* bits=nullptr;
    ~PreviewDib(){
        if(dc&&previous&&previous!=HGDI_ERROR)SelectObject(dc,previous);
        if(bitmap)DeleteObject(bitmap);if(dc)DeleteDC(dc);
    }
    void init(int w,int h){
        BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth=w;info.bmiHeader.biHeight=-h;
        info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
        dc=CreateCompatibleDC(nullptr);need(dc!=nullptr,"preview memory DC");
        bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&bits,nullptr,0);
        need(bitmap&&bits,"preview DIB allocation");previous=SelectObject(dc,bitmap);
        need(previous&&previous!=HGDI_ERROR,"preview DIB selection");
    }
};
struct PreviewGeometry{int32_t x,y,width,height;};
extern "C" struct OdPreview{int32_t x,y,source_width,source_height;uint32_t width,height;};
PreviewGeometry preview_geometry(HWND h,DWORD pid){
    DWORD owner=0;GetWindowThreadProcessId(h,&owner);
    need(owner==pid&&GetAncestor(h,GA_ROOT)==h&&GetForegroundWindow()==h&&IsWindowVisible(h)&&!IsIconic(h),"preview requires approved foreground window");
    DWORD affinity=0;need(GetWindowDisplayAffinity(h,&affinity)!=0&&affinity==WDA_NONE,"protected or unverified capture policy");
    RECT r{};POINT origin{};
    need(GetClientRect(h,&r)&&ClientToScreen(h,&origin),"preview geometry unavailable");
    int64_t w=int64_t(r.right)-r.left,ht=int64_t(r.bottom)-r.top;
    need(w>0&&ht>0&&w<=4096&&ht<=4096&&w*ht<=4194304,"preview source geometry budget");
    return {origin.x,origin.y,int32_t(w),int32_t(ht)};
}
extern "C" const char* od_window_preview(uintptr_t raw,uint32_t pid,uint32_t edge,uint8_t* rgb,uint32_t capacity,OdPreview* out) noexcept{
    try{
        need(edge>=64&&edge<=256&&capacity>=edge*edge*3,"preview output budget");
        PhysicalDpiScope dpi;HWND h=reinterpret_cast<HWND>(raw);
        auto a=preview_geometry(h,pid);PreviewDib dib;dib.init(a.width,a.height);
        size_t len=size_t(a.width)*a.height*4;std::memset(dib.bits,0xA5,len);
        need(PrintWindow(h,dib.dc,PW_CLIENTONLY)!=0&&GdiFlush()!=0,"window renderer refused capture");
        auto b=preview_geometry(h,pid);
        need(a.x==b.x&&a.y==b.y&&a.width==b.width&&a.height==b.height,"preview scope or geometry changed");
        auto* p=static_cast<const uint8_t*>(dib.bits);
        need(std::any_of(p,p+len,[](uint8_t x){return x!=0xA5;}),"window renderer produced no observable pixels");
        uint32_t longest=std::max(a.width,a.height);
        uint32_t w=std::max(1u,uint32_t(uint64_t(a.width)*std::min(edge,longest)/longest));
        uint32_t ht=std::max(1u,uint32_t(uint64_t(a.height)*std::min(edge,longest)/longest));
        need(w*ht*3<=capacity,"preview output overflow");
        for(uint32_t y=0;y<ht;++y)for(uint32_t x=0;x<w;++x){
            size_t src=(size_t(y)*a.height/ht*a.width+size_t(x)*a.width/w)*4;
            size_t dst=(size_t(y)*w+x)*3;
            rgb[dst]=p[src+2];rgb[dst+1]=p[src+1];rgb[dst+2]=p[src];
        }
        *out={a.x,a.y,a.width,a.height,w,ht};return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"window preview: %.190s",e.what());return msg;}
    catch(...){return "window preview failed";}
}


// Separate legacy identity route. Never represent a parent-local MSAA child
// as a UIA runtime ID. All calls run in the supervised desktop worker.
struct LegacyChildNative{int32_t id;uint32_t flags;uint16_t name[257];};
struct LegacyNative{uint64_t parent;int32_t runtime[32],n,role,child;uint32_t count;LegacyChildNative items[64];};
constexpr uint32_t legacy_flags=STATE_SYSTEM_UNAVAILABLE|STATE_SYSTEM_SELECTED|STATE_SYSTEM_INVISIBLE|STATE_SYSTEM_OFFSCREEN|STATE_SYSTEM_SELECTABLE|STATE_SYSTEM_PROTECTED;
struct LegacyVariant{VARIANT v;LegacyVariant(){VariantInit(&v);}~LegacyVariant(){VariantClear(&v);}};
struct LegacyArray{VARIANT v[64];LegacyArray(){for(auto& a:v)VariantInit(&a);}~LegacyArray(){for(auto& a:v)VariantClear(&a);}};
LegacyNative legacy_inventory(HWND root,DWORD pid,HWND parent,int role){
    need(role==50007||role==50019,"legacy role");
    need(child_hwnd(root,pid,parent)&&IsWindowVisible(parent)&&IsWindowEnabled(parent),"legacy parent scope");
    auto& u=session().uia;ComPtr<IUIAutomationElement> pe;hr(u->ElementFromHandle(parent,pe.GetAddressOf()),"legacy parent UIA");
    need(pe&&within_root(root,pid,pe.Get())&&physical_handle(root,pid,pe.Get())==reinterpret_cast<uintptr_t>(parent),"legacy parent mapping");
    OdNode pn{};runtime_id(pe.Get(),pn);
    LegacyNative out{};out.parent=reinterpret_cast<uintptr_t>(parent);out.n=pn.n;out.role=role;std::copy(pn.runtime,pn.runtime+pn.n,out.runtime);
    ComPtr<IAccessible> acc;hr(AccessibleObjectFromWindow(parent,OBJID_CLIENT,IID_IAccessible,reinterpret_cast<void**>(acc.GetAddressOf())),"legacy native accessibility");need(bool(acc),"legacy native parent missing");
    LegacyVariant self,pr,ps;self.v.vt=VT_I4;self.v.lVal=CHILDID_SELF;
    hr(acc->get_accRole(self.v,&pr.v),"legacy parent role");hr(acc->get_accState(self.v,&ps.v),"legacy parent state");
    need(pr.v.vt==VT_I4&&pr.v.lVal==(role==50007?ROLE_SYSTEM_LIST:ROLE_SYSTEM_PAGETABLIST),"legacy parent role mismatch");
    need(ps.v.vt==VT_I4&&!(ps.v.lVal&(STATE_SYSTEM_MULTISELECTABLE|STATE_SYSTEM_EXTSELECTABLE|STATE_SYSTEM_PROTECTED|STATE_SYSTEM_UNAVAILABLE)),"legacy parent unsupported state");
    if(role==50007)need(!(GetWindowLongPtrW(parent,GWL_STYLE)&(LBS_MULTIPLESEL|LBS_EXTENDEDSEL)),"legacy multi-select list denied");
    long count=0,actual=0;hr(acc->get_accChildCount(&count),"legacy child count");need(count>0&&count<=64,"legacy enumeration budget");
    LegacyArray entries;hr(AccessibleChildren(acc.Get(),0,count,entries.v,&actual),"legacy enumerate children");need(actual==count,"legacy incomplete enumeration");
    const long desired=role==50007?ROLE_SYSTEM_LISTITEM:ROLE_SYSTEM_PAGETAB;
    for(long i=0;i<actual;++i){
        LegacyVariant key,kind,state;ComPtr<IAccessible> object;IAccessible* source=acc.Get();
        key.v.vt=VT_I4;
        if(entries.v[i].vt==VT_I4){key.v.lVal=entries.v[i].lVal;need(key.v.lVal>0,"legacy invalid child ID");}
        else if(entries.v[i].vt==VT_DISPATCH&&entries.v[i].pdispVal){hr(entries.v[i].pdispVal->QueryInterface(IID_PPV_ARGS(object.GetAddressOf())),"legacy child object");source=object.Get();key.v.lVal=CHILDID_SELF;}
        else throw std::runtime_error("legacy unsupported child representation");
        hr(source->get_accRole(key.v,&kind.v),"legacy child role");need(kind.v.vt==VT_I4,"legacy role representation");
        if(kind.v.lVal!=desired)continue;
        need(entries.v[i].vt==VT_I4,"legacy selectable child lacks ID");
        hr(source->get_accState(key.v,&state.v),"legacy child state");need(state.v.vt==VT_I4&&!(state.v.lVal&STATE_SYSTEM_PROTECTED),"legacy protected child");
        Bstr label;hr(source->get_accName(key.v,&label.p),"legacy child name");
        auto& item=out.items[out.count];item.id=key.v.lVal;item.flags=static_cast<uint32_t>(state.v.lVal)&legacy_flags;
        for(uint32_t j=0;j<out.count;++j)need(out.items[j].id!=item.id,"legacy duplicate child ID");
        copy_bstr(item.name,label.p);++out.count;
    }
    need(out.count>0,"legacy no selectable inventory");return out;
}
bool legacy_same(const LegacyNative& a,const LegacyNative& b,bool selection_changed=false){
    if(a.parent!=b.parent||a.role!=b.role||a.n!=b.n||a.count!=b.count||!std::equal(a.runtime,a.runtime+a.n,b.runtime))return false;
    for(uint32_t i=0;i<a.count;++i){
        auto& x=a.items[i];auto& y=b.items[i];
        uint32_t mask=selection_changed?~uint32_t(STATE_SYSTEM_SELECTED):~uint32_t(0);
        if(x.id!=y.id||(x.flags&mask)!=(y.flags&mask)||!text_eq(x.name,y.name))return false;
    }
    return true;
}
struct LegacyResolved{LegacyNative snapshot;ComPtr<IUIAutomationLegacyIAccessiblePattern> action;};
LegacyResolved legacy_resolve(HWND root,DWORD pid,int role,const uint16_t* label){
    auto& u=session().uia;auto top=path_element(root,pid,nullptr,0);
    VARIANT rv{};rv.vt=VT_I4;rv.lVal=role;Bstr name;name.p=SysAllocString(reinterpret_cast<const wchar_t*>(label));need(name.p!=nullptr,"legacy label allocation");
    VARIANT nv{};nv.vt=VT_BSTR;nv.bstrVal=name.p;
    ComPtr<IUIAutomationCondition> r,n,both;hr(u->CreatePropertyCondition(UIA_ControlTypePropertyId,rv,r.GetAddressOf()),"legacy role query");hr(u->CreatePropertyCondition(UIA_NamePropertyId,nv,n.GetAddressOf()),"legacy name query");hr(u->CreateAndCondition(r.Get(),n.Get(),both.GetAddressOf()),"legacy query");
    ComPtr<IUIAutomationElementArray> hits;hr(top->FindAll(TreeScope_Descendants,both.Get(),hits.GetAddressOf()),"legacy candidates");need(bool(hits),"legacy candidates missing");int count=0;hr(hits->get_Length(&count),"legacy count");need(count==1,"legacy target absent or ambiguous");
    ComPtr<IUIAutomationElement> el;hr(hits->GetElement(0,el.GetAddressOf()),"legacy target");need(bool(el),"legacy target missing");
    int owner=0,actual_role=0;BOOL enabled=FALSE,off=TRUE,password=TRUE;
    hr(el->get_CurrentProcessId(&owner),"legacy PID");hr(el->get_CurrentControlType(&actual_role),"legacy role");hr(el->get_CurrentIsEnabled(&enabled),"legacy enabled");hr(el->get_CurrentIsOffscreen(&off),"legacy visible");hr(el->get_CurrentIsPassword(&password),"legacy password");
    Bstr observed;hr(el->get_CurrentName(&observed.p),"legacy name");
    need(DWORD(owner)==pid&&actual_role==role&&enabled&&!off&&!password&&observed.p&&std::wcscmp(observed.p,reinterpret_cast<const wchar_t*>(label))==0,"legacy target changed");
    ComPtr<IUIAutomationTreeWalker> walker;hr(u->get_ControlViewWalker(walker.GetAddressOf()),"legacy walker");ComPtr<IUIAutomationElement> pe;hr(walker->GetParentElement(el.Get(),pe.GetAddressOf()),"legacy parent");need(bool(pe),"legacy parent missing");
    auto ph=physical_handle(root,pid,pe.Get());need(ph!=0,"legacy parent native mapping");
    auto snap=legacy_inventory(root,pid,reinterpret_cast<HWND>(static_cast<uintptr_t>(ph)),role);
    auto a=pattern<IUIAutomationLegacyIAccessiblePattern>(el.Get(),UIA_LegacyIAccessiblePatternId);need(bool(a),"legacy pattern missing");
    int child=0;DWORD legacyRole=0,flags=0;Bstr legacyName;hr(a->get_CurrentChildId(&child),"legacy child ID");hr(a->get_CurrentRole(&legacyRole),"legacy role");hr(a->get_CurrentState(&flags),"legacy state");hr(a->get_CurrentName(&legacyName.p),"legacy name");
    need(child>0&&legacyRole==DWORD(role==50007?ROLE_SYSTEM_LISTITEM:ROLE_SYSTEM_PAGETAB)&&legacyName.p&&std::wcscmp(legacyName.p,reinterpret_cast<const wchar_t*>(label))==0,"legacy identity disagreement");
    int matches=0,selected=0;
    for(uint32_t i=0;i<snap.count;++i){auto& item=snap.items[i];if(item.flags&STATE_SYSTEM_SELECTED)++selected;if(text_eq(item.name,label)){++matches;need(item.id==child&&item.flags==(flags&legacy_flags)&&(item.flags&STATE_SYSTEM_SELECTABLE)&&!(item.flags&(STATE_SYSTEM_SELECTED|STATE_SYSTEM_UNAVAILABLE|STATE_SYSTEM_INVISIBLE|STATE_SYSTEM_OFFSCREEN|STATE_SYSTEM_PROTECTED)),"legacy selection precondition");}}
    need(matches==1&&selected<=1,"legacy ambiguous or multi-selected inventory");snap.child=child;
    return {snap,a};
}
extern "C" const char* od_legacy_observe(uintptr_t h,uint32_t pid,int role,const uint16_t* label,LegacyNative* out) noexcept{
    try{auto a=legacy_resolve(reinterpret_cast<HWND>(h),pid,role,label);*out=a.snapshot;return nullptr;}
    catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"legacy observation refused: %.190s",e.what());return msg;}catch(...){return "legacy observation refused";}
}
extern "C" const char* od_legacy_select(uintptr_t h,uint32_t pid,const uint16_t* label,const LegacyNative* approved,uint64_t* dispatch,uint64_t* verify) noexcept{
    try{
        auto root=reinterpret_cast<HWND>(h);
        need(approved->n>0&&approved->n<=32&&approved->count>0&&approved->count<=64,"legacy approval bounds");
        auto current=legacy_resolve(root,pid,approved->role,label);
        need(current.snapshot.child==approved->child&&legacy_same(*approved,current.snapshot),"legacy stale approval");
        auto parent=reinterpret_cast<HWND>(static_cast<uintptr_t>(approved->parent));
        auto fresh=legacy_inventory(root,pid,parent,approved->role);
        need(legacy_same(*approved,fresh),"legacy inventory changed before dispatch");
        auto start=Clock::now();hr(current.action->Select(SELFLAG_TAKESELECTION),"legacy select failed");
        auto done=Clock::now();*dispatch=std::chrono::duration_cast<std::chrono::microseconds>(done-start).count();
        do{
            auto after=legacy_inventory(root,pid,parent,approved->role);
            need(legacy_same(*approved,after,true),"legacy identity changed after dispatch");
            int selected=0,chosen=0;for(uint32_t i=0;i<after.count;++i)if(after.items[i].flags&STATE_SYSTEM_SELECTED){++selected;chosen=after.items[i].id;}
            if(selected==1&&chosen==approved->child){*verify=std::chrono::duration_cast<std::chrono::microseconds>(Clock::now()-done).count();return nullptr;}
            Sleep(5);
        }while(Clock::now()-done<std::chrono::milliseconds(700));
        return "legacy postcondition failed; outcome uncertain";
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"legacy selection refused or uncertain: %.180s",e.what());return msg;}catch(...){return "legacy selection refused or uncertain";}
}


// Exact label negotiation is explicit when no role was specified. Refuse
// multiple eligible controls even when they report different provider roles.
extern "C" const char* od_selection_role(uintptr_t h,uint32_t pid,const uint16_t* label,int32_t* selected_role) noexcept{
    try{
        need(selected_role!=nullptr,"selection role output missing");
        *selected_role=0;
        auto root=reinterpret_cast<HWND>(h);auto top=path_element(root,pid,nullptr,0);auto& u=session().uia;
        VARIANT nv{};Bstr text;text.p=SysAllocString(reinterpret_cast<const wchar_t*>(label));
        need(text.p!=nullptr,"selection label allocation");
        nv.vt=VT_BSTR;nv.bstrVal=text.p;
        ComPtr<IUIAutomationCondition> condition;
        hr(u->CreatePropertyCondition(UIA_NamePropertyId,nv,condition.GetAddressOf()),"selection name filter");
        ComPtr<IUIAutomationElementArray> hits;hr(top->FindAll(TreeScope_Descendants,condition.Get(),hits.GetAddressOf()),"selection enumeration");
        need(bool(hits),"selection result missing");
        int count=0;hr(hits->get_Length(&count),"selection count");
        need(count>=0&&count<=64,"selection enumeration incomplete");
        int32_t match=0;
        for(int i=0;i<count;++i){
            ComPtr<IUIAutomationElement> element;hr(hits->GetElement(i,element.GetAddressOf()),"selection candidate");
            need(bool(element),"selection candidate unavailable");
            int owner=0;hr(element->get_CurrentProcessId(&owner),"selection candidate PID");
            if(DWORD(owner)!=pid)continue;
            BOOL password=TRUE,offscreen=TRUE,enabled=FALSE;
            hr(element->get_CurrentIsPassword(&password),"selection candidate privacy");
            if(password)continue;
            CONTROLTYPEID role=0;hr(element->get_CurrentControlType(&role),"selection candidate role");
            if(role!=50007&&role!=50013&&role!=50019&&role!=50024&&role!=50029)continue;
            hr(element->get_CurrentIsOffscreen(&offscreen),"selection candidate visibility");
            hr(element->get_CurrentIsEnabled(&enabled),"selection candidate state");
            if(offscreen||!enabled)continue;
            need(within_root(root,pid,element.Get()),"selection outside root");
            need(match==0,"selection exact label ambiguous across roles");
            match=role;
        }
        need(match!=0,"selection exact label absent from visible supported roles");
        *selected_role=match;
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"selection discovery refused: %.180s",e.what());return msg;}
    catch(...){return "selection discovery refused";}
}

// Check exact global uniqueness before choosing a provider. A failed
// observation is not permission to switch to another mutation adapter.
extern "C" const char* od_selection_unique(uintptr_t h,uint32_t pid,int role,const uint16_t* label) noexcept{
    try{
        auto root=reinterpret_cast<HWND>(h);auto top=path_element(root,pid,nullptr,0);auto& u=session().uia;
        need(role==50007||role==50013||role==50019||role==50024||role==50029,"unsupported selection role");
        VARIANT rv{};rv.vt=VT_I4;rv.lVal=role;Bstr text;text.p=SysAllocString(reinterpret_cast<const wchar_t*>(label));need(text.p!=nullptr,"selection label allocation");
        VARIANT nv{};nv.vt=VT_BSTR;nv.bstrVal=text.p;
        ComPtr<IUIAutomationCondition> rc,nc,both;
        hr(u->CreatePropertyCondition(UIA_ControlTypePropertyId,rv,rc.GetAddressOf()),"selection role filter");
        hr(u->CreatePropertyCondition(UIA_NamePropertyId,nv,nc.GetAddressOf()),"selection name filter");
        hr(u->CreateAndCondition(rc.Get(),nc.Get(),both.GetAddressOf()),"selection filter");
        ComPtr<IUIAutomationElementArray> hits;hr(top->FindAll(TreeScope_Descendants,both.Get(),hits.GetAddressOf()),"selection enumeration");
        need(bool(hits),"selection result missing");int count=0;hr(hits->get_Length(&count),"selection count");
        need(count!=0,"selection exact role and label absent");
        need(count==1,"selection exact role and label ambiguous");
        ComPtr<IUIAutomationElement> el;hr(hits->GetElement(0,el.GetAddressOf()),"selection candidate");
        need(el&&within_root(root,pid,el.Get()),"selection outside root");
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"selection discovery refused: %.180s",e.what());return msg;}
    catch(...){return "selection discovery refused";}
}

// What a drop-down shows as its current choice.
bool choice_text(IUIAutomationElement* e,OdNode& n){
    if(auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId)){Bstr b;if(SUCCEEDED(v->get_CurrentValue(&b.p)))return bounded_bstr(n.value,b.p);}
    auto s=pattern<IUIAutomationSelectionPattern>(e,UIA_SelectionPatternId);ComPtr<IUIAutomationElementArray> chosen;int count=0;
    if(!s||FAILED(s->GetCurrentSelection(chosen.GetAddressOf()))||!chosen||FAILED(chosen->get_Length(&count))||count!=1)return false;
    ComPtr<IUIAutomationElement> one;Bstr b;
    return SUCCEEDED(chosen->GetElement(0,one.GetAddressOf()))&&one&&SUCCEEDED(one->get_CurrentName(&b.p))&&bounded_bstr(n.value,b.p);
}
// Everything a person could use in one window, in reading order, with the path
// of each control. States come from one snapshot so that a large window stays
// quick. Values are read one by one, after password fields were excluded. An
// element without an identity is left out and counted, never given one.
bool extra_break(HWND box,const wchar_t* text,size_t n);
extern "C" const char* od_uia_survey(uintptr_t h,uint32_t pid,OdNode* out,uint32_t cap,uint32_t* count,uint32_t* omitted) noexcept {
    *count=0;*omitted=0;
    try{
        HWND window=reinterpret_cast<HWND>(h);DWORD owner=0;GetWindowThreadProcessId(window,&owner);
        need(IsWindow(window)&&IsWindowVisible(window)&&owner==pid,"stale window");
        auto& u=session().uia;ComPtr<IUIAutomationCacheRequest> cache;hr(u->CreateCacheRequest(cache.GetAddressOf()),"cache request");
        ComPtr<IUIAutomationCondition> control;hr(u->get_ControlViewCondition(control.GetAddressOf()),"control view");
        hr(cache->put_TreeFilter(control.Get()),"cache filter");hr(cache->put_TreeScope(TreeScope_Subtree),"cache scope");
        for(auto id:{UIA_ProcessIdPropertyId,UIA_ControlTypePropertyId,UIA_IsPasswordPropertyId,UIA_IsOffscreenPropertyId,UIA_IsEnabledPropertyId,
            UIA_NamePropertyId,UIA_AutomationIdPropertyId,UIA_NativeWindowHandlePropertyId,UIA_IsInvokePatternAvailablePropertyId,
            UIA_IsTogglePatternAvailablePropertyId,UIA_ToggleToggleStatePropertyId,UIA_IsExpandCollapsePatternAvailablePropertyId,UIA_ExpandCollapseExpandCollapseStatePropertyId,
            UIA_IsSelectionItemPatternAvailablePropertyId,UIA_SelectionItemIsSelectedPropertyId,UIA_IsScrollPatternAvailablePropertyId,
            UIA_ScrollVerticallyScrollablePropertyId,UIA_ScrollVerticalScrollPercentPropertyId,UIA_IsTextPatternAvailablePropertyId,UIA_HasKeyboardFocusPropertyId,UIA_LegacyIAccessibleStatePropertyId})hr(cache->AddProperty(id),"cache property");
        ComPtr<IUIAutomationElement> top,root;hr(u->ElementFromHandle(window,top.GetAddressOf()),"survey root");
        hr(top->BuildUpdatedCache(cache.Get(),root.GetAddressOf()),"survey snapshot");need(bool(root),"empty survey");
        struct Spot{ComPtr<IUIAutomationElement> e;std::vector<uint32_t> path;};
        std::vector<Spot> todo{{root,{}}};struct Known{std::vector<int32_t> id;std::vector<uint32_t> path;uint32_t at;};std::vector<Known> known;uint32_t visited=0;
        auto number=[](IUIAutomationElement* e,PROPERTYID id,double missing){
            // Many controls leave these three out. Windows then has a stated default,
            // the same one that every other reader gets. A failed read stays closed.
            const BOOL strict=id!=UIA_IsPasswordPropertyId&&id!=UIA_IsOffscreenPropertyId&&id!=UIA_IsEnabledPropertyId;
            VARIANT v;VariantInit(&v);double r=missing;
            if(SUCCEEDED(e->GetCachedPropertyValueEx(id,strict,&v))){if(v.vt==VT_BOOL)r=v.boolVal?1:0;else if(v.vt==VT_I4)r=v.lVal;else if(v.vt==VT_R8)r=v.dblVal;}
            VariantClear(&v);return r;
        };
        while(!todo.empty()){
            auto spot=std::move(todo.back());todo.pop_back();auto e=spot.e.Get();
            if(++visited>6000){++*omitted;break;}
            const int role=int(number(e,UIA_ControlTypePropertyId,0));
            // The frame's own buttons and the parts of scroll bars belong to nobody's request.
            if(DWORD(number(e,UIA_ProcessIdPropertyId,0))!=pid||number(e,UIA_IsPasswordPropertyId,1)!=0||role==50037||role==50014)continue;
            const bool entry=role==50007||role==50024||role==50029,hidden=number(e,UIA_IsOffscreenPropertyId,1)!=0;
            if(entry&&hidden)continue;
            ComPtr<IUIAutomationElementArray> children;int width=0;
            if(SUCCEEDED(e->GetCachedChildren(children.GetAddressOf()))&&children)hr(children->get_Length(&width),"survey children");
            if(spot.path.size()<24)for(int i=std::min(width,512)-1;i>=0;--i){
                ComPtr<IUIAutomationElement> child;hr(children->GetElement(i,child.GetAddressOf()),"survey child");
                auto path=spot.path;path.push_back(uint32_t(i));todo.push_back({child,std::move(path)});
            }else if(width)++*omitted;
            if(width>512)++*omitted;
            const bool area=number(e,UIA_IsScrollPatternAvailablePropertyId,0)==1&&number(e,UIA_ScrollVerticallyScrollablePropertyId,0)==1;
            const bool usable=role==50005||role==50030||role==50031||role==50008||role==50009||role==50018||role==50023||role==50026||role==50028||role==50036||role_ok(role);
            if(spot.path.empty()||spot.path.size()>=24||!(usable||area)||hidden||number(e,UIA_IsEnabledPropertyId,0)!=1)continue;
            OdNode n{};n.role=role;n.flags=1;n.scroll_v=-1;
            try{runtime_id(e,n);}catch(const IdentityUnavailable&){++*omitted;continue;}
            std::vector<int32_t> identity(n.runtime,n.runtime+n.n);
            // A menu that is open is listed both in its own window and below its opener.
            // Two entries side by side with one identity are different: equal rows
            // of some lists. Those cannot be told apart, which the caller must know.
            auto old=std::find_if(known.begin(),known.end(),[&](const Known& k){return k.id==identity;});
            if(old!=known.end()){
                if(old->at<*count&&old->path.size()==spot.path.size()&&std::equal(old->path.begin(),old->path.end()-1,spot.path.begin()))out[old->at].capabilities|=2;
                continue;
            }
            known.push_back({identity,spot.path,*count});
            Bstr name,id;hr(e->get_CachedName(&name.p),"survey name");hr(e->get_CachedAutomationId(&id.p),"survey ID");
            if(!bounded_bstr(n.name,name.p)||!bounded_bstr(n.id,id.p)){++*omitted;continue;}
            if(const auto native=int32_t(number(e,UIA_NativeWindowHandlePropertyId,0))){
                // Windows itself names the element of a window by this pair, so another lookup would tell nothing new.
                // Every action still does that lookup.
                const HWND own=reinterpret_cast<HWND>(static_cast<intptr_t>(native));
                n.hwnd=n.n==2&&n.runtime[0]==42&&n.runtime[1]==native&&child_hwnd(window,pid,own)?uint64_t(reinterpret_cast<uintptr_t>(own)):physical_handle(window,pid,e);
            }
            if(number(e,UIA_IsInvokePatternAvailablePropertyId,0)==1)n.flags|=16;
            if(number(e,UIA_HasKeyboardFocusPropertyId,0)==1)n.capabilities|=16;
            if(area){n.capabilities|=4;n.scroll_v=number(e,UIA_ScrollVerticalScrollPercentPropertyId,-1);}
            if(number(e,UIA_IsExpandCollapsePatternAvailablePropertyId,0)==1){
                const auto state=int(number(e,UIA_ExpandCollapseExpandCollapseStatePropertyId,ExpandCollapseState_LeafNode));
                if(state==ExpandCollapseState_Collapsed||state==ExpandCollapseState_Expanded){n.capabilities|=8;n.expand_state=state==ExpandCollapseState_Expanded?1:0;}
            }
            if(role==50004||role==50030){
                auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId);BOOL ro=TRUE;
                if(v&&SUCCEEDED(v->get_CurrentIsReadOnly(&ro))){Bstr text;hr(v->get_CurrentValue(&text.p),"survey value");n.flags|=ro?8:2;
                    // Shown the way it is compared before writing.
                    const UINT long_=SysStringLen(text.p);UIA_HWND own=nullptr;
                    if(long_&&(text.p[long_-1]==10||text.p[long_-1]==13)&&SUCCEEDED(e->get_CurrentNativeWindowHandle(&own))&&extra_break(reinterpret_cast<HWND>(own),text.p,long_)){
                        const std::wstring cut(text.p,long_-(long_>1&&text.p[long_-1]==10&&text.p[long_-2]==13?2:1));need(SysReAllocStringLen(&text.p,cut.c_str(),UINT(cut.size()))!=0,"allocate text");}
                    value_string(n,text.p,true);}
                else if(number(e,UIA_IsTextPatternAvailablePropertyId,0)==1)n.flags|=8|128;
            }else if(role==50003){
                if(choice_text(e,n))n.flags|=8;
                bool open=false;if(!(n.capabilities&8)&&mapped_combo_state(e,pid,open)){n.capabilities|=8;n.expand_state=open?1:0;}
            }else if(role==50020){std::memcpy(n.value,n.name,sizeof(n.name));n.flags|=8;}
            else if(number(e,UIA_IsSelectionItemPatternAvailablePropertyId,0)==1&&role!=50000){n.flags|=32;n.value[0]=number(e,UIA_SelectionItemIsSelectedPropertyId,0)==1?'1':'0';}
            // Classic menus tell of a check mark only this way, and nothing while there is none.
            else if(role==50011&&(int(number(e,UIA_LegacyIAccessibleStatePropertyId,0))&STATE_SYSTEM_CHECKED)){n.flags|=4;n.value[0]='1';}
            else if(number(e,UIA_IsTogglePatternAvailablePropertyId,0)==1){
                const auto state=int(number(e,UIA_ToggleToggleStatePropertyId,ToggleState_Indeterminate));
                if(state!=ToggleState_Indeterminate){n.flags|=4;n.value[0]=state==ToggleState_On?'1':'0';}
            }
            n.path_len=uint32_t(spot.path.size());std::copy(spot.path.begin(),spot.path.end(),n.path);
            if(*count==cap){++*omitted;break;}
            out[(*count)++]=n;
        }
        return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"window survey failed: %.200s",e.what());return msg;}
    catch(...){return "window survey failed";}
}
// Open one drop-down and read every choice, also those below the visible part.
// With a wanted choice, take exactly that one and confirm it by reading it back.
extern "C" const char* od_uia_choice(uintptr_t h,uint32_t pid,const OdNode* target,const uint16_t* wanted,uint16_t* names,uint32_t cap,uint32_t* length) noexcept {
    const char* phase="resolve";*length=0;
    ComPtr<IUIAutomationElement> list;HWND combo=nullptr;
    auto set=[&](bool open){
        auto x=pattern<IUIAutomationExpandCollapsePattern>(list.Get(),UIA_ExpandCollapsePatternId);ExpandCollapseState state;
        if(x&&SUCCEEDED(x->get_CurrentExpandCollapseState(&state))){
            if((state==ExpandCollapseState_Expanded)==open)return true;
            return SUCCEEDED(open?x->Expand():x->Collapse());
        }
        DWORD_PTR done=0;return combo&&SendMessageTimeoutW(combo,CB_SHOWDROPDOWN,open,0,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,500,&done)!=0;
    };
    try{
        HWND root=reinterpret_cast<HWND>(h);auto t=exact(root,pid,*target);need(t.n.role==50003,"not a drop-down");list=t.e;
        bool ignored=false;auto native=reinterpret_cast<HWND>(static_cast<uintptr_t>(target->hwnd));
        if(native&&native_combo_state(root,pid,native,ignored))combo=native;
        fresh(root,pid,t,*target);
        phase="open";need(set(true),"it does not open");
        VARIANT role{};role.vt=VT_I4;role.lVal=50007;ComPtr<IUIAutomationCondition> item;
        hr(session().uia->CreatePropertyCondition(UIA_ControlTypePropertyId,role,item.GetAddressOf()),"choice filter");
        phase="read the choices";
        ComPtr<IUIAutomationElementArray> found;int count=0,before=-1;auto deadline=Clock::now()+std::chrono::milliseconds(1200);
        // A list may still be filling. Two equal looks in a row settle it.
        do{found.Reset();hr(list->FindAll(TreeScope_Descendants,item.Get(),found.GetAddressOf()),"choices");count=0;if(found)hr(found->get_Length(&count),"choice count");
            if(count&&count==before)break;before=count;Sleep(20);}while(Clock::now()<deadline);
        need(count>0,"its choices cannot be read");
        // Some lists report their items again and again. The control's own count says where they end.
        if(combo){DWORD_PTR own=0;if(SendMessageTimeoutW(combo,CB_GETCOUNT,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,500,&own)&&own>0&&own<=500){need(DWORD_PTR(count)>=own,"not all of its choices can be read");count=int(own);}}
        need(count<=500,"it has too many choices");
        ComPtr<IUIAutomationElement> chosen;int matches=0,place=-1;
        for(int i=0;i<count;++i){
            ComPtr<IUIAutomationElement> one;hr(found->GetElement(i,one.GetAddressOf()),"choice");int owner=0;hr(one->get_CurrentProcessId(&owner),"choice PID");need(DWORD(owner)==pid,"foreign choice");
            Bstr name;hr(one->get_CurrentName(&name.p),"choice name");UINT n=SysStringLen(name.p);
            if(!wanted){need(*length+n+1<=cap,"its choices are too long");for(UINT j=0;j<n;++j)names[(*length)++]=name.p[j]<32?L' ':name.p[j];names[(*length)++]=L'\n';}
            else if(n&&text_eq(reinterpret_cast<const uint16_t*>(name.p),wanted)){chosen=one;place=i;++matches;}
        }
        if(!wanted){set(false);return nullptr;}
        need(matches==1,matches?"two choices have this name":"this choice is not offered");
        phase="choose";
        // Closing a classic drop-down undoes what was only marked in its list. Close
        // it first, then choose, and tell the application as a click would.
        wchar_t shown[2049]{};DWORD_PTR done=0,size=0;const auto style=combo?GetWindowLongPtrW(combo,GWL_STYLE):0;
        const bool plain=combo&&(!(style&(CBS_OWNERDRAWFIXED|CBS_OWNERDRAWVARIABLE))||(style&CBS_HASSTRINGS));
        auto ask=[&](HWND to,UINT m,WPARAM a,LPARAM b){return SendMessageTimeoutW(to,m,a,b,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1500,&done)!=0;};
        if(plain&&ask(combo,CB_GETLBTEXTLEN,WPARAM(place),0)&&(size=done)<=2048&&ask(combo,CB_GETLBTEXT,WPARAM(place),reinterpret_cast<LPARAM>(shown))&&text_eq(reinterpret_cast<const uint16_t*>(shown),wanted)){
            need(set(false),"it does not close");
            need(ask(combo,CB_SETCURSEL,WPARAM(place),0)&&done==DWORD_PTR(place),"choice failed");
            for(int notice:{CBN_SELENDOK,CBN_SELCHANGE})need(ask(GetParent(combo),WM_COMMAND,MAKEWPARAM(GetDlgCtrlID(combo),notice),reinterpret_cast<LPARAM>(combo)),"the application did not take the choice; outcome uncertain");
        }else{
            auto pick=pattern<IUIAutomationSelectionItemPattern>(chosen.Get(),UIA_SelectionItemPatternId);need(bool(pick),"this choice cannot be taken");
            hr(pick->Select(),"choice failed");set(false);
        }
        phase="confirm";deadline=Clock::now()+std::chrono::milliseconds(700);
        do{OdNode now{};if(choice_text(list.Get(),now)&&text_eq(now.value,wanted))return nullptr;Sleep(10);}while(Clock::now()<deadline);
        return "the drop-down does not show the choice; outcome uncertain";
    }catch(const std::exception& e){
        static thread_local char msg[320];std::snprintf(msg,sizeof(msg),"drop-down failed to %s: %.200s",phase,e.what());
        if(list)try{set(false);}catch(...){}
        return msg;
    }catch(...){return "drop-down failed; outcome uncertain";}
}
// The length of a text with every line break counted once.
size_t span(const wchar_t* p,size_t n){size_t r=0;for(size_t i=0;i<n;++i){++r;if(p[i]==13&&i+1<n&&p[i+1]==10)++i;}return r;}
int box_kind(HWND box);
// How long a classic text box says its own text is, or -1.
ptrdiff_t box_length(HWND h){
    if(!box_kind(h))return -1;
    DWORD_PTR n=0;return SendMessageTimeoutW(h,WM_GETTEXTLENGTH,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG,300,&n)?ptrdiff_t(n):-1;
}
// The text of one field, up to a limit, and whether that was all of it.
// Some controls silently give only the start of a long value. So a second way
// of reading is compared, and the longer text counts.
// The kind of a classic text box, also where a toolkit gave it a class of its own. 1 is plain, 2 is rich.
int box_kind(HWND box){
    wchar_t cls[96]{};
    if(!box||!RealGetWindowClassW(box,cls,96))return 0;
    if(_wcsicmp(cls,L"Edit")==0)return 1;
    if(!GetClassNameW(box,cls,96))return 0;
    std::wstring name=cls;for(auto& c:name)c=wchar_t(towlower(c));
    return name.find(L"richedit")!=std::wstring::npos?2:name.rfind(L"windowsforms",0)==0&&name.find(L".edit.")!=std::wstring::npos?1:0;
}
// A rich text box ends with a break that is not part of its text. The box itself does not count it.
bool extra_break(HWND box,const wchar_t* text,size_t n){
    auto breaks=[](const wchar_t* p,size_t n){size_t k=0;while(n&&(p[n-1]==10||p[n-1]==13)){if(p[n-1]==10&&n>1&&p[n-2]==13)--n;--n;++k;}return k;};
    if(box_kind(box)!=2||!breaks(text,n))return false;
    std::vector<wchar_t> own(65000);DWORD_PTR got=0;
    return SendMessageTimeoutW(box,WM_GETTEXT,own.size(),reinterpret_cast<LPARAM>(own.data()),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1500,&got)&&(got||n<=2)&&got+1<own.size()&&breaks(text,n)==breaks(own.data(),size_t(got))+1;
}
std::vector<uint16_t> whole_text(IUIAutomationElement* e,uint32_t cap,bool& all){
    Bstr value,ranged;all=true;auto v=pattern<IUIAutomationValuePattern>(e,UIA_ValuePatternId);auto t=pattern<IUIAutomationTextPattern>(e,UIA_TextPatternId);
    need(v||t,"this field has no readable text");
    if(v)hr(v->get_CurrentValue(&value.p),"field text");
    if(t){ComPtr<IUIAutomationTextRange> range;hr(t->get_DocumentRange(range.GetAddressOf()),"text range");hr(range->GetText(int(cap)+1,&ranged.p),"range text");}
    // An editor may add one final break to the range that is not in its value.
    const bool longer=!v||(t&&span(ranged.p,SysStringLen(ranged.p))>span(value.p,SysStringLen(value.p))+1);
    Bstr& text=longer?ranged:value;
    UIA_HWND h=nullptr;if(SUCCEEDED(e->get_CurrentNativeWindowHandle(&h))){
        const auto said=box_length(reinterpret_cast<HWND>(h));
        // The box may count a break as two characters, so compare with breaks doubled.
        size_t most=SysStringLen(text.p);for(size_t i=0;i<SysStringLen(text.p);++i)if((text.p[i]==13&&(i+1>=SysStringLen(text.p)||text.p[i+1]!=10))||(text.p[i]==10&&(!i||text.p[i-1]!=13)))++most;
        if(said>ptrdiff_t(most))all=false;
    }
    // Then the box itself has the rest.
    if(!all){
        std::vector<wchar_t> own(cap+2);DWORD_PTR got=0;
        if(box_length(reinterpret_cast<HWND>(h))<=ptrdiff_t(cap)&&SendMessageTimeoutW(reinterpret_cast<HWND>(h),WM_GETTEXT,own.size(),reinterpret_cast<LPARAM>(own.data()),SMTO_BLOCK|SMTO_ABORTIFHUNG,1000,&got)
            &&got<own.size()&&ptrdiff_t(got)==box_length(reinterpret_cast<HWND>(h))){all=true;return {own.begin(),own.begin()+ptrdiff_t(got)};}
    }
    size_t n=SysStringLen(text.p);need(std::find(text.p,text.p+n,L'\0')==text.p+n,"text holds a NUL");
    if(all&&extra_break(reinterpret_cast<HWND>(h),text.p,n)){if(n>1&&text.p[n-1]==10&&text.p[n-2]==13)--n;--n;}
    if(n>cap){all=false;n=cap;if(n&&text.p[n-1]>=0xd800&&text.p[n-1]<=0xdbff)--n;}
    return {text.p,text.p+n};
}
extern "C" const char* od_uia_text(uintptr_t h,uint32_t pid,const OdNode* target,uint16_t* out,uint32_t cap,uint32_t* length,int* complete) noexcept {
    try{
        auto t=exact(reinterpret_cast<HWND>(h),pid,*target);bool all=false;auto text=whole_text(t.e.Get(),cap,all);
        std::copy(text.begin(),text.end(),out);*length=uint32_t(text.size());*complete=all;return nullptr;
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"field reading failed: %.200s",e.what());return msg;}
    catch(...){return "field reading failed";}
}
// Replace a field's whole text, only while it still holds exactly what was read.
// Editors store a line break in one of three forms, so those count as equal.
bool whole_messages(HWND box,WPARAM from,LPARAM to,const wchar_t* part){
    DWORD_PTR done=0;auto ask=[&](UINT m,WPARAM a,LPARAM b){return SendMessageTimeoutW(box,m,a,b,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,3000,&done)!=0;};
    return ask(EM_SETSEL,from,to)&&ask(EM_REPLACESEL,TRUE,reinterpret_cast<LPARAM>(part));
}
// A box with a limit would keep only the beginning of a longer text.
bool box_fits(HWND box,int kind,size_t length){
    DWORD_PTR most=0;
    return !SendMessageTimeoutW(box,kind==2?WM_USER+37:EM_GETLIMITTEXT,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1000,&most)||!most||length<=size_t(most);
}
bool box_holds(HWND box,const wchar_t* text){
    std::vector<wchar_t> own(60002);DWORD_PTR got=0;
    return SendMessageTimeoutW(box,WM_GETTEXT,own.size(),reinterpret_cast<LPARAM>(own.data()),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1500,&got)&&got+1<own.size()&&std::wcscmp(own.data(),text)==0;
}
// Whether the name of an entry is being typed in this box, right in its list or tree.
bool names_entry(IUIAutomationElement* e,HWND box){
    GUITHREADINFO info{sizeof(info)};
    if((GetWindowLongPtrW(box,GWL_STYLE)&(ES_MULTILINE|ES_READONLY))||!GetGUIThreadInfo(GetWindowThreadProcessId(box,nullptr),&info)||info.hwndFocus!=box)return false;
    // A classic list or tree knows which box is its own. Another one put into it, for a cell, may
    // pass Enter on to the form, and that presses a button.
    HWND parent=GetParent(box);wchar_t cls[96]{};if(!parent||!GetClassNameW(parent,cls,96))return false;
    std::wstring kind=cls;for(auto& c:kind)c=wchar_t(towlower(c));
    const UINT asks=kind.find(L"syslistview32")!=std::wstring::npos?0x1018:kind.find(L"systreeview32")!=std::wstring::npos?0x110F:0;
    if(asks){DWORD_PTR own=0;return SendMessageTimeoutW(parent,asks,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG,500,&own)&&reinterpret_cast<HWND>(own)==box;}
    if(kind.rfind(L"windowsforms",0)==0)return false;
    ComPtr<IUIAutomationTreeWalker> walk;ComPtr<IUIAutomationElement> outer;CONTROLTYPEID role=0;
    if(FAILED(session().uia->get_ControlViewWalker(walk.GetAddressOf()))||FAILED(walk->GetParentElement(e,outer.GetAddressOf()))||!outer||FAILED(outer->get_CurrentControlType(&role)))return false;
    return role==UIA_ListItemControlTypeId||role==UIA_ListControlTypeId||role==UIA_TreeControlTypeId||role==UIA_TreeItemControlTypeId||role==UIA_DataGridControlTypeId||role==UIA_DataItemControlTypeId;
}
extern "C" const char* od_uia_write(uintptr_t h,uint32_t pid,const OdNode* target,const uint16_t* expected,uint32_t expected_n,const uint16_t* value,uint32_t value_n) noexcept {
    const char* phase="resolve";
    try{
        HWND root=reinterpret_cast<HWND>(h);auto t=exact(root,pid,*target);fresh(root,pid,t,*target);
        auto v=pattern<IUIAutomationValuePattern>(t.e.Get(),UIA_ValuePatternId);BOOL ro=TRUE;need(bool(v),"this field takes no text");
        hr(v->get_CurrentIsReadOnly(&ro),"read-only state");need(!ro,"this field is read-only");
        bool all=false;auto now=whole_text(t.e.Get(),60000,all);
        need(all&&now.size()==expected_n&&std::equal(now.begin(),now.end(),expected),"the text changed since it was read");
        auto lines=[](const uint16_t* p,size_t n){std::vector<uint16_t> r;for(size_t i=0;i<n;++i){if(p[i]==13){r.push_back(10);if(i+1<n&&p[i+1]==10)++i;}else r.push_back(p[i]);}return r;};
        Bstr text;text.p=SysAllocStringLen(reinterpret_cast<const wchar_t*>(value),value_n);need(text.p!=nullptr,"allocate text");
        phase="write";HWND naming=nullptr;
        // Setting the text of a classic box does not mark it as changed, so the
        // application would close it without asking to save. Replace the
        // text the way typing does. That also keeps Undo.
        // Only the part that differs is replaced, so the rest keeps its look.
        UIA_HWND h=nullptr;(void)t.e->get_CurrentNativeWindowHandle(&h);auto box=reinterpret_cast<HWND>(h);const int kind=box&&child_hwnd(root,pid,box)?box_kind(box):0;
        if(kind){
            need(!(GetWindowLongPtrW(box,GWL_STYLE)&(ES_READONLY|ES_PASSWORD)),"this field is protected");
            naming=names_entry(t.e.Get(),box)?box:nullptr;
            const auto old=lines(now.data(),now.size()),fresh_text=lines(value,value_n);
            need((GetWindowLongPtrW(box,GWL_STYLE)&ES_MULTILINE)||std::find(fresh_text.begin(),fresh_text.end(),uint16_t(10))==fresh_text.end(),"this field holds only one line");
            // A box with a fixed pattern takes single keys only. Its program would never learn of a text put there.
            const bool toolkit=[&]{wchar_t cls[96]{};GetClassNameW(box,cls,96);return _wcsnicmp(cls,L"WindowsForms",12)==0;}();
            const bool pattern_box=toolkit&&std::find(old.begin(),old.end(),uint16_t('_'))!=old.end()&&std::none_of(old.begin(),old.end(),[](uint16_t c){return iswalpha(wint_t(c))!=0;});
            need(!pattern_box,"this box has a fixed pattern and can only be typed in by hand");
            size_t from=0,end=0;const size_t least=std::min(old.size(),fresh_text.size());
            while(from<least&&old[from]==fresh_text[from])++from;
            while(from&&old[from-1]>=0xd800&&old[from-1]<=0xdbff)--from;
            while(end<least-from&&old[old.size()-1-end]==fresh_text[fresh_text.size()-1-end])++end;
            while(end&&old[old.size()-end]>=0xdc00&&old[old.size()-end]<=0xdfff)--end;
            // A rich box counts a line break as one character. A plain one counts what it holds:
            // one or two, by the program or the file. So the places are taken from its own text.
            std::vector<size_t> at;const wchar_t* line=L"\r\n";
            if(kind==1){
                std::vector<wchar_t> own(60002);DWORD_PTR got=0;
                need(SendMessageTimeoutW(box,WM_GETTEXT,own.size(),reinterpret_cast<LPARAM>(own.data()),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1500,&got)&&got+1<own.size(),"this field could not be read again");
                size_t both=0,one=0;wint_t single=10;
                for(size_t i=0;i<size_t(got);++i){at.push_back(i);if(own[i]==13&&i+1<size_t(got)&&own[i+1]==10){++i;++both;}else if(own[i]==13||own[i]==10){++one;single=wint_t(own[i]);}}
                at.push_back(size_t(got));
                need(at.size()==old.size()+1,"the text changed since it was read");
                for(size_t i=0;i<old.size();++i){const auto c=uint16_t(own[at[i]]);need((c==13?uint16_t(10):c)==old[i],"the text changed since it was read");}
                if(one&&!both)line=single==13?L"\r":L"\n";
            }
            auto place=[&](size_t n){return kind==1?at[n]:n;};
            std::wstring part;for(size_t i=from;i<fresh_text.size()-end;++i){if(fresh_text[i]==10)part+=line;else part+=wchar_t(fresh_text[i]);}
            const size_t kept=kind==1?at.back():old.size();
            need(box_fits(box,kind,kept-(place(old.size()-end)-place(from))+part.size()),"this box takes only a shorter text. Nothing was changed");
            // Where the user is in this box, to be there again afterwards.
            DWORD caret_from=0,caret_to=0;DWORD_PTR asked=0;GUITHREADINFO focus{sizeof(focus)};
            const bool in_use=!naming&&GetGUIThreadInfo(GetWindowThreadProcessId(box,nullptr),&focus)&&focus.hwndFocus==box
                &&SendMessageTimeoutW(box,EM_GETSEL,reinterpret_cast<WPARAM>(&caret_from),reinterpret_cast<LPARAM>(&caret_to),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,500,&asked);
            auto select=[&](size_t a,size_t b){DWORD_PTR done=0;return SendMessageTimeoutW(box,EM_SETSEL,a,LPARAM(b),SMTO_BLOCK|SMTO_ABORTIFHUNG|SMTO_ERRORONEXIT,1000,&done)!=0;};
            // A picture or another object counts as one place in the box and as a word in its text.
            // So the words there and a little around them are read back from the places themselves.
            size_t near_from=from>4?from-4:0,near_to=std::min(old.size(),old.size()-end+4);
            while(near_from&&old[near_from]>=0xdc00&&old[near_from]<=0xdfff)--near_from;
            while(near_to<old.size()&&old[near_to]>=0xdc00&&old[near_to]<=0xdfff)++near_to;
            if(kind==2&&near_to>near_from){
                auto shown=pattern<IUIAutomationTextPattern>(t.e.Get(),UIA_TextPatternId);
                if(shown){
                    std::vector<uint16_t> marked;
                    if(select(near_from,near_to)){
                        ComPtr<IUIAutomationTextRangeArray> ranges;ComPtr<IUIAutomationTextRange> range;Bstr words;
                        if(SUCCEEDED(shown->GetSelection(ranges.GetAddressOf()))&&ranges&&SUCCEEDED(ranges->GetElement(0,range.GetAddressOf()))&&range&&SUCCEEDED(range->GetText(60002,&words.p))&&words.p)
                            marked=lines(reinterpret_cast<const uint16_t*>(words.p),SysStringLen(words.p));
                    }
                    if(marked.size()!=near_to-near_from||!std::equal(marked.begin(),marked.end(),old.begin()+ptrdiff_t(near_from))){
                        (void)select(in_use?caret_from:0,in_use?caret_to:0);
                        return "this box holds a picture or another object, so the place of the text is not certain. Nothing was changed, and it can only be typed in by hand";
                    }
                }
            }
            if(!whole_messages(box,WPARAM(place(from)),LPARAM(place(old.size()-end)),part.c_str()))throw std::runtime_error("the field did not take the text; outcome uncertain");
            // Text that was taken like typing can be undone. If not, only the picture of the box changed.
            DWORD_PTR undo=0;
            if(in_use){
                const size_t gone=place(old.size()-end),grown=place(from)+(kind==1?part.size():fresh_text.size()-end-from);
                auto moved=[&](size_t spot){return spot>=gone?spot-gone+grown:spot<=place(from)?spot:grown;};
                (void)select(moved(caret_from),moved(caret_to));
            }
            std::wstring whole;for(const auto c:fresh_text){if(c==10)whole+=line;else whole+=wchar_t(c);}
            // A program that writes capitals or takes out spaces did learn of the text. A rich box has no fixed pattern.
            if(toolkit&&kind==1&&old!=fresh_text&&box_holds(box,whole.c_str())&&SendMessageTimeoutW(box,EM_CANUNDO,0,0,SMTO_BLOCK|SMTO_ABORTIFHUNG,1000,&undo)&&!undo){
                // Only its picture changed. Show again what the program really holds.
                std::wstring was;for(size_t i=0;i<now.size();++i)was+=wchar_t(now[i]);
                bool full=false;std::vector<uint16_t> shown;
                if(whole_messages(box,0,-1,was.c_str())){auto back=whole_text(t.e.Get(),60000,full);shown.assign(back.begin(),back.end());}
                if(full&&lines(shown.data(),shown.size())==old)return "this box did not take the text and can only be typed in by hand";
                return "the program may not have taken this text; outcome uncertain";
            }
        }else hr(v->SetValue(text.p),"the field refused the text");
        phase="confirm";const auto want=lines(value,value_n);const bool closed=expected_n&&(expected[expected_n-1]==13||expected[expected_n-1]==10);auto deadline=Clock::now()+std::chrono::milliseconds(1500);
        do{auto after=whole_text(t.e.Get(),60000,all);auto got=lines(after.data(),after.size());
            // A rich text box always ends with a break of its own. It had one before, so it is not new text.
            if(closed&&!got.empty()&&got.back()==10&&got.size()==want.size()+1)got.pop_back();
            if(all&&got==want){
                // A new name counts once Enter confirms it. Anything else takes it back.
                if(naming)need(PostMessageW(naming,WM_KEYDOWN,VK_RETURN,1)&&PostMessageW(naming,WM_CHAR,VK_RETURN,1),"the name was typed but not confirmed; outcome uncertain");
                return nullptr;}
            Sleep(10);}while(Clock::now()<deadline);
        return "the field does not hold the written text; outcome uncertain";
    }catch(const std::exception& e){static thread_local char msg[256];std::snprintf(msg,sizeof(msg),"field writing failed (%s): %.200s",phase,e.what());return msg;}
    catch(...){return "field writing failed; outcome uncertain";}
}
