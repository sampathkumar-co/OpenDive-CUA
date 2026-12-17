"""Read-only independent inspection of the disposable test hosts."""
from oracle import U, CreateObject
from provider_transfer import Path, candidates, OwnedTree, eligible, Session
import time

ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
for k in (0,1,3):
    tree=OwnedTree(str(Path("ProviderProbe.exe").resolve()),["Diagnostic",str(k),"Exact","Other","10","136","forms"])
    try:
        time.sleep(1.5)
        w,=candidates(tree,eligible)
        root=ui.ElementFromHandle(w["handle"])
        items=root.FindAll(U.TreeScope_Descendants,ui.CreatePropertyCondition(U.UIA_NamePropertyId,"Exact"))
        for i in range(items.Length):
            node=items.GetElement(i)
            print("DIAG",k,node.CurrentControlType,node.CurrentName,node.CurrentClassName,node.CurrentAutomationId,node.CurrentNativeWindowHandle)
            for name,fn in [("ID",node.GetRuntimeId),("runtime_property",lambda:node.GetCurrentPropertyValue(U.UIA_RuntimeIdPropertyId)),("pid",lambda:node.GetCurrentPropertyValue(30000)),("expand",lambda:node.GetCurrentPropertyValue(30070)),("selection",lambda:node.GetCurrentPropertyValue(30079)),("legacy",lambda:node.GetCurrentPropertyValue(30091)),("parent",lambda:ui.ControlViewWalker.GetParentElement(node).GetRuntimeId()),("description",lambda:node.CurrentProviderDescription)]:
                try: print("VALUE",name,repr(fn())[:260])
                except Exception as e: print("VALUE",name,repr(e)[:80])
    finally:
        assert tree.close()
