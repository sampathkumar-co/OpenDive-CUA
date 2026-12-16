// Windows shell's installed-app catalog. Never run parsing names, shortcuts,
// arbitrary executables, arguments or shell verbs. Activation uses only a
// separately approved, freshly enumerated packaged application identity.
#define NOMINMAX
#include <windows.h>
#include <shobjidl.h>
#include <shlobj.h>
#include <propkey.h>
#include <wrl/client.h>
#include <cstring>
#include <stdexcept>
#include <cwchar>
#include <cstdint>
#include <cstdio>
using Microsoft::WRL::ComPtr;
namespace {
struct Apartment{
 Apartment(){if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))throw std::runtime_error("app COM init failed");}
 ~Apartment(){CoUninitialize();}
};
void check(bool b,const char* m){if(!b)throw std::runtime_error(m);}
struct Text{PWSTR p=nullptr;~Text(){CoTaskMemFree(p);}};
const char* error(const char* e){static thread_local char b[192];std::snprintf(b,sizeof(b),"app catalog/activation: %.155s",e);return b;}
bool matches(const wchar_t* s,const wchar_t* q,bool exact){
 if(!s||!*s)return false;
 if(exact)return CompareStringOrdinal(s,-1,q,-1,TRUE)==CSTR_EQUAL;
 return FindStringOrdinal(FIND_FROMSTART,s,int(wcslen(s)),q,int(wcslen(q)),TRUE)>=0;
}
}
extern "C" {
struct OdApp{uint16_t name[513],id[513];};
}
extern "C" const char* od_app_catalog(const uint16_t* query,uint32_t exact,OdApp* out,uint32_t cap,uint32_t* count,uint32_t* truncated,uint32_t* skipped) noexcept{
 try{
  check(query&&out&&count&&truncated&&skipped&&cap>0&&cap<=64,"catalog budget");
  *count=0;*truncated=0;*skipped=0;
  Apartment apartment;
  ComPtr<IShellItem> folder;
  check(SUCCEEDED(SHCreateItemFromParsingName(L"shell:AppsFolder",nullptr,IID_PPV_ARGS(folder.GetAddressOf()))),"AppsFolder unavailable");
  ComPtr<IEnumShellItems> entries;
  check(SUCCEEDED(folder->BindToHandler(nullptr,BHID_EnumItems,IID_PPV_ARGS(entries.GetAddressOf()))),"catalog enumerator unavailable");
  const auto* q=reinterpret_cast<const wchar_t*>(query);
  for(unsigned i=0;i<2048;++i){
   ComPtr<IShellItem> item;ULONG fetched=0;
   HRESULT h=entries->Next(1,item.GetAddressOf(),&fetched);
   if(h==S_FALSE&&fetched==0)return nullptr;
   check(h==S_OK&&fetched==1&&item,"catalog enumeration incomplete");
   ComPtr<IShellItem2> props;Text name,id;
   if(FAILED(item.As(&props))||FAILED(item->GetDisplayName(SIGDN_NORMALDISPLAY,&name.p))||
      FAILED(props->GetString(PKEY_AppUserModel_ID,&id.p))||!name.p||!id.p||!*name.p||!*id.p){++*skipped;continue;}
   if(wcslen(name.p)>512||wcslen(id.p)>512){++*skipped;continue;}
   if(!(matches(id.p,q,exact!=0)||(!exact&&matches(name.p,q,false))))continue;
   if(*count==cap){*truncated=1;return nullptr;}
   auto& row=out[(*count)++];row={};
   std::memcpy(row.name,name.p,(wcslen(name.p)+1)*2);std::memcpy(row.id,id.p,(wcslen(id.p)+1)*2);
  }
  *truncated=1;return nullptr;
 }catch(const std::exception& e){return error(e.what());}catch(...){return error("unexpected catalog failure");}
}
extern "C" const char* od_app_activate(const uint16_t* id,uint32_t* pid) noexcept{
 try{
  check(id&&pid,"missing activation identity");*pid=0;
  Apartment apartment;
  ComPtr<IApplicationActivationManager> manager;
  check(SUCCEEDED(CoCreateInstance(CLSID_ApplicationActivationManager,nullptr,CLSCTX_LOCAL_SERVER,IID_PPV_ARGS(manager.GetAddressOf()))),"activation manager unavailable");
  DWORD process=0;
  HRESULT h=manager->ActivateApplication(reinterpret_cast<const wchar_t*>(id),nullptr,AO_NONE,&process);
  check(SUCCEEDED(h)&&process>0,"activation failed; outcome uncertain");
  *pid=process;return nullptr;
 }catch(const std::exception& e){return error(e.what());}catch(...){return error("activation outcome uncertain");}
}
