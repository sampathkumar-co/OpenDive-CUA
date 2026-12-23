// Bring one window to the front, after the user agreed to what needs it there.
#pragma once
#include <windows.h>
// Windows lets only the program that got the last input do this. A person who speaks
// instead of typing gave that input elsewhere, so an empty one, which moves and presses
// nothing, comes first. Nobody's typing is interrupted: with a key down, or one in the
// last moment, the window stays where it is.
inline bool bring_front(HWND window){
    if(GetForegroundWindow()==window)return true;
    SetForegroundWindow(window);
    for(int tries=0;tries<60;++tries){
        if(GetForegroundWindow()==window)return true;
        LASTINPUTINFO last{sizeof(last)};
        bool quiet=GetLastInputInfo(&last)&&GetTickCount()-last.dwTime>=250;
        for(int key=1;quiet&&key<255;++key)quiet=!(GetAsyncKeyState(key)&0x8000);
        if(quiet){
            INPUT nothing{};nothing.type=INPUT_MOUSE;
            if(SendInput(1,&nothing,sizeof(INPUT))==1)SetForegroundWindow(window);
        }
        Sleep(20);
    }
    return GetForegroundWindow()==window;
}
