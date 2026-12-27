"""Read-only independent inspection of the disposable test hosts."""
from oracle import U, CreateObject
from provider_transfer import Path, candidates, OwnedTree, eligible, Session
import time
import subprocess
import win32gui as gui
import win32process

ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
for k in (0,1,3):
    tree=OwnedTree(str(Path("ProviderProbe.exe").resolve()),["Diagnostic",str(k),"Exact","Other","10","136","forms"])
    try:
        time.sleep(1.5)
        w,=candidates(tree,eligible)
        root=ui.ElementFromHandle(w["handle"])
        # Independent native enumeration, not executor-selected HWND.
        if k in (0,1):
            handles=[]
            def visit(h,_):
                cls=gui.GetClassName(h).lower()
                if ("systabcontrol32" if k==0 else "listbox") in cls:
                    if tree.owns(win32process.GetWindowThreadProcessId(h)[1]):
                        handles.append(h)
                return True
            gui.EnumChildWindows(w["handle"],visit,None)
            print("MSAA_NATIVE_PARENTS", k, handles, flush=True)
            for h in handles:
                try:
                    r=subprocess.run([str(Path("MsaaProbe.exe").resolve()),str(w["handle"]),str(h),str(w["pid"])],
                                     capture_output=True,text=True,timeout=8)
                    print("MSAA_NATIVE_RESULT",k,r.returncode,r.stdout,r.stderr,flush=True)
                except Exception as err:
                    print("MSAA_NATIVE_ERROR",k,repr(err),flush=True)
        items=root.FindAll(U.TreeScope_Descendants,ui.CreatePropertyCondition(U.UIA_NamePropertyId,"Exact"))
        for i in range(items.Length):
            node=items.GetElement(i)
            print("DIAG",k,node.CurrentControlType,node.CurrentName,node.CurrentClassName,node.CurrentAutomationId,node.CurrentNativeWindowHandle)
            for name,fn in [("ID",node.GetRuntimeId),("runtime_property",lambda:node.GetCurrentPropertyValue(U.UIA_RuntimeIdPropertyId)),("pid",lambda:node.GetCurrentPropertyValue(30000)),("expand",lambda:node.GetCurrentPropertyValue(30070)),("selection",lambda:node.GetCurrentPropertyValue(30079)),("legacy",lambda:node.GetCurrentPropertyValue(30091)),("parent",lambda:ui.ControlViewWalker.GetParentElement(node).GetRuntimeId()),("description",lambda:node.CurrentProviderDescription)]:
                try: print("VALUE",name,repr(fn())[:260])
                except Exception as e: print("VALUE",name,repr(e)[:80])
            try:
                legacy=node.GetCurrentPattern(U.UIA_LegacyIAccessiblePatternId).QueryInterface(U.IUIAutomationLegacyIAccessiblePattern)
                print("MSAA_UIA",k,node.CurrentControlType,"child_id",legacy.CurrentChildId,
                      "role",legacy.CurrentRole,"state",legacy.CurrentState,"name",repr(legacy.CurrentName),
                      "parent_hwnd",ui.ControlViewWalker.GetParentElement(node).CurrentNativeWindowHandle,flush=True)
            except Exception as e:
                print("MSAA_UIA_UNAVAILABLE",k,node.CurrentControlType,repr(e)[:200],flush=True)
    finally:
        assert tree.close()
