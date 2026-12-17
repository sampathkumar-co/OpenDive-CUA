// Read-only MSAA compatibility probe. Never used to authorize an action.
#define NOMINMAX
#include <windows.h>
#include <oleacc.h>
#include <oleauto.h>
#include <wrl/client.h>
#include <iostream>
#include <string>
#include <cstdlib>
using Microsoft::WRL::ComPtr;
struct Variant { VARIANT v; Variant(){VariantInit(&v);} ~Variant(){VariantClear(&v);} };
struct Name { BSTR b=nullptr; ~Name(){SysFreeString(b);} };
int wmain(int argc,wchar_t** argv){
    if(argc!=4)return 2;
    auto root=reinterpret_cast<HWND>(static_cast<uintptr_t>(std::wcstoull(argv[1],nullptr,10)));
    auto parent=reinterpret_cast<HWND>(static_cast<uintptr_t>(std::wcstoull(argv[2],nullptr,10)));
    auto pid=static_cast<DWORD>(std::wcstoul(argv[3],nullptr,10));
    DWORD rp=0,pp=0;GetWindowThreadProcessId(root,&rp);GetWindowThreadProcessId(parent,&pp);
    if(!IsWindow(root)||!IsWindow(parent)||!IsChild(root,parent)||rp!=pid||pp!=pid||!IsWindowVisible(parent))return 3;
    wchar_t cls[80]{};if(!RealGetWindowClassW(parent,cls,80))return 4;
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 6;
    int rc=0;
    {
        ComPtr<IAccessible> a;
        if(FAILED(AccessibleObjectFromWindow(parent,OBJID_CLIENT,IID_IAccessible,reinterpret_cast<void**>(a.GetAddressOf())))||!a)rc=7;
        else{
            Variant self,role;self.v.vt=VT_I4;self.v.lVal=CHILDID_SELF;
            long count=0;
            // Match an actual accessibility container role rather than the
            // window class name of a managed framework wrapper.
            if(FAILED(a->get_accRole(self.v,&role.v))||role.v.vt!=VT_I4||
               (role.v.lVal!=ROLE_SYSTEM_LIST&&role.v.lVal!=ROLE_SYSTEM_PAGETABLIST))rc=5;
            else if(FAILED(a->get_accChildCount(&count))||count<1||count>64)rc=8;
            else{
                VARIANT children[64];for(auto& v:children)VariantInit(&v);
                long actual=0;
                HRESULT hr=AccessibleChildren(a.Get(),0,count,children,&actual);
                if(FAILED(hr)||actual!=count)rc=9;
                else{
                    std::wcout<<L"MSAA_PARENT "<<reinterpret_cast<uintptr_t>(parent)<<L" "<<cls<<L" count="<<count<<L"\n";
                    for(long i=0;i<actual;++i){
                        ComPtr<IAccessible> child;Variant key;
                        IAccessible* source=a.Get();
                        if(children[i].vt==VT_I4){key.v.vt=VT_I4;key.v.lVal=children[i].lVal;}
                        else if(children[i].vt==VT_DISPATCH&&children[i].pdispVal&&SUCCEEDED(children[i].pdispVal->QueryInterface(IID_PPV_ARGS(child.GetAddressOf())))){
                            source=child.Get();key.v.vt=VT_I4;key.v.lVal=CHILDID_SELF;
                        }else{rc=10;break;}
                        Name name;Variant role,state;
                        auto n=source->get_accName(key.v,&name.b);
                        auto r=source->get_accRole(key.v,&role.v);
                        auto s=source->get_accState(key.v,&state.v);
                        if(FAILED(n)||FAILED(r)||FAILED(s)||role.v.vt!=VT_I4||state.v.vt!=VT_I4){rc=11;break;}
                        std::wcout<<L"MSAA_CHILD "<<i<<L" variant="<<children[i].vt<<L" child_id="<<key.v.lVal<<L" role="<<role.v.lVal<<L" state="<<state.v.lVal<<L" name="<<(name.b?name.b:L"")<<L"\n";
                    }
                }
                for(auto& v:children)VariantClear(&v);
            }
        }
    }
    CoUninitialize();return rc;
}
