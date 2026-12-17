// Standalone development probe. Call with an owned fixture root HWND and PID.
// Read the actual property independently of GetRuntimeId. Fails on mismatch.
// This is a direct/property agreement test, not evidence of absent-direct recovery.
#include "../src/windows_uia.cpp"
int main(int argc,char** argv){
    try{
        need(argc==3,"expected root HWND and PID");
        auto hwnd=reinterpret_cast<HWND>(std::stoull(argv[1]));
        auto pid=std::stoul(argv[2]);
        DWORD owner=0;
        need(IsWindowVisible(hwnd)&&GetWindowThreadProcessId(hwnd,&owner)&&owner==pid,"invalid owned fixture");
        ComPtr<IUIAutomationElement> e;
        hr(session().uia->ElementFromHandle(hwnd,e.GetAddressOf()),"fixture root");
        need(bool(e),"fixture root missing");
        Array a;
        auto direct=e->GetRuntimeId(&a.p);
        OdNode normal{},property{};
        bool available=SUCCEEDED(direct)&&copy_runtime_id(a.p,normal);
        runtime_property(e.Get(),property,direct);
        need(property.n>0&&(property.flags&runtime_from_property),"missing genuine property");
        if(available){
            need(normal.n==property.n&&std::equal(normal.runtime,normal.runtime+normal.n,property.runtime),"identity conflict");
        }
        std::printf("{\"direct_available\":%s,\"runtime_property\":[",available?"true":"false");
        for(int i=0;i<property.n;i++)std::printf("%s%d",i?",":"",property.runtime[i]);
        std::puts("]}");
        return 0;
    }catch(const std::exception& e){
        std::fprintf(stderr,"%s\n",e.what());
        return 1;
    }
}
