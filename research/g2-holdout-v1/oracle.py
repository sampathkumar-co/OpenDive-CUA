"""Separate UIA client. Inputs are a pinned owned root and the frozen selector."""
import json,sys
from comtypes.client import CreateObject,GetModule
GetModule("UIAutomationCore.dll")
from comtypes.gen import UIAutomationClient as U

def read(handle,pid,goal):
    ui=CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
    root=ui.ElementFromHandle(handle)
    assert root.CurrentProcessId==pid
    query=ui.CreatePropertyCondition(U.UIA_ProcessIdPropertyId,pid)
    nodes=root.FindAll(U.TreeScope_Descendants,query)
    assert nodes.Length<=4096
    found=[]
    for i in range(nodes.Length):
        node=nodes.GetElement(i)
        if node.CurrentControlType!=goal["role"] or node.CurrentIsOffscreen or not node.CurrentIsEnabled or node.CurrentIsPassword:continue
        if "name" in goal and node.CurrentName!=goal["name"]:continue
        def pattern(kind):
            if not node.GetCurrentPropertyValue(getattr(U,"UIA_Is"+kind+"PatternAvailablePropertyId")):return None
            raw=node.GetCurrentPattern(getattr(U,"UIA_"+kind+"PatternId"))
            return raw.QueryInterface(getattr(U,"IUIAutomation"+kind+"Pattern"))
        v=pattern("Value")
        s=pattern("SelectionItem")
        e=pattern("ExpandCollapse")
        found.append(dict(name=node.CurrentName,automation_id=node.CurrentAutomationId,
                          value=v.CurrentValue if v else None,selected=bool(s.CurrentIsSelected) if s else None,
                          expanded=["Collapsed","Expanded","PartiallyExpanded","LeafNode"][e.CurrentExpandCollapseState] if e else None))
    assert root.CurrentProcessId==pid and root.CurrentNativeWindowHandle==handle
    return found

if __name__=="__main__":
    print(json.dumps(read(*json.loads(sys.argv[1]))))
