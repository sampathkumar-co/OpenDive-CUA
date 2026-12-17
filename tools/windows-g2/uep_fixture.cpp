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
static bool appearance_mode=false,appearance_disappear=false;
static int appearance_clicks=0;
static UINT appearance_delay=25;
static bool grounding_mode=false,grounding_duplicate=false,grounding_reorder=false;
static bool canvas_mode=false,canvas_wrong=false,canvas_duplicate=false,canvas_done=false,canvas_changed=false;
static int canvas_x=80,canvas_clicks=0,canvas_last_x=-1,canvas_last_y=-1;
static HFONT canvas_font=nullptr;
static int canvas_scroll_expected=0,canvas_scroll_received=0;
static bool canvas_drag=false,canvas_drag_started=false;static int canvas_drag_moves=0;
static bool canvas_type=false;static std::wstring canvas_typed;
void paint_canvas(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);FillRect(dc,&r,(HBRUSH)GetStockObject(WHITE_BRUSH));
 auto old=SelectObject(dc,canvas_font);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,RGB(0,0,0));
 RECT button{canvas_x-12,55,canvas_x+200,125};Rectangle(dc,button.left,button.top,button.right,button.bottom);
 if(canvas_drag){TextOutW(dc,canvas_x,65,L"Move",4);Rectangle(dc,490,55,690,125);TextOutW(dc,500,65,L"Drop",4);}else if(canvas_type)TextOutW(dc,canvas_x,65,L"Draft",5);else if(canvas_scroll_expected)TextOutW(dc,canvas_x,65,L"Browse",6);else TextOutW(dc,canvas_x,65,L"Apply",5);
 if(canvas_done&&!canvas_wrong){
    TextOutW(dc,80,200,L"Completed",9);
    if(canvas_duplicate)TextOutW(dc,80,300,L"Completed",9);
 }
 if(canvas_changed){RECT mark{10,10,40,40};FillRect(dc,&mark,(HBRUSH)GetStockObject(BLACK_BRUSH));}
 SelectObject(dc,old);
}
static int state_case=0,state_clicks=0;
static HWND state_target=nullptr;
static std::wstring state_label;
HWND new_state_target(HWND root,bool checked){
    auto h=CreateWindowExW(0,L"BUTTON",state_label.c_str(),WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX,80,100,260,40,root,(HMENU)(INT_PTR)4301,GetModuleHandleW(nullptr),nullptr);
    if(h)SendMessageW(h,BM_SETCHECK,checked?BST_CHECKED:BST_UNCHECKED,0);
    return h;
}
static bool reference_mode=false,reference_duplicate=false,reference_missing=false;
static unsigned reference_seed=0;
static bool watch_mode=false,watch_changed=false;
static unsigned watch_updates=0;
static int watch_x=64,watch_y=96;
static int grounding_clicks=0,grounding_x=80;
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
}
void paint_watch(HWND w,HDC dc){
 RECT r{};GetClientRect(w,&r);FillRect(dc,&r,(HBRUSH)GetStockObject(WHITE_BRUSH));
 RECT tile{watch_x,watch_y,watch_x+32,watch_y+32};
 HBRUSH brush=CreateSolidBrush(watch_changed?RGB(20,70,180):RGB(180,70,20));
 FillRect(dc,&tile,brush);DeleteObject(brush);
}
LRESULT CALLBACK proc(HWND w,UINT m,WPARAM p,LPARAM l){
 if(canvas_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_canvas(w,dc);EndPaint(w,&ps);return 0;}
 if(canvas_mode&&m==WM_APP+93)return canvas_clicks+1;
 // Test-only independent state oracle: receiving a mouse message is not a successful hit.
 if(canvas_mode&&m==WM_APP+95)return canvas_done?2:1;
 if(canvas_mode&&m==WM_APP+96)return canvas_last_x+1;
 if(canvas_mode&&m==WM_APP+97)return canvas_last_y+1;
 if(canvas_mode&&m==WM_APP+98)return canvas_x;
 if(canvas_mode&&m==WM_APP+99)return GetDpiForWindow(w);
 if(canvas_mode&&m==WM_APP+100)return canvas_scroll_received+1000;
 if(canvas_mode&&canvas_type&&m==WM_ACTIVATE&&LOWORD(p)!=WA_INACTIVE){SetFocus(w);return 0;}
 if(canvas_mode&&canvas_type&&m==WM_APP+102)return canvas_typed==L"draft 42"?2:1;
 if(canvas_mode&&canvas_type&&m==WM_APP+103)return canvas_typed.size()+1;
 if(canvas_mode&&canvas_type&&m==WM_CHAR){
    canvas_typed.push_back(wchar_t(p));
    if(canvas_typed.size()==8){++canvas_clicks;canvas_done=canvas_typed==L"draft 42";}
    InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 0;
 }
 if(canvas_mode&&canvas_scroll_expected&&m==WM_MOUSEWHEEL){
    POINT pnt{int(short(LOWORD(l))),int(short(HIWORD(l)))};ScreenToClient(w,&pnt);
    canvas_scroll_received=int(short(HIWORD(p)));++canvas_clicks;
    if(canvas_scroll_received==canvas_scroll_expected&&pnt.x>=canvas_x-12&&pnt.x<canvas_x+200&&pnt.y>=55&&pnt.y<125)canvas_done=true;
    InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 0;
 }
 if(canvas_mode&&m==WM_APP+94){canvas_changed=true;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 1;}
 if(canvas_mode&&canvas_drag&&m==WM_APP+101)return canvas_drag_moves+1;
 if(canvas_mode&&canvas_drag&&m==WM_LBUTTONDOWN){
    int x=int(short(LOWORD(l))),y=int(short(HIWORD(l)));
    canvas_drag_started=x>=canvas_x-12&&x<canvas_x+200&&y>=55&&y<125;return 0;
 }
 if(canvas_mode&&canvas_drag&&m==WM_MOUSEMOVE){if(canvas_drag_started&&(p&MK_LBUTTON))++canvas_drag_moves;return 0;}
 if(canvas_mode&&canvas_drag&&m==WM_CANCELMODE){canvas_drag_started=false;return 0;}
 if(canvas_mode&&m==WM_LBUTTONUP){
    int x=int(short(LOWORD(l))),y=int(short(HIWORD(l)));
    ++canvas_clicks;canvas_last_x=x;canvas_last_y=y;
    if(canvas_drag){if(canvas_drag_started&&canvas_drag_moves>0&&x>=490&&x<690&&y>=55&&y<125)canvas_done=true;canvas_drag_started=false;}
    else if(x>=canvas_x-12&&x<canvas_x+200&&y>=55&&y<125)canvas_done=true;
    InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 0;
 }
 if(reference_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_reference(w,dc);EndPaint(w,&ps);return 0;}
 if(watch_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_watch(w,dc);EndPaint(w,&ps);return 0;}
 if(watch_mode&&m==WM_APP+85){watch_changed=!watch_changed;++watch_updates;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return watch_updates;}
 if(watch_mode&&m==WM_APP+86)return watch_updates+1;
 if(watch_mode&&m==WM_APP+87)return SetWindowDisplayAffinity(w,0x11)?1:0;
 if(state_case&&m==WM_APP+90)return state_clicks+1;
 if(state_case&&m==WM_APP+91){
    // Test-only stale target: create replacement before destroying old HWND.
    auto old=state_target;auto next=new_state_target(w,false);if(!next)return 0;
    state_target=next;DestroyWindow(old);return 1;
 }
 if(state_case&&m==WM_COMMAND&&LOWORD(p)==4301&&HIWORD(p)==BN_CLICKED){
    ++state_clicks;
    if(state_case==2||state_case==3||state_case==4){
        auto old=state_target;auto next=new_state_target(w,state_case!=3);
        if(next){state_target=next;DestroyWindow(old);}
        if(state_case==4)new_state_target(w,true);
    }
    return 0;
 }
 if(grounding_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_grounding(w,dc);EndPaint(w,&ps);return 0;}
 if(grounding_mode&&m==WM_COMMAND&&HIWORD(p)==BN_CLICKED){
    ++grounding_clicks;
    if(grounding_reorder&&LOWORD(p)==4203){
        HWND item=GetDlgItem(w,4203);
        HWND where=GetWindow(item,GW_HWNDPREV)?HWND_TOP:HWND_BOTTOM;
        SetWindowPos(item,where,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
    }
    return 0;
 }
 if(grounding_mode&&m==WM_APP+83)return grounding_clicks+1;
 if(grounding_mode&&m==WM_APP+84)return grounding_x+1;
 if(preview_mode&&m==WM_PRINTCLIENT){paint_preview(w,reinterpret_cast<HDC>(p));return 0;}
 if(preview_mode&&m==WM_PAINT){PAINTSTRUCT ps{};HDC dc=BeginPaint(w,&ps);paint_preview(w,dc);EndPaint(w,&ps);return 0;}
 if(preview_mode&&m==WM_APP+82){preview_changed=!preview_changed;InvalidateRect(w,nullptr,FALSE);UpdateWindow(w);return 1;}
 if(appearance_mode&&appearance_disappear&&m==WM_TIMER&&p==88){
    KillTimer(w,88);if(HWND h=GetDlgItem(w,4100))DestroyWindow(h);return 0;
 }
 if(appearance_mode&&m==WM_COMMAND&&LOWORD(p)==4100&&HIWORD(p)==BN_CLICKED){
    ++appearance_clicks;
    SetWindowTextW(GetDlgItem(w,4102),std::to_wstring(appearance_clicks).c_str());
    if(!GetDlgItem(w,4101))CreateWindowExW(0,L"STATIC",L"Ready",WS_CHILD|WS_VISIBLE|SS_LEFT,20,100,200,30,w,(HMENU)(INT_PTR)4101,GetModuleHandleW(nullptr),nullptr);
    if(appearance_disappear)SetTimer(w,88,appearance_delay,nullptr);
    return 0;
 }
 if(m==WM_APP+81){NotifyWinEvent(EVENT_OBJECT_VALUECHANGE,w,OBJID_CLIENT,CHILDID_SELF);return 1;}
 if(m==WM_DESTROY){PostQuitMessage(0);return 0;}return DefWindowProcW(w,m,p,l);
}
int WINAPI wWinMain(HINSTANCE instance,HINSTANCE,PWSTR cmd,int){
 unsigned seed=std::wcstoul(cmd,nullptr,10);std::mt19937 rng(seed);
 WNDCLASSW c{};c.hInstance=instance;c.lpfnWndProc=proc;c.lpszClassName=L"ODProceduralFixture";c.hbrBackground=(HBRUSH)(COLOR_WINDOW+1);
 if(!RegisterClassW(&c))return 1;
 grounding_mode=std::wstring(cmd).find(L"grounding")!=std::wstring::npos;
 watch_mode=std::wstring(cmd).find(L"visualwatch")!=std::wstring::npos;
 reference_mode=std::wstring(cmd).find(L"visualreference")!=std::wstring::npos;
 canvas_mode=std::wstring(cmd).find(L"visualcanvas")!=std::wstring::npos;
 HWND root=CreateWindowExW((grounding_mode||watch_mode||reference_mode||canvas_mode)?WS_EX_APPWINDOW:0,c.lpszClassName,L"UEP procedural test",(grounding_mode||watch_mode||reference_mode||canvas_mode)?WS_POPUP|WS_CLIPCHILDREN:WS_OVERLAPPEDWINDOW,40,40,(watch_mode||reference_mode)?960:grounding_mode?900:980,(watch_mode||reference_mode)?544:grounding_mode?520:620,nullptr,nullptr,instance,nullptr);
 if(!root)return 2;
 if(canvas_mode){
    auto args=std::wstring(cmd);canvas_x=80+(seed%5)*37;
    canvas_drag=args.find(L"dragmode")!=std::wstring::npos;
    canvas_type=args.find(L"typemode")!=std::wstring::npos;
    if(args.find(L"scrollup")!=std::wstring::npos)canvas_scroll_expected=120;
    if(args.find(L"scrolldown")!=std::wstring::npos)canvas_scroll_expected=-240;
    canvas_wrong=args.find(L"wrongwitness")!=std::wstring::npos;
    canvas_duplicate=args.find(L"duplicatewitness")!=std::wstring::npos;
    canvas_done=args.find(L"alreadydone")!=std::wstring::npos;
    canvas_font=CreateFontW(-38,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,CLEARTYPE_QUALITY,DEFAULT_PITCH,L"Arial");
    if(!canvas_font)return 19;
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
    DeleteObject(canvas_font);return 0;
 }
 if(std::wstring(cmd).find(L"expandcontract")!=std::wstring::npos){
    // A genuine associated label provides the accessibility contract
    // required by observed transitions. No executor-specific test hook.
    auto label=CreateWindowExW(0,L"STATIC",(L"Choice "+std::to_wstring(seed)).c_str(),WS_CHILD|WS_VISIBLE|SS_LEFT,80,65,260,25,root,(HMENU)(INT_PTR)4300,instance,nullptr);
    auto combo=CreateWindowExW(0,L"COMBOBOX",L"",WS_CHILD|WS_VISIBLE|WS_TABSTOP|CBS_DROPDOWNLIST|WS_VSCROLL,80,100,260,160,root,(HMENU)(INT_PTR)4302,instance,nullptr);
    if(!label||!combo)return 18;
    SendMessageW(combo,CB_ADDSTRING,0,(LPARAM)L"Initial");
    SendMessageW(combo,CB_ADDSTRING,0,(LPARAM)L"Alternative");
    SendMessageW(combo,CB_SETCURSEL,0,0);
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
 }
 if(std::wstring(cmd).find(L"statecontract")!=std::wstring::npos){
    auto args=std::wstring(cmd);
    state_case=args.find(L"postduplicate")!=std::wstring::npos?4:args.find(L"wrongstate")!=std::wstring::npos?3:args.find(L"replace")!=std::wstring::npos?2:1;
    state_label=L"State "+std::to_wstring(rng());
    state_target=new_state_target(root,false);if(!state_target)return 16;
    if(args.find(L"preduplicate")!=std::wstring::npos&&!new_state_target(root,false))return 17;
    ShowWindow(root,SW_SHOW);UpdateWindow(root);
    MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}return 0;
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
    grounding_reorder=std::wstring(cmd).find(L"reorder")!=std::wstring::npos;
    grounding_x=80+(seed%5)*37;
    grounding_font=CreateFontW(-36,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Segoe UI");
    if(!grounding_font)return 11;
    HWND a=CreateWindowExW(0,L"BUTTON",L"Apply",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,80,230,220,80,root,(HMENU)(INT_PTR)4201,instance,nullptr);
    HWND b=CreateWindowExW(0,L"BUTTON",L"Cancel",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON,380,230,220,80,root,(HMENU)(INT_PTR)4202,instance,nullptr);
    if(!a||!b)return 12;
    if(std::wstring(cmd).find(L"visualgoal")!=std::wstring::npos){
        HWND check=CreateWindowExW(0,L"BUTTON",L"Enable",WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX,80,330,300,90,root,(HMENU)(INT_PTR)4203,instance,nullptr);
        if(!check)return 12;
        SendMessageW(check,WM_SETFONT,(WPARAM)grounding_font,TRUE);
        if(std::wstring(cmd).find(L"ambiguity")!=std::wstring::npos){
            HWND other=CreateWindowExW(0,L"BUTTON",L"Disable",WS_CHILD|WS_VISIBLE|BS_AUTOCHECKBOX,420,330,300,90,root,(HMENU)(INT_PTR)4204,instance,nullptr);
            if(!other)return 12;
            SendMessageW(other,WM_SETFONT,(WPARAM)grounding_font,TRUE);
        }
    }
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
 if(std::wstring(cmd).find(L"appearance")!=std::wstring::npos){
    appearance_mode=true;appearance_disappear=std::wstring(cmd).find(L"disappear")!=std::wstring::npos;
    if(std::wstring(cmd).find(L"slowtransition")!=std::wstring::npos)appearance_delay=120;
    HWND trigger=CreateWindowExW(0,L"BUTTON",L"Reveal status",WS_CHILD|WS_VISIBLE|BS_PUSHBUTTON|WS_TABSTOP,20,20,200,36,root,(HMENU)(INT_PTR)4100,instance,nullptr);
    HWND counter=CreateWindowExW(0,L"STATIC",L"0",WS_CHILD|WS_VISIBLE|SS_LEFT,20,65,200,30,root,(HMENU)(INT_PTR)4102,instance,nullptr);
    if(!trigger||!counter)return 10;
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
