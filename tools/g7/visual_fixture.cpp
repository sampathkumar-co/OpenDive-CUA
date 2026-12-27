// Procedural Win32 fixture. No application-specific executor logic.
#define UNICODE
#define _UNICODE
#define NOMINMAX
#include <windows.h>
#include <commctrl.h>
#include <algorithm>
#include <numeric>
#include <random>
#include <vector>
#include <cstdlib>
#include <string>
static bool preview_mode=false;
static bool grounding_mode=false,grounding_duplicate=false;
static bool reference_mode=false,reference_duplicate=false,reference_missing=false;
static unsigned reference_seed=0;
static bool watch_mode=false,watch_changed=false;
static unsigned watch_updates=0;
static int watch_x=64,watch_y=96;
static int grounding_clicks=0,grounding_x=80;
static bool surface_mode=false,surface_down=false;
static int surface_x=620;
static HFONT grounding_font=nullptr;
static bool preview_changed=false;
void paint_preview(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);int mx=r.right/2,my=r.bottom/2;
 RECT boxes[]={{0,0,mx,my},{mx,0,r.right,my},{0,my,mx,r.bottom},{mx,my,r.right,r.bottom}};
 COLORREF colors[]={preview_changed?RGB(70,90,120):RGB(220,30,40),RGB(30,200,70),RGB(20,80,220),RGB(240,210,30)};
 for(int i=0;i<4;++i){HBRUSH b=CreateSolidBrush(colors[i]);FillRect(dc,&boxes[i],b);DeleteObject(b);}
}
void paint_reference(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);FillRect(dc,&r,(HBRUSH)GetStockObject(WHITE_BRUSH));
 // Arbitrary, seed-dependent colored patterns with no OCR labels.
 int x=64+int(reference_seed%7)*48,y=64+int(reference_seed%5)*32;
 auto draw=[&](int ox,int oy,bool distractor){
     for(int j=0;j<16;j++)for(int i=0;i<16;i++){
        int k=j*16+i;
        COLORREF c=RGB((k*17+reference_seed*13)%251,(k*31+reference_seed*7)%251,(k*47+reference_seed*3)%251);
        if(distractor&&i==8&&j==8)c^=1;
        SetPixelV(dc,ox+i,oy+j,c);
     }
 };
 if(!reference_missing)draw(x,y,false);
 if(reference_duplicate)draw(x+300,y+120,false);
 draw(x+300,y,true);
}
void paint_grounding(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);FillRect(dc,&r,(HBRUSH)GetStockObject(WHITE_BRUSH));
 auto old=SelectObject(dc,grounding_font);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,RGB(0,0,0));
 TextOutW(dc,grounding_x,60,L"Export",6);
 if(grounding_duplicate)TextOutW(dc,grounding_x,120,L"Export",6);
 SelectObject(dc,old);
 if(surface_mode){RECT tile{surface_x,100,surface_x+80,180};HBRUSH b=CreateSolidBrush(RGB(30,110,190));FillRect(dc,&tile,b);DeleteObject(b);}
}
void paint_watch(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);FillRect(dc,&r,(HBRUSH)GetStockObject(WHITE_BRUSH));
 RECT tile{watch_x,watch_y,watch_x+32,watch_y+32};
 HBRUSH brush=CreateSolidBrush(watch_changed?RGB(20,70,180):RGB(180,70,20));
 FillRect(dc,&tile,brush);DeleteObject(brush);
}
static bool hybrid_mode=false,hybrid_moved=false,hybrid_down=false;
static int hybrid_clicked=0,hybrid_count=0;
static RECT hybrid_face(int row){
    const int x=hybrid_moved?350:275, y=(hybrid_moved?90:72)+row*108;
    return {x,y,x+200,y+68};
}
static const wchar_t* hybrid_target(){return hybrid_moved?L"Publish":L"Inspect";}
static const wchar_t* hybrid_witness(){return hybrid_moved?L"Transfer recorded":L"Review recorded";}
static void paint_hybrid(HWND window,HDC dc){
    RECT client{};GetClientRect(window,&client);
    FillRect(dc,&client,reinterpret_cast<HBRUSH>(GetStockObject(WHITE_BRUSH)));
    auto previous=SelectObject(dc,grounding_font);
    SetBkMode(dc,TRANSPARENT);SetTextColor(dc,RGB(18,29,40));
    for(int row=0;row<2;++row){
        auto box=hybrid_face(row);
        auto brush=CreateSolidBrush(RGB(229,238,245));
        FillRect(dc,&box,brush);DeleteObject(brush);
        auto label=row==0?L"North lane":L"South lane";
        TextOutW(dc,55,box.top+18,label,int(wcslen(label)));
        DrawTextW(dc,hybrid_target(),-1,&box,DT_CENTER|DT_VCENTER|DT_SINGLELINE);
    }
    const auto status=hybrid_clicked?hybrid_witness():L"Waiting";
    TextOutW(dc,55,330,status,int(wcslen(status)));
    SelectObject(dc,previous);
}

LRESULT CALLBACK proc(HWND w,UINT m,WPARAM p,LPARAM l){
 if(hybrid_mode){
    if(m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_hybrid(w,dc);EndPaint(w,&ps);return 0;}
    if(m==WM_APP+90)return hybrid_count*10+hybrid_clicked;
    if(m==WM_APP+91&&p<2&&l>=0&&l<4){
        auto box=hybrid_face(int(p));
        POINT origin{0,0};
        if(!ClientToScreen(w,&origin))return 0;
        const LONG bounds[]={box.left+origin.x,box.top+origin.y,box.right+origin.x,box.bottom+origin.y};
        return bounds[l];
    }
    if(m==WM_LBUTTONDOWN||m==WM_LBUTTONUP){
        POINT point{short(LOWORD(l)),short(HIWORD(l))};
        int selected=0;
        for(int row=0;row<2;++row){auto box=hybrid_face(row);if(PtInRect(&box,point)) selected=row+1;}
        if(m==WM_LBUTTONDOWN){hybrid_down=selected!=0;return 0;}
        if(hybrid_down&&selected){hybrid_clicked=selected;++hybrid_count;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);}
        hybrid_down=false;return 0;
    }
 }

 if(reference_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_reference(w,dc);EndPaint(w,&ps);return 0;}
 if(watch_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_watch(w,dc);EndPaint(w,&ps);return 0;}
 if(watch_mode&&m==WM_APP+85){watch_changed=!watch_changed;++watch_updates;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return watch_updates;}
 if(watch_mode&&m==WM_APP+86)return watch_updates+1;
 if(watch_mode&&m==WM_APP+87)return SetWindowDisplayAffinity(w,0x11)?1:0;
 if(grounding_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_grounding(w,dc);EndPaint(w,&ps);return 0;}
 if(surface_mode&&(m==WM_LBUTTONDOWN||m==WM_LBUTTONUP)){
    int x=short(LOWORD(l)),y=short(HIWORD(l));bool inside=x>=surface_x&&x<surface_x+80&&y>=100&&y<180;
    if(m==WM_LBUTTONDOWN){surface_down=inside;return 0;}
    if(surface_down&&inside){++grounding_clicks;HWND witness=GetDlgItem(w,4203);if(witness)SetWindowTextW(witness,L"Done");}
    surface_down=false;return 0;
 }
 if(surface_mode&&m==WM_APP+88)return surface_x+1;
 if(grounding_mode&&m==WM_COMMAND&&HIWORD(p)==BN_CLICKED){++grounding_clicks;if(LOWORD(p)==4201){HWND witness=GetDlgItem(w,4203);if(witness)SetWindowTextW(witness,L"Done");}return 0;}
 if(grounding_mode&&m==WM_APP+83)return grounding_clicks+1;
 if(grounding_mode&&m==WM_APP+84)return grounding_x+1;
 if(preview_mode&&m==WM_PRINTCLIENT){paint_preview(w,reinterpret_cast<HDC>(p));return 0;}
 if(preview_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_preview(w,dc);EndPaint(w,&ps);return 0;}
 if(preview_mode&&m==WM_APP+82){preview_changed=!preview_changed;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 1;}
 if(m==WM_APP+81){NotifyWinEvent(EVENT_OBJECT_VALUECHANGE,w,OBJID_CLIENT,CHILDID_SELF);return 1;}
 if(m==WM_DESTROY){PostQuitMessage(0);return 0;}return DefWindowProcW(w,m,p,l);
}
int WINAPI wWinMain(HINSTANCE instance,HINSTANCE,PWSTR cmd,int){
 // Physical-pixel fixture contract, matching the independent geometry oracle.
 // Optional unaware variant is deliberately retained for compatibility tests.
 const bool unaware=std::wstring(cmd).find(L"dpi-unaware")!=std::wstring::npos;
 if(!SetThreadDpiAwarenessContext(unaware?DPI_AWARENESS_CONTEXT_UNAWARE:DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2))return 17;
 unsigned seed=std::wcstoul(cmd,nullptr,10);std::mt19937 rng(seed);
 WNDCLASSW c{};c.hInstance=instance;c.lpfnWndProc=proc;c.lpszClassName=L"ODProceduralFixture";c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);
 if(!RegisterClassW(&c))return 1;
 grounding_mode=std::wstring(cmd).find(L"grounding")!=std::wstring::npos;
 watch_mode=std::wstring(cmd).find(L"visualwatch")!=std::wstring::npos;
 reference_mode=std::wstring(cmd).find(L"visualreference")!=std::wstring::npos;
 HWND root=CreateWindowExW((grounding_mode||watch_mode||reference_mode)?WS_EX_APPWINDOW:0,c.lpszClassName,L"UEP procedural test",(grounding_mode||watch_mode||reference_mode)?WS_POPUP|WS_CLIPCHILDREN:WS_OVERLAPPEDWINDOW,40,40,(watch_mode||reference_mode)?960:grounding_mode?900:980,(watch_mode||reference_mode)?544:grounding_mode?520:620,nullptr,nullptr,instance,nullptr);
 if(!root)return 2;
 if(std::wstring(cmd).find(L"hybrid")!=std::wstring::npos){
    hybrid_mode=true;hybrid_moved=std::wstring(cmd).find(L"moved")!=std::wstring::npos;
    grounding_font=CreateFontW(-29,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Segoe UI");
    if(!grounding_font)return 11;
    SetWindowPos(root,nullptr,hybrid_moved?180:50,hybrid_moved?120:70,hybrid_moved?745:690,465,
                 SWP_NOZORDER|SWP_NOACTIVATE);
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    DeleteObject(grounding_font);return 0;
 }
 if(reference_mode){
    reference_seed=seed;
    reference_duplicate=std::wstring(cmd).find(L"duplicate")!=std::wstring::npos;
    reference_missing=std::wstring(cmd).find(L"missing")!=std::wstring::npos;
    if(std::wstring(cmd).find(L"protected")!=std::wstring::npos&&!SetWindowDisplayAffinity(root,0x11))return 15;
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
 }
 if(watch_mode){
    watch_x=64+int(seed%7)*32;watch_y=96+int(seed%3)*32;
    if(std::wstring(cmd).find(L"protected")!=std::wstring::npos&&!SetWindowDisplayAffinity(root,0x11))return 14;
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
 }
 if(grounding_mode){
    grounding_duplicate=std::wstring(cmd).find(L"duplicate")!=std::wstring::npos;
    grounding_x=80+(seed%5)*37;
    surface_mode=std::wstring(cmd).find(L"surface")!=std::wstring::npos;surface_x=620+int(seed%5)*23;
    grounding_font=CreateFontW(-36,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Segoe UI");
    if(!grounding_font)return 11;
    HWND a=CreateWindowExW(0,L"BUTTON",L"Apply",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,80,230,220,80,root,(HMENU)(INT_PTR)4201,instance,nullptr);
    HWND b=CreateWindowExW(0,L"BUTTON",L"Cancel",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,380,230,220,80,root,(HMENU)(INT_PTR)4202,instance,nullptr);
    if(!a||!b)return 12;
    if(surface_mode||std::wstring(cmd).find(L"invoke")!=std::wstring::npos){if(!CreateWindowExW(0,L"STATIC",L"Ready",WS_CHILD|WS_VISIBLE,80,350,220,40,root,(HMENU)(INT_PTR)4203,instance,nullptr))return 16;}
    SendMessageW(a,WM_SETFONT,(WPARAM)grounding_font,TRUE);SendMessageW(b,WM_SETFONT,(WPARAM)grounding_font,TRUE);
    if(std::wstring(cmd).find(L"protected")!=std::wstring::npos&&!SetWindowDisplayAffinity(root,0x11))return 13;
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    DeleteObject(grounding_font);return 0;
 }
 if(std::wstring(cmd).find(L"preview")!=std::wstring::npos){
    preview_mode=true;
    if(std::wstring(cmd).find(L"protected")!=std::wstring::npos){
        if(!SetWindowDisplayAffinity(root,0x11))return 9;
    }
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
 }
 if(std::wstring(cmd).find(L"patterns")!=std::wstring::npos){
    INITCOMMONCONTROLSEX cc{sizeof(cc),ICC_BAR_CLASSES|ICC_LISTVIEW_CLASSES};if(!InitCommonControlsEx(&cc))return 7;
    HWND slider=CreateWindowExW(0,TRACKBAR_CLASSW,L"",WS_CHILD|WS_VISIBLE|TBS_AUTOTICKS|WS_TABSTOP,20,20,400,60,root,(HMENU)(INT_PTR)4001,instance,nullptr);
    HWND combo=CreateWindowExW(0,L"COMBOBOX",L"",WS_CHILD|WS_VISIBLE|CBS_DROPDOWNLIST|WS_VSCROLL,20,100,200,180,root,(HMENU)(INT_PTR)4002,instance,nullptr);
    HWND list=CreateWindowExW(0,L"LISTBOX",L"",WS_CHILD|WS_VISIBLE|WS_BORDER|WS_VSCROLL|LBS_NOTIFY,20,200,300,200,root,(HMENU)(INT_PTR)4003,instance,nullptr);
    HWND check=CreateWindowExW(0,L"BUTTON",L"Enable option",WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX|WS_TABSTOP,360,210,170,28,root,(HMENU)(INT_PTR)4004,instance,nullptr);
    HWND button1=CreateWindowExW(0,L"BUTTON",L"Apply selection",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,360,260,170,28,root,(HMENU)(INT_PTR)4005,instance,nullptr);
    HWND button2=CreateWindowExW(0,L"BUTTON",L"Apply selection",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,360,300,170,28,root,(HMENU)(INT_PTR)4006,instance,nullptr);
    HWND edit=CreateWindowExW(0,L"EDIT",L"",WS_CHILD|WS_VISIBLE|WS_BORDER|ES_MULTILINE,560,20,320,100,root,(HMENU)(INT_PTR)4007,instance,nullptr);
    HWND grid=CreateWindowExW(0,WC_LISTVIEWW,L"",WS_CHILD|WS_VISIBLE|WS_BORDER|LVS_REPORT|LVS_SINGLESEL,560,150,320,180,root,(HMENU)(INT_PTR)4008,instance,nullptr);
    HWND dup1=CreateWindowExW(0,L"BUTTON",L"Duplicate option",WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX,360,350,170,28,root,(HMENU)(INT_PTR)4009,instance,nullptr);
    HWND dup2=CreateWindowExW(0,L"BUTTON",L"Duplicate option",WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX,360,390,170,28,root,(HMENU)(INT_PTR)4010,instance,nullptr);
    if(!slider||!combo||!list||!check||!button1||!button2||!edit||!grid||!dup1||!dup2)return 8;
    SetWindowTextW(edit,std::wstring(2500,L'X').c_str());
    for(int col=0;col<2;col++){std::wstring title=L"Column "+std::to_wstring(col);LVCOLUMNW c{};c.mask=LVCF_TEXT|LVCF_WIDTH;c.pszText=title.data();c.cx=120;SendMessageW(grid,LVM_INSERTCOLUMNW,col,(LPARAM)&c);}
    for(int row=0;row<3;row++){
        std::wstring text=L"Item "+std::to_wstring(row);LVITEMW i{};i.mask=LVIF_TEXT;i.iItem=row;i.pszText=text.data();SendMessageW(grid,LVM_INSERTITEMW,0,(LPARAM)&i);
        std::wstring extra=L"Data "+std::to_wstring(row);i.iSubItem=1;i.pszText=extra.data();SendMessageW(grid,LVM_SETITEMTEXTW,row,(LPARAM)&i);
    }
    SendMessageW(slider,TBM_SETRANGE,TRUE,MAKELPARAM(0,100));SendMessageW(slider,TBM_SETPOS,TRUE,20);
    for(int i=0;i<20;i++){auto name=L"Choice "+std::to_wstring(i);SendMessageW(combo,CB_ADDSTRING,0,(LPARAM)name.c_str());}
    SendMessageW(combo,CB_SETCURSEL,0,0);
    for(int i=0;i<120;i++){auto name=L"Row "+std::to_wstring(i);SendMessageW(list,LB_ADDSTRING,0,(LPARAM)name.c_str());}
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
 }
 std::vector<int> ids(96);std::iota(ids.begin(),ids.end(),1000);std::shuffle(ids.begin(),ids.end(),rng);
 bool nested=(seed%2)==0;
 for(int i=0;i<96;i++){
    HWND parent=root;int x=12+(i%8)*116,y=15+(i/8)*42;
    // In alternate seeds, distribute controls into four native group boxes.
    static HWND groups[4]{};
    if(nested){int g=i/24;if(!groups[g]){
        groups[g]=CreateWindowExW(WS_EX_CONTROLPARENT,L"BUTTON",(L"Group "+std::to_wstring(g)).c_str(),WS_CHILD|WS_VISIBLE|BS_GROUPBOX,8+(g%2)*470,8+(g/2)*268,460,258,root,(HMENU)(INT_PTR)(2000+g),instance,nullptr);
        if(!groups[g])return 3;
    }parent=groups[g];int j=i%24;x=10+(j%4)*112;y=24+(j/4)*35;}
    HWND edit=CreateWindowExW(0,L"EDIT",L"",WS_CHILD|WS_VISIBLE|WS_BORDER|ES_AUTOHSCROLL|WS_TABSTOP,x,y,104,25,parent,(HMENU)(INT_PTR)ids[i],instance,nullptr);
    if(!edit)return 4;
 }
 HWND pass=CreateWindowExW(0,L"EDIT",L"UEP_PRIVATE_CANARY_9381",WS_CHILD|WS_VISIBLE|ES_PASSWORD|WS_BORDER,12,548,110,25,root,(HMENU)(INT_PTR)3000,instance,nullptr);
 if(!pass)return 5;
 ShowWindow(root,SW_SHOW);UpdateWindow(root);
 if(std::wstring(cmd).find(L"graph")!=std::wstring::npos){
    HWND dialog=CreateWindowExW(0,c.lpszClassName,L"UEP owned secondary window",WS_OVERLAPPEDWINDOW,160,160,300,180,root,nullptr,instance,nullptr);
    if(!dialog)return 6;ShowWindow(dialog,SW_SHOW);UpdateWindow(dialog);
 }
 MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
 return 0;
}
