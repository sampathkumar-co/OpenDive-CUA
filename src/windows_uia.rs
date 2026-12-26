//! Native COM adapter, with typed request validation in Rust.
#![cfg(windows)]
use anyhow::{ensure,Result};
use serde_json::{json,Value};
use crate::semantic::{Window,UiaTarget,HostedScope,UiaPageRequest,UiaTransition,UiaWatchRequest,UiaReadPattern};
use crate::windows_edit::{root_check,process,hwnd};
use std::{ffi::c_char,os::windows::io::AsRawHandle};
#[repr(C)]
#[derive(Clone)]
struct Node{hwnd:u64,container:u64,runtime:[i32;32],n:i32,role:i32,flags:i32,name:[u16;257],id:[u16;257],value:[u16;2049],path:[u32;24],path_len:u32,capabilities:u32,range_value:f64,range_min:f64,range_max:f64,scroll_h:f64,scroll_v:f64,expand_state:f64,toggle_state:f64,selected_state:f64}
#[repr(C)]
#[derive(Default)]
struct WatchResult{seen:u32,root_events:u32,other_events:u32,structure:u32,state:u32,overflow:u32}
#[repr(C)]
struct ReadResult{dimensions:[i32;4],truncated:u32,route:u32,text:[u16;2049]}
#[repr(C)]
#[derive(Default)]
struct PreviewResult{x:i32,y:i32,source_width:i32,source_height:i32,width:u32,height:u32}
extern "C"{
    fn od_window_preview(root:usize,pid:u32,edge:u32,rgb:*mut u8,capacity:u32,out:*mut PreviewResult)->*const c_char;
    fn od_uia_visual_bounds(root:usize,pid:u32,target:*const Node,bounds:*mut i32)->*const c_char;
    fn od_uia_hit(root:usize,pid:u32,target:*const Node,x:i32,y:i32,label:*mut i32)->*const c_char;
    fn od_uia_grid_cell(root:usize,pid:u32,target:*const Node,row:i32,col:i32,reveal:i32,out:*mut Node)->*const c_char;
    fn od_uia_read_pattern(root:usize,pid:u32,target:*const Node,op:i32,out:*mut ReadResult)->*const c_char;
    fn od_uia_watch(root:usize,pid:u32,duration:u32,out:*mut WatchResult)->*const c_char;
    fn od_uia_transition(root:usize,pid:u32,target:*const Node,op:i32,expected:f64,value:f64,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64,post_target:*mut Node)->*const c_char;
    fn od_uia_observed_transition(root:usize,pid:u32,target:*const Node,op:i32,expected:f64,value:f64,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64)->*const c_char;
    fn od_uia_page(root:usize,pid:u32,path:*const u32,length:u32,parent_id:*const i32,parent_n:u32,offset:u32,limit:u32,out:*mut Node,count:*mut u32,next_offset:*mut u32,skipped:*mut u32,identity_skipped:*mut u32,parent_out:*mut Node,cached_mode:u32,exact_ids:*const *const u16,id_count:u32,exact_name:*const u16)->*const c_char;
    fn od_uia_observe(root:usize,pid:u32,role:i32,label:*const u16,out:*mut Node,cap:u32,count:*mut u32,missing:*mut u32)->*const c_char;
    fn od_uia_press(root:usize,pid:u32,target:*const Node,how:i32,dispatch:*mut u64,prepare:*mut u64)->*const c_char;
    fn od_uia_survey(root:usize,pid:u32,out:*mut Node,cap:u32,count:*mut u32,omitted:*mut u32)->*const c_char;
    fn od_uia_choice(root:usize,pid:u32,target:*const Node,wanted:*const u16,names:*mut u16,cap:u32,length:*mut u32)->*const c_char;
    fn od_uia_text(root:usize,pid:u32,target:*const Node,out:*mut u16,cap:u32,length:*mut u32,complete:*mut i32)->*const c_char;
    fn od_uia_write(root:usize,pid:u32,target:*const Node,expected:*const u16,expected_n:u32,value:*const u16,value_n:u32)->*const c_char;
    fn od_uia_invoke_appear(root:usize,pid:u32,target:*const Node,id:*const u16,expected:*const u16,disappear:i32,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64)->*const c_char;
    fn od_uia_change(root:usize,pid:u32,target:*const Node,op:i32,expected:*const u16,value:*const u16,postcondition:*const u16,witness:*const Node,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64,post_target:*mut Node,edit_route:*mut i32)->*const c_char;
}
#[link(name="kernel32")]extern "system"{fn WaitForSingleObject(h:*mut std::ffi::c_void,ms:u32)->u32;}
fn empty()->Node{Node{hwnd:0,container:0,runtime:[0;32],n:0,role:0,flags:0,name:[0;257],id:[0;257],value:[0;2049],path:[0;24],path_len:0,capabilities:0,range_value:0.0,range_min:0.0,range_max:0.0,scroll_h:0.0,scroll_v:0.0,expand_state:0.0,toggle_state:0.0,selected_state:0.0}}
fn text(v:&[u16])->Result<String>{let end=v.iter().position(|x|*x==0).ok_or_else(||anyhow::anyhow!("UIA unterminated text"))?;Ok(String::from_utf16(&v[..end])?)}
fn target_node(t:&UiaTarget)->Result<Node>{t.validate()?;let mut n=empty();n.hwnd=t.native_handle.unwrap_or(0);n.container=t.selection_container_handle.unwrap_or(0);n.n=t.runtime.len() as i32;n.runtime[..t.runtime.len()].copy_from_slice(&t.runtime);n.role=t.role;if let Some(path)=&t.tree_path{n.path_len=path.len() as u32;n.path[..path.len()].copy_from_slice(path);}for (i,x) in t.name.encode_utf16().enumerate(){n.name[i]=x;}for(i,x)in t.automation_id.encode_utf16().enumerate(){n.id[i]=x;}Ok(n)}
fn check(p:*const c_char)->Result<()>{if !p.is_null(){let m=unsafe{std::ffi::CStr::from_ptr(p)}.to_string_lossy();anyhow::bail!("{}",m);}Ok(())}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
fn scope_check(root:&Window,hosted:Option<&HostedScope>)->Result<()>{if let Some(s)=hosted{ensure!(&s.child==root,"hosted root mismatch");crate::windows_hosted::verify(s)}else{root_check(root)}}
pub fn observe(root:&Window)->Result<Value>{observe_scoped(root,None,0,None)}
pub fn observe_hosted(scope:&HostedScope)->Result<Value>{observe_scoped(&scope.child,Some(scope),0,None)}
pub fn observe_role(root:&Window,role:i32)->Result<Value>{
    ensure!(role>0,"role required");
    observe_scoped(root,None,role,None)
}
pub fn observe_named(root:&Window,role:i32,label:&str)->Result<Value>{
    ensure!(role>0&&!label.is_empty(),"role and label required");
    observe_scoped(root,None,role,Some(label))
}
#[derive(Debug)]
struct MissingRuntime;
impl std::fmt::Display for MissingRuntime {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        f.write_str("UIA observation failed or incomplete: empty or unavailable UIA runtime ID")
    }
}
impl std::error::Error for MissingRuntime {}
fn may_use_legacy(role:i32,err:&anyhow::Error)->bool{
    matches!(role,50007|50019)&&err.is::<MissingRuntime>()
}
#[test]
fn only_typed_missing_identity_negotiates(){
    let missing=anyhow::Error::new(MissingRuntime);
    assert!(may_use_legacy(50007,&missing)&&may_use_legacy(50019,&missing));
    assert!(!may_use_legacy(50013,&missing));
    for message in [missing.to_string(),"UIA runtime ID exceeds 32".into(),"stale".into()]{
        assert!(!may_use_legacy(50019,&anyhow::anyhow!(message)));
    }
}
fn observe_scoped(root:&Window,hosted:Option<&HostedScope>,role:i32,label:Option<&str>)->Result<Value>{
    let filter=label.map(wide);
    scope_check(root,hosted)?;let(p,created)=process(root.pid)?;let mut nodes=vec![empty();192];let mut count=0;
    let mut missing=0;
    let error=unsafe{od_uia_observe(hwnd(root.handle)? as usize,root.pid,role,filter.as_ref().map_or(std::ptr::null(),|s|s.as_ptr()),nodes.as_mut_ptr(),192,&mut count,&mut missing)};
    if missing==1&&!error.is_null(){return Err(MissingRuntime.into());}
    check(error)?;
    ensure!(count<=192,"UIA node count");let mut out=Vec::new();
    for n in &nodes[..count as usize]{
        ensure!((1..=32).contains(&n.n),"UIA runtime ID length");
        let t=UiaTarget{tree_path:None,hosted:hosted.cloned(),native_handle:if n.hwnd==0{None}else{Some(n.hwnd)},selection_container_handle:if n.container==0{None}else{Some(n.container)},root:root.clone(),process_created:created,runtime:n.runtime[..n.n as usize].to_vec(),role:n.role,name:text(&n.name)?,automation_id:text(&n.id)?};
        t.validate()?;
        if let Some(name)=label{ensure!(t.name==name&&t.role==role,"selector changed during observation");}
        out.push(json!({"label":t.name,"runtime_source":if n.flags&0x40000000!=0{"property"}else{"direct"},
            "expanded":if n.flags&64!=0{Some(n.value[0]==49)}else{None},
            "content":if n.flags&128!=0{None}else if n.flags&10!=0{Some(text(&n.value)?)}else{Some(t.name.clone())},
            "content_kind":if n.flags&128!=0{"omitted"}else if n.flags&10!=0{"value"}else{"label"},
            "selected":if n.flags&32!=0{Some(n.value[0]==49)}else{None},"target":t,"value":if n.flags&110!=0{Some(text(&n.value)?)}else{None},"set_value":n.flags&2!=0,"toggle":n.flags&4!=0,"invoke":n.flags&16!=0,"select":n.flags&32!=0,"expand":n.flags&64!=0}));
    }
    scope_check(root,hosted)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"UIA target exited");
    Ok(json!({"verified":true,"adapter":"native_uia","process_created":created,"controls":out}))
}
pub fn change(t:&UiaTarget,op:i32,expected:&str,value:&str,witness:Option<&UiaTarget>)->Result<Value>{
    change_verified(t,op,expected,value,value,witness)
}
pub fn change_verified(t:&UiaTarget,op:i32,expected:&str,value:&str,postcondition:&str,witness:Option<&UiaTarget>)->Result<Value>{
    crate::semantic::validate_uia_change(expected,postcondition)?;ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"invalid input");let n=target_node(t)?;
    scope_check(&t.root,t.hosted.as_ref())?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale UIA process");
    let witness=witness.map(|w|{ensure!(w.root==t.root&&w.hosted==t.hosted&&w.process_created==created&&w.runtime!=t.runtime,"invalid UIA witness");target_node(w)}).transpose()?;
    let old=wide(expected);let new=wide(value);let after=wide(postcondition);let mut dispatch=0;let mut prepare=0;let mut verify=0;let mut post_target=empty();
    let mut edit_route=0;
    check(unsafe{od_uia_change(hwnd(t.root.handle)? as usize,t.root.pid,&n,op,old.as_ptr(),new.as_ptr(),after.as_ptr(),witness.as_ref().map_or(std::ptr::null(),|w|w as *const Node),&mut dispatch,&mut prepare,&mut verify,&mut post_target,&mut edit_route)})?;
    // The change is made. Only another window, not another title, makes it doubtful.
    let hosted=t.hosted.as_ref().map(crate::windows_hosted::same).transpose()?;
    let root=match &hosted{Some(scope)=>scope.child.clone(),None=>crate::windows_discovery::same_root(&t.root)?};
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"UIA target exited; outcome uncertain");
    let mut result=json!({"verified":true,"adapter":"native_uia","dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify,"value":postcondition});
    if edit_route==2{result["dispatch_route"]=json!("win32_auto_button");}
    if op==1{result["dispatch_route"]=json!(if edit_route==1{"win32_edit"}else{"uia_value"});}
    if op==5||op==6||(op!=3&&t.tree_path.is_some()){
        let next=UiaTarget{root,hosted,..post_selector(t,&post_target)?};
        result["post_target"]=serde_json::to_value(next)?;
    }
    Ok(result)
}

/// One look at a window for Live: what can be used, its state and its place.
pub fn survey(root:&Window,hosted:Option<&HostedScope>)->Result<Value>{
    scope_check(root,hosted)?;let(p,created)=process(root.pid)?;
    let mut nodes=vec![empty();400];let(mut count,mut omitted)=(0,0);
    check(unsafe{od_uia_survey(hwnd(root.handle)? as usize,root.pid,nodes.as_mut_ptr(),400,&mut count,&mut omitted)})?;
    ensure!(count<=400,"survey count");let mut out=Vec::new();
    for n in &nodes[..count as usize]{
        ensure!((1..=32).contains(&n.n)&&(1..24).contains(&n.path_len),"survey identity");
        let target=UiaTarget{tree_path:Some(n.path[..n.path_len as usize].to_vec()),hosted:hosted.cloned(),native_handle:(n.hwnd!=0).then_some(n.hwnd),selection_container_handle:None,
            root:root.clone(),process_created:created,runtime:n.runtime[..n.n as usize].to_vec(),role:n.role,name:text(&n.name)?,automation_id:text(&n.id)?};
        target.validate()?;
        out.push(json!({"target":target,"text":if n.flags&128!=0||n.flags&14==0||n.flags&4!=0{None}else{Some(text(&n.value)?)},"unread":n.flags&128!=0,"twin":n.capabilities&2!=0,"focused":n.capabilities&16!=0,"writable":n.flags&2!=0,"readable":n.flags&10!=0,
            "toggle":(n.flags&4!=0).then(||n.value[0]==49),"selected":(n.flags&32!=0).then(||n.value[0]==49),"invoke":n.flags&16!=0,
            "open":(n.capabilities&8!=0).then(||n.expand_state!=0.0),"scroll":(n.capabilities&4!=0).then_some(n.scroll_v)}));
    }
    scope_check(root,hosted)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"survey process exited");
    Ok(json!({"verified":true,"adapter":"native_uia_survey","process_created":created,"omitted":omitted,"controls":out}))
}
fn on_target(t:&UiaTarget,run:impl FnOnce(usize,u32,&Node)->*const c_char)->Result<()>{
    scope_check(&t.root,t.hosted.as_ref())?;let(_pin,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale UIA process");
    let n=target_node(t)?;check(run(hwnd(t.root.handle)? as usize,t.root.pid,&n))
}
/// Read the choices of a drop-down, or take one and confirm it.
pub fn choose(t:&UiaTarget,wanted:Option<&str>)->Result<Value>{
    let wanted=wanted.map(wide);let mut names=vec![0u16;32768];let mut length=0;
    on_target(t,|root,pid,n|unsafe{od_uia_choice(root,pid,n,wanted.as_ref().map_or(std::ptr::null(),|v|v.as_ptr()),names.as_mut_ptr(),names.len() as u32,&mut length)})?;
    let names=String::from_utf16(&names[..length as usize])?;
    Ok(json!({"verified":true,"adapter":"native_uia_choice","choices":names.lines().collect::<Vec<_>>()}))
}
pub fn read_text(t:&UiaTarget)->Result<Value>{
    let mut out=vec![0u16;crate::semantic::LONG_TEXT];let(mut length,mut complete)=(0,0);
    on_target(t,|root,pid,n|unsafe{od_uia_text(root,pid,n,out.as_mut_ptr(),out.len() as u32,&mut length,&mut complete)})?;
    Ok(json!({"verified":true,"adapter":"native_uia_text","text":String::from_utf16(&out[..length as usize])?,"complete":complete!=0}))
}
pub fn write_text(t:&UiaTarget,expected:&str,value:&str)->Result<Value>{
    crate::semantic::validate_long_text(expected,value)?;
    let(old,new):(Vec<u16>,Vec<u16>)=(expected.encode_utf16().collect(),value.encode_utf16().collect());
    on_target(t,|root,pid,n|unsafe{od_uia_write(root,pid,n,old.as_ptr(),old.len() as u32,new.as_ptr(),new.len() as u32)})?;
    Ok(json!({"verified":true,"adapter":"native_uia_text"}))
}

/// Activate one exact control. A verified reply means it was dispatched once;
/// what it did is for the caller to observe.
pub fn press(t:&UiaTarget,how:crate::semantic::UiaPress)->Result<Value>{
    how.validate(t)?;
    scope_check(&t.root,t.hosted.as_ref())?;let(_pin,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale UIA process");
    let n=target_node(t)?;let(mut dispatch,mut prepare)=(0,0);
    check(unsafe{od_uia_press(hwnd(t.root.handle)? as usize,t.root.pid,&n,how as i32,&mut dispatch,&mut prepare)})?;
    Ok(json!({"verified":true,"adapter":"native_uia","dispatch_us":dispatch,"prepare_us":prepare,"outcome_observed":false}))
}
pub fn invoke_appear(t:&UiaTarget,id:&str,expected:&str)->Result<Value>{invoke_with_witness(t,id,expected,false)}
pub fn invoke_disappear(t:&UiaTarget,id:&str,expected:&str)->Result<Value>{invoke_with_witness(t,id,expected,true)}
fn invoke_with_witness(t:&UiaTarget,id:&str,expected:&str,disappear:bool)->Result<Value>{
    t.validate()?;crate::semantic::validate_appearance(t,id,expected)?;
    if disappear{crate::semantic::validate_disappearance(t,id,expected)?;}
    scope_check(&t.root,t.hosted.as_ref())?;
    let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale UIA process");
    let n=target_node(t)?;let id=wide(id);let label=wide(expected);
    let(mut dispatch,mut prepare,mut verify)=(0,0,0);
    check(unsafe{od_uia_invoke_appear(hwnd(t.root.handle)? as usize,t.root.pid,&n,id.as_ptr(),label.as_ptr(),i32::from(disappear),&mut dispatch,&mut prepare,&mut verify)})?;
    scope_check(&t.root,t.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"UIA target exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"native_uia","dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify,"value":expected,"target_disappearance_verified":disappear}))
}

pub fn page(req:&UiaPageRequest)->Result<Value>{page_mode(req,false,false,&[],None)}
pub fn cached_page(req:&UiaPageRequest)->Result<Value>{page_mode(req,true,false,&[],None)}
fn page_mode(req:&UiaPageRequest,cached:bool,children:bool,exact_ids:&[&str],exact_name:Option<&str>)->Result<Value>{
    ensure!(exact_ids.len()<=4,"exact ID filter budget");
    let filters:Vec<_>=exact_ids.iter().map(|s|wide(s)).collect();let pointers:Vec<_>=filters.iter().map(|s|s.as_ptr()).collect();let name_filter=exact_name.map(wide);
    let start=std::time::Instant::now();
    req.validate()?;let root=&req.window;scope_check(root,req.hosted.as_ref())?;
    let(p,created)=process(root.pid)?;ensure!(created==req.process_created,"stale page process");
    let mut nodes=vec![empty();req.limit as usize];let mut parent=empty();let(mut count,mut next,mut skipped,mut identity_skipped)=(0,0,0,0);
    check(unsafe{od_uia_page(hwnd(root.handle)? as usize,root.pid,req.path.as_ptr(),req.path.len() as u32,req.parent_runtime.as_ptr(),req.parent_runtime.len() as u32,req.offset,req.limit as u32,nodes.as_mut_ptr(),&mut count,&mut next,&mut skipped,&mut identity_skipped,&mut parent,(cached as u32)|((children as u32)<<1),pointers.as_ptr(),pointers.len() as u32,name_filter.as_ref().map_or(std::ptr::null(),|v|v.as_ptr()))})?;
    ensure!(count<=req.limit as u32&&count+skipped<=req.limit as u32&&identity_skipped<=skipped&&(1..=32).contains(&parent.n),"invalid native page reply");
    let mut out=Vec::new();
    for n in &nodes[..count as usize]{
        ensure!((1..=32).contains(&n.n)&&n.path_len as usize==req.path.len()+1,"invalid native node");
        let path=n.path[..n.path_len as usize].to_vec();crate::semantic::validate_tree_path(&path)?;
        ensure!(path.starts_with(&req.path)&&path.last().is_some_and(|i|*i>=req.offset&&*i<req.offset+req.limit as u32),"native page path mismatch");
        let mut target=None;
        if n.flags&1!=0{
            let t=UiaTarget{tree_path:Some(path.clone()),hosted:req.hosted.clone(),native_handle:if n.hwnd==0{None}else{Some(n.hwnd)},selection_container_handle:if n.container==0{None}else{Some(n.container)},root:root.clone(),process_created:created,runtime:n.runtime[..n.n as usize].to_vec(),role:n.role,name:text(&n.name)?,automation_id:text(&n.id)?};
            t.validate()?;target=Some(t);
        }
        out.push(json!({"patterns":json!({"range_value":if n.capabilities&1!=0{Some(json!({"value":n.range_value,"min":n.range_min,"max":n.range_max}))}else{None},"horizontal_scroll":if n.capabilities&2!=0{Some(n.scroll_h)}else{None},"vertical_scroll":if n.capabilities&4!=0{Some(n.scroll_v)}else{None},"expand_collapse":if n.capabilities&8!=0{Some(n.expand_state!=0.0)}else{None},"toggle":if n.capabilities&16!=0{Some(n.toggle_state!=0.0)}else{None},"select_item":if n.capabilities&32!=0{Some(n.selected_state!=0.0)}else{None},"text_available":n.capabilities&256!=0,"grid_available":n.capabilities&512!=0,"grid_item_available":n.capabilities&1024!=0,"table_available":n.capabilities&2048!=0,"scroll_item_available":n.capabilities&4096!=0,"item_container_available":n.capabilities&8192!=0,"virtualized_item_available":n.capabilities&16384!=0,"legacy_accessible_available":n.capabilities&32768!=0,"native_text_available":n.capabilities&65536!=0,"native_report_available":n.capabilities&131072!=0}),"value_omitted":n.flags&128!=0,"label_omitted":n.flags&256!=0,"has_children":if children{Some(n.flags&1024!=0)}else{None},"metadata_only":n.flags&2048!=0,"path":path,"runtime":&n.runtime[..n.n as usize],"role":n.role,"name":text(&n.name)?,"automation_id":text(&n.id)?,"target":target,"value":if n.flags&110!=0{Some(text(&n.value)?)}else{None},"set_value":n.flags&2!=0,"toggle":n.flags&4!=0,"invoke":n.flags&16!=0,"select":n.flags&32!=0,"expand":n.flags&64!=0}));
    }
    scope_check(root,req.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"page target exited");
    Ok(json!({"verified":true,"adapter":"native_uia_page","discovery_mode":if cached{"bounded_capability_cache"}else{"live"},"observation_us":start.elapsed().as_micros(),"nodes":out,"parent_runtime":&parent.runtime[..parent.n as usize],"parent_name":text(&parent.name)?,"parent_name_omitted":parent.flags&256!=0,"next_offset":if next<crate::semantic::UIA_MAX_SIBLINGS{Some(next)}else{None},"siblings_complete":next==u32::MAX,"budget_exhausted":next==crate::semantic::UIA_MAX_SIBLINGS,"skipped":skipped,"identity_skipped":identity_skipped,"whole_tree_complete":false}))
}

fn post_selector(t:&UiaTarget,post:&Node)->Result<UiaTarget>{
    let mut next=t.clone();next.name=text(&post.name)?;
    if let Some(old)=&t.tree_path{
        let len=post.path_len as usize;
        // Native verification pins the entire COM ancestry; only its
        // sibling indices may move. A returned path is evidence, never
        // an approval to act again. Depth and original identity stay fixed.
        ensure!(len>0&&len==old.len()&&len<=post.path.len(),"post selector ancestry depth changed");
        ensure!(post.n as usize==t.runtime.len()&&post.n>0&&post.n as usize<=post.runtime.len()&&post.runtime[..post.n as usize]==t.runtime[..]&&post.role==t.role&&text(&post.id)?==t.automation_id,"post selector identity changed");
        next.tree_path=Some(post.path[..len].to_vec());
    }
    next.validate()?;Ok(next)
}
pub fn transition(t:&UiaTarget,change:&UiaTransition)->Result<Value>{
    change.validate(t)?;scope_check(&t.root,t.hosted.as_ref())?;
    let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale generic target process");
    let n=target_node(t)?;let(op,expected,value)=change.native();
    let(mut dispatch,mut prepare,mut verify)=(0,0,0);let mut post=empty();
    check(unsafe{od_uia_transition(hwnd(t.root.handle)? as usize,t.root.pid,&n,op,expected,value,&mut dispatch,&mut prepare,&mut verify,&mut post)})?;
    scope_check(&t.root,t.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"generic target exited; outcome uncertain");
    let next=post_selector(t,&post)?;
    let route=if post.flags&0x20000000!=0{"win32_auto_button"}else if post.flags&0x10000000!=0{"win32_combo"}else{"uia_pattern"};
    Ok(json!({"verified":true,"adapter":"native_uia_transition","dispatch_route":route,"dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify,"value":value,"post_target":next}))
}

pub fn observed_transition(t:&UiaTarget,change:&UiaTransition)->Result<Value>{
    change.validate_observed(t)?;scope_check(&t.root,None)?;
    let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale observed transition process");
    let n=target_node(t)?;let(op,expected,value)=change.native();
    let(mut dispatch,mut prepare,mut verify)=(0,0,0);
    check(unsafe{od_uia_observed_transition(hwnd(t.root.handle)? as usize,t.root.pid,&n,op,expected,value,&mut dispatch,&mut prepare,&mut verify)})?;
    scope_check(&t.root,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"observed transition process exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"native_uia_observed_transition","dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify,"value":value,"scope_state_verified":true,"predicate_policy":"unique_fresh_or_native_equivalent_retained_identity","same_element_after_dispatch_proven":false,"post_target_returned":false,"additional_action_authorized":false}))
}
pub fn watch(req:&UiaWatchRequest)->Result<Value>{
    req.validate()?;scope_check(&req.window,req.hosted.as_ref())?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale watch process");
    let mut r=WatchResult::default();
    check(unsafe{od_uia_watch(hwnd(req.window.handle)? as usize,req.window.pid,req.duration_ms as u32,&mut r)})?;
    scope_check(&req.window,req.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"watch target exited");
    ensure!(r.seen<=4096&&r.root_events+r.other_events==r.seen&&r.structure+r.state==r.seen,"invalid event count");
    Ok(json!({"verified":true,"adapter":"win32_event_watch","seen":r.seen,"root_events":r.root_events,"other_or_unknown":r.other_events,"structure_events":r.structure,"state_events":r.state,"overflow":r.overflow!=0,"invalidate":r.seen>0||r.overflow!=0,"absence_proves_unchanged":false,"authorization":"observation_only"}))
}

pub fn read_pattern(t:&UiaTarget,kind:UiaReadPattern)->Result<Value>{
    t.validate()?;ensure!(t.tree_path.is_some(),"pattern read requires discovered path");
    scope_check(&t.root,t.hosted.as_ref())?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale pattern read process");
    let n=target_node(t)?;let mut out=ReadResult{dimensions:[0;4],truncated:0,route:0,text:[0;2049]};
    check(unsafe{od_uia_read_pattern(hwnd(t.root.handle)? as usize,t.root.pid,&n,kind.native(),&mut out)})?;
    scope_check(&t.root,t.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"pattern read target exited");
    let route=match out.route{1=>"uia_pattern",2=>"win32_edit_read",3=>"win32_report_layout",_=>anyhow::bail!("invalid read route")};
    let state=match kind{
        UiaReadPattern::Text=>json!({"text":text(&out.text)?,"truncated":out.truncated!=0}),
        UiaReadPattern::Grid=>json!({"rows":out.dimensions[0],"columns":out.dimensions[1]}),
        UiaReadPattern::GridItem=>json!({"row":out.dimensions[0],"column":out.dimensions[1],"row_span":out.dimensions[2],"column_span":out.dimensions[3]}),
        UiaReadPattern::Table=>json!({"rows":out.dimensions[0],"columns":out.dimensions[1],"row_or_column_major":if out.route==1{Some(out.dimensions[2])}else{None},"native_report_row_layout":out.route==3}),
    };Ok(json!({"verified":true,"adapter":"native_uia_pattern_read","route":route,"provider_pattern":out.route==1,"pattern":kind,"state":state,"authorization":"observation_only"}))
}

pub fn grid_cell(t:&UiaTarget,row:u32,column:u32,reveal:bool)->Result<Value>{
    crate::semantic::validate_grid_query(t,row,column)?;
    scope_check(&t.root,t.hosted.as_ref())?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale grid process");
    let target=target_node(t)?;let mut out=empty();
    check(unsafe{od_uia_grid_cell(hwnd(t.root.handle)? as usize,t.root.pid,&target,row as i32,column as i32,reveal as i32,&mut out)})?;
    scope_check(&t.root,t.hosted.as_ref())?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"grid process exited");
    ensure!((1..=32).contains(&out.n),"grid cell runtime identity");
    Ok(json!({"verified":true,"adapter":"native_uia_grid_cell","authorization":if reveal{"reveal_and_read"}else{"observation_only"},"viewport_change_allowed":reveal,"row":row,"column":column,"cell_identity":"logical_grid_coordinate","provider_identity_stable":out.flags&512!=0,"cell":{"runtime":if out.flags&512!=0{Some(&out.runtime[..out.n as usize])}else{None},"role":out.role,"name":text(&out.name)?,"automation_id":text(&out.id)?,"value":if out.flags&8!=0{Some(text(&out.value)?)}else{None},"value_omitted":out.flags&128!=0},"executable_target":false}))
}

pub fn visual_bounds(t:&UiaTarget)->Result<Value>{
    crate::semantic::validate_hit(t,0,0)?;
    scope_check(&t.root,None)?;
    let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale visual bounds process");
    let n=target_node(t)?;let mut bounds=[0i32;4];
    check(unsafe{od_uia_visual_bounds(hwnd(t.root.handle)? as usize,t.root.pid,&n,bounds.as_mut_ptr())})?;
    scope_check(&t.root,None)?;
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual bounds process exited");
    Ok(json!({"verified":true,"authorization":"observation_only","physical_pixels":true,
        "input_dispatched":false,"bounds":bounds}))
}

pub fn hit(t:&UiaTarget,x:i32,y:i32)->Result<Value>{
    checked_hit(t,x,y,None)
}
fn checked_hit(t:&UiaTarget,x:i32,y:i32,label:Option<&mut i32>)->Result<Value>{
    crate::semantic::validate_hit(t,x,y)?;
    scope_check(&t.root,None)?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale hit process");
    let n=target_node(t)?;let start=std::time::Instant::now();
    check(unsafe{od_uia_hit(hwnd(t.root.handle)? as usize,t.root.pid,&n,x,y,label.map_or(std::ptr::null_mut(),|v|v))})?;
    scope_check(&t.root,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"hit process exited");
    Ok(json!({"verified":true,"adapter":"native_uia_hit","authorization":"observation_only","point":{"x":x,"y":y},"physical_pixels":true,"input_dispatched":false,"observation_us":start.elapsed().as_micros()}))
}

fn preview_frame(req:&crate::semantic::WindowPreviewRequest)->Result<(PreviewResult,Vec<u8>,u128)>{
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale preview process");
    let mut out=PreviewResult::default();let edge=req.max_edge as u32;let mut rgb=vec![0u8;(edge*edge*3) as usize];
    let start=std::time::Instant::now();
    check(unsafe{od_window_preview(hwnd(req.window.handle)? as usize,req.window.pid,edge,rgb.as_mut_ptr(),rgb.len() as u32,&mut out)})?;
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"preview process exited");
    ensure!(out.width>0&&out.height>0&&out.width<=edge&&out.height<=edge&&out.source_width>0&&out.source_height>0,"invalid preview dimensions");
    rgb.truncate((out.width*out.height*3) as usize);
    Ok((out,rgb,start.elapsed().as_micros()))
}
pub fn preview(req:&crate::semantic::WindowPreviewRequest)->Result<Value>{
    use sha2::{Digest,Sha256};
    let start=std::time::Instant::now();
    let (out,rgb,_)=preview_frame(req)?;
    let digest=format!("{:x}",Sha256::digest(&rgb));
    const HEX:&[u8;16]=b"0123456789abcdef";
    let mut encoded=String::with_capacity(rgb.len()*2);
    for b in rgb{encoded.push(HEX[(b>>4) as usize] as char);encoded.push(HEX[(b&15) as usize] as char);}
    Ok(json!({"verified":true,"adapter":"win32_window_renderer_preview","authorization":"observation_only","capture_scope":"approved_client_window_only","render_complete_unproven":true,"format":"rgb24_hex","width":out.width,"height":out.height,"source":{"x":out.x,"y":out.y,"width":out.source_width,"height":out.source_height},"sha256":digest,"pixels":encoded,"observation_us":start.elapsed().as_micros(),"input_dispatched":false}))
}

// The baseline belongs to this supervised worker only. Never serialize it,
// log pixel data, persist it, or reuse it for a different window/geometry.
struct VisualBaseline{
    request:crate::semantic::WindowPreviewRequest,
    geometry:[i64;6],pixels:Vec<u8>,sampled:std::time::Instant,
}
thread_local!{static VISUAL_BASE:std::cell::RefCell<Option<VisualBaseline>>=const{std::cell::RefCell::new(None)};}
pub fn visual_delta(req:&crate::semantic::WindowPreviewRequest)->Result<Value>{
    // A failed capture invalidates the prior baseline.
    let old=VISUAL_BASE.with(|s|s.borrow_mut().take());
    let(out,pixels,capture_us)=preview_frame(req)?;
    let geometry=[out.x as i64,out.y as i64,out.source_width as i64,out.source_height as i64,out.width as i64,out.height as i64];
    let begin=std::time::Instant::now();
    let regions=match old.as_ref(){
        Some(b) if b.request==*req&&b.geometry==geometry&&b.sampled.elapsed()<=std::time::Duration::from_secs(10)=>{
            Some(crate::visual_delta::changed_tiles(out.width as usize,out.height as usize,&b.pixels,&pixels)?)
        }
        _=>None,
    };
    let delta_us=begin.elapsed().as_micros();
    VISUAL_BASE.with(|s|*s.borrow_mut()=Some(VisualBaseline{request:req.clone(),geometry,pixels,sampled:std::time::Instant::now()}));
    Ok(json!({"verified":true,"adapter":"win32_preview_delta","authorization":"observation_only",
        "baseline_reset":regions.is_none(),"changed_regions":regions,
        "coordinate_space":"preview_pixels","width":out.width,"height":out.height,
        "source":{"x":out.x,"y":out.y,"width":out.source_width,"height":out.source_height},
        "capture_us":capture_us,"changed_region_us":delta_us,"input_dispatched":false,
        "render_complete_unproven":true,"transient_changes_between_samples_unobserved":true,
        "qualification":false}))
}

// Optional local WGC/OCR adapter. Observation only: a visual match is
// never executable, and a native hit must pass the existing live verifier.
#[cfg(not(feature="visual-ocr"))]
pub fn visual_ground(_:&crate::visual_grounding::VisualGroundRequest)->Result<Value>{
    anyhow::bail!("local visual OCR feature unavailable")
}
#[cfg(feature="visual-ocr")]
pub fn visual_ground(req:&crate::visual_grounding::VisualGroundRequest)->Result<Value>{
    visual_ground_impl(req,req.region.is_none()&&req.native_target.is_none())
}
#[cfg(feature="visual-ocr")]
fn visual_ground_impl(req:&crate::visual_grounding::VisualGroundRequest,bind_frame:bool)->Result<Value>{
    let mut result=visual_ground_many(std::slice::from_ref(req),bind_frame)?;
    Ok(result.pop().expect("single OCR request has one result"))
}

#[cfg(not(feature="visual-ocr"))]
pub fn visual_ground_batch(_:&[crate::visual_grounding::VisualGroundRequest])->Result<Value>{
    anyhow::bail!("local visual OCR feature unavailable")
}

#[cfg(feature="visual-ocr")]
pub fn visual_ground_batch(requests:&[crate::visual_grounding::VisualGroundRequest])->Result<Value>{
    crate::visual_grounding::validate_ground_batch(requests)?;
    let results=visual_ground_many(requests,true)?;
    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,
        "capture_count":1,"results":results}))
}

#[cfg(feature="visual-ocr")]
fn visual_ground_many(requests:&[crate::visual_grounding::VisualGroundRequest],bind_frame:bool)->Result<Vec<Value>>{
    let req=&requests[0];
    use anyhow::Context;
    use sha2::{Digest,Sha256};
    use crate::visual_grounding::{Line,Word,RegionInput};
    #[repr(C)]
    #[derive(Clone)]
    struct RawWord{line:u32,x:u32,y:u32,w:u32,h:u32,text:[u16;257]}
    #[repr(C)]
    #[derive(Default)]
    struct Info{x:i32,y:i32,w:u32,h:u32,count:u32,capture_us:u64,ocr_us:u64,graphics_reused:u32,ocr_reused:u32,crop_x:u32,crop_y:u32,crop_w:u32,crop_h:u32,text_angle:f64}
    type NeedScaled=extern "C" fn(*const std::ffi::c_void,u32,u32,*const RawWord,u32)->i32;
    extern "C"{fn od_visual_ocr(handle:usize,pid:u32,crop_x:u32,crop_y:u32,crop_w:u32,crop_h:u32,words:*mut RawWord,cap:u32,info:*mut Info,frame_out:*mut u8,frame_capacity:usize,extra:*mut RawWord,extra_count:*mut u32,extra_angle:*mut f64,need_scaled:NeedScaled,query_context:*const std::ffi::c_void)->*const std::ffi::c_char;}
    fn decode(w:u32,h:u32,words:&[RawWord],query:&str)->Result<crate::visual_grounding::Grounding>{
        let mut lines:Vec<Line>=Vec::new();
        let mut prior=None;
        for word in words{
            ensure!(word.line<128&&prior.is_none_or(|v|v<=word.line),"invalid OCR line ordering");
            while lines.len()<=word.line as usize{lines.push(Line{words:Vec::new()});}
            lines[word.line as usize].words.push(Word{text:text(&word.text)?,bounds:RegionInput{x:word.x,y:word.y,width:word.w,height:word.h}});
            prior=Some(word.line);
        }
        crate::visual_grounding::ground_text(w,h,&lines,query)
    }
    // Synchronous callback over the primary recognition result only.
    // Reuse the same matcher; never suppress ambiguity or broaden matching.
    extern "C" fn needs_scaled(context:*const std::ffi::c_void,w:u32,h:u32,words:*const RawWord,count:u32)->i32{
        if context.is_null()||words.is_null()||count>512{return -1;}
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            let requests=unsafe{*context.cast::<&[crate::visual_grounding::VisualGroundRequest]>()};
            let words=unsafe{std::slice::from_raw_parts(words,count as usize)};
            let mut missing=false;
            for request in requests{
                let Ok(grounding)=decode(w,h,words,&request.query) else{return -1};
                missing=missing||grounding.candidates.is_empty()||
                    (grounding.candidates.len()==1&&request.native_target.is_none());
            }
            i32::from(missing)
        })).unwrap_or(-1)
    }
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale visual process");
    let start=std::time::Instant::now();
    let mut raw=vec![RawWord{line:0,x:0,y:0,w:0,h:0,text:[0;257]};512];
    let mut info=Info::default();
    let crop=req.region.unwrap_or(RegionInput{x:0,y:0,width:0,height:0});
    let mut frame_pixels=if bind_frame{vec![0u8;crate::visual_delta::MAX_PIXELS*4]}else{Vec::new()};
    let frame_ptr=if bind_frame{frame_pixels.as_mut_ptr()}else{std::ptr::null_mut()};
    let mut extra=if (req.native_target.is_some() || bind_frame) && req.region.is_none(){raw.clone()}else{Vec::new()};
    let extra_ptr=if extra.is_empty(){std::ptr::null_mut()}else{extra.as_mut_ptr()};
    let mut extra_count=0u32;
    let mut extra_angle=0.0;
    check(unsafe{od_visual_ocr(hwnd(req.window.handle)? as usize,req.window.pid,crop.x,crop.y,crop.width,crop.height,raw.as_mut_ptr(),raw.len() as u32,&mut info,frame_ptr,frame_pixels.len(),extra_ptr,&mut extra_count,&mut extra_angle,needs_scaled,(&requests as *const &[crate::visual_grounding::VisualGroundRequest]).cast())})?;
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual process exited");
    ensure!(info.count as usize<=raw.len(),"visual word count invalid");
    let observed_region=RegionInput{x:info.crop_x,y:info.crop_y,width:info.crop_w,height:info.crop_h};observed_region.validate(info.w,info.h)?;
    let whole_frame=info.crop_x==0&&info.crop_y==0&&info.crop_w==info.w&&info.crop_h==info.h;
    ensure!(req.region.is_none_or(|r|r==observed_region),"visual crop mismatch");
    // Grounding and approval must refer to the same observed image. The
    // optional digest matches visual_frame without a second capture.
    // Oversized PNGs remain observation-only; no executable digest is issued.
    let frame_digest=if bind_frame&&whole_frame{
        let len=u64::from(info.w)*u64::from(info.h)*4;
        ensure!(len<=frame_pixels.len() as u64,"OCR frame byte length");
        crate::visual_model::encode(info.w,info.h,&frame_pixels[..len as usize]).ok().map(|image|format!("{:x}",Sha256::digest(image.png_base64.as_bytes())))
    }else{None};
    let mut results=Vec::with_capacity(requests.len());
    for req in requests{
        let begin=std::time::Instant::now();
        let mut grounding=decode(info.w,info.h,&raw[..info.count as usize],&req.query)?;
        let mut scale=1;
        let mut angle=info.text_angle;
        let cross_check=extra_count>0 && !grounding.candidates.is_empty() && req.native_target.is_none();
        if grounding.candidates.is_empty() && extra_count>0 {
            ensure!(extra_count as usize<=extra.len(),"scaled word budget");
            grounding=decode(info.w,info.h,&extra[..extra_count as usize],&req.query)?;
            angle=extra_angle;
            scale=2;
        }
        for candidate in &mut grounding.candidates{
            *candidate=crate::visual_grounding::ocr_box_to_frame(*candidate,observed_region,angle)?;
        }
        if cross_check {
            ensure!(extra_count as usize<=extra.len(),"scaled word budget");
            let mut secondary=decode(info.w,info.h,&extra[..extra_count as usize],&req.query)?;
            for candidate in &mut secondary.candidates {
                *candidate=crate::visual_grounding::ocr_box_to_frame(*candidate,observed_region,extra_angle)?;
            }
            crate::visual_grounding::extend_ocr_observation(&mut grounding,secondary);
        }
        let grounding_us=begin.elapsed().as_micros();
        // Never emit full recognized text. All visual-only boxes remain proposals.
        let mut point=None;
        let mut fused=false;
        let mut property=0;
        if grounding.candidates.len()==1{
            let r=grounding.candidates[0];
            let x=info.x.checked_add((r.x+r.width/2) as i32).context("visual x overflow")?;
            let y=info.y.checked_add((r.y+r.height/2) as i32).context("visual y overflow")?;
            ensure!((-131072..=131072).contains(&x)&&(-131072..=131072).contains(&y),"visual coordinate budget");
            if let Some(t)=&req.native_target{
                let label=if whole_frame && t.name==req.query && matches!(t.role,50007|50029) {Some(&mut property)}else{None};
                checked_hit(t,x,y,label)?;
                fused=property==0;
                if !fused {point=None;}
            }
            if property==0{point=Some(json!({"x":x,"y":y}));}
        }
        scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual process exited");
        results.push(json!({"verified":true,"adapter":"wgc_local_ocr","authorization":"proposal_only","status":if !whole_frame&&grounding.candidates.len()==1{"unique_in_region_requires_review"}else{grounding.status},
            "candidates":grounding.candidates,"physical_point":point,"native_hit_verified":fused,"selection_label_verified":property==1,"frame_sha256_base64":frame_digest,
            "source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},"coordinate_space":"frame_pixels","ocr_text_angle_deg":angle,"ocr_scale":scale,"scaled_cross_check":cross_check,
            "capture_us":info.capture_us,"perception_us":info.ocr_us+grounding_us as u64,"observation_us":start.elapsed().as_micros(),
            "graphics_reused":info.graphics_reused==1,"ocr_reused":info.ocr_reused==1,
            "observed_region":observed_region,"whole_frame_examined":whole_frame,"global_uniqueness_verified":false,
            "input_dispatched":false,"executable_target":false,"transcript_returned":false,"qualification":false}));
    }
    Ok(results)
}

#[cfg(feature="visual-ocr")]
#[repr(C)]
#[derive(Default,serde::Serialize)]
struct CaptureBreakdown {
    item_us:u64, device_us:u64, session_us:u64, first_frame_us:u64, readback_us:u64, teardown_us:u64,
}
#[cfg(feature="visual-ocr")]
#[repr(C)]
#[derive(Default)]
struct ReferenceInfo {
    x:i32,y:i32,w:u32,h:u32,cx:u32,cy:u32,cw:u32,ch:u32,capture_us:u64,profile:CaptureBreakdown,
}

#[cfg(not(feature="visual-ocr"))]
pub fn visual_reference(_:&crate::visual_reference::ReferenceRequest)->Result<Value>{anyhow::bail!("local visual feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_reference(req:&crate::visual_reference::ReferenceRequest)->Result<Value>{
    use crate::visual_grounding::RegionInput;
    extern "C"{fn od_visual_reference(handle:usize,pid:u32,cx:u32,cy:u32,cw:u32,ch:u32,out:*mut u8,capacity:usize,info:*mut ReferenceInfo)->*const c_char;}
    req.validate()?;let reference=req.decode()?;
    scope_check(&req.window,None)?;let(p,created)=process(req.window.pid)?;
    ensure!(created==req.process_created,"stale reference process");
    let crop=req.region.unwrap_or(RegionInput{x:0,y:0,width:0,height:0});
    let cap=if req.region.is_some(){(u64::from(crop.width)*u64::from(crop.height)).min(crate::visual_delta::MAX_PIXELS as u64) as usize*4}else{crate::visual_delta::MAX_PIXELS*4};
    let mut pixels=vec![0u8;cap];let mut info=ReferenceInfo::default();
    let start=std::time::Instant::now();
    check(unsafe{od_visual_reference(hwnd(req.window.handle)? as usize,req.window.pid,crop.x,crop.y,crop.width,crop.height,pixels.as_mut_ptr(),pixels.len(),&mut info)})?;
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"reference process exited");
    let observed=RegionInput{x:info.cx,y:info.cy,width:info.cw,height:info.ch};observed.validate(info.w,info.h)?;
    ensure!(req.region.is_none_or(|r|r==observed),"reference crop mismatch");
    let len=u64::from(info.cw)*u64::from(info.ch)*4;ensure!(len<=pixels.len() as u64,"reference frame overflow");
    let begin=std::time::Instant::now();
    let bytes=&pixels[..len as usize];
    let (mut matches,uncertain)=if req.scaled_glyph{
        crate::visual_reference::icon::detect(info.cw,info.ch,bytes,req.width,req.height,&reference)?
    }else{(crate::visual_reference::match_reference(info.cw,info.ch,bytes,req.width,req.height,&reference)?,0)};
    let digest=if req.region.is_none()&&!matches.is_empty()&&uncertain==0{
        use sha2::{Digest,Sha256};
        crate::visual_model::encode(info.cw,info.ch,bytes).ok().map(|i|format!("{:x}",Sha256::digest(i.png_base64.as_bytes())))
    }else{None};
    for m in &mut matches{m.x+=info.cx;m.y+=info.cy;}
    let perception_us=begin.elapsed().as_micros();
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"reference process exited");
    Ok(json!({"verified":true,"adapter":if req.scaled_glyph{"wgc_scaled_glyph"}else{"wgc_exact_reference"},
        "frame_sha256_base64":digest,"uncertain_candidates":uncertain,"authorization":"proposal_only",
        "status":if uncertain!=0{"ambiguous"}else{match matches.len(){0=>"reference_not_found",1=>"unique_reference_requires_review",_=>"ambiguous"}},
        "candidates":matches,"source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},
        "observed_region":observed,"whole_frame_examined":info.cx==0&&info.cy==0&&info.cw==info.w&&info.ch==info.h,
        "global_uniqueness_verified":false,"semantic_identity_verified":false,"same_scale_exact_rgb":!req.scaled_glyph,
        "capture_us":info.capture_us,"perception_us":perception_us,"observation_us":start.elapsed().as_micros(),
        "input_dispatched":false,"executable_target":false,"raw_frame_files_retained":0,"qualification":false}))
}

#[cfg(not(feature="visual-ocr"))]
pub fn visual_model_image(_:&crate::visual_model::ImageRequest)->Result<Value>{anyhow::bail!("local visual feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_model_image(req:&crate::visual_model::ImageRequest)->Result<Value>{
    use crate::visual_grounding::RegionInput;
    extern "C"{fn od_visual_reference(handle:usize,pid:u32,cx:u32,cy:u32,cw:u32,ch:u32,out:*mut u8,capacity:usize,info:*mut ReferenceInfo)->*const c_char;}
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale model image process");
    let crop=req.region.unwrap_or(RegionInput{x:0,y:0,width:0,height:0});
    let cap=if req.region.is_some(){(u64::from(crop.width)*u64::from(crop.height)).min(crate::visual_delta::MAX_PIXELS as u64) as usize*4}else{crate::visual_delta::MAX_PIXELS*4};
    let mut pixels=vec![0u8;cap];let mut info=ReferenceInfo::default();
    check(unsafe{od_visual_reference(hwnd(req.window.handle)? as usize,req.window.pid,crop.x,crop.y,crop.width,crop.height,pixels.as_mut_ptr(),pixels.len(),&mut info)})?;
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"model image process exited");
    let observed=RegionInput{x:info.cx,y:info.cy,width:info.cw,height:info.ch};observed.validate(info.w,info.h)?;
    ensure!(req.region.is_none_or(|r|r==observed),"model image crop mismatch");
    let len=u64::from(info.cw)*u64::from(info.ch)*4;ensure!(len<=pixels.len() as u64,"model image overflow");
    let encoding=std::time::Instant::now();
    let image=crate::visual_model::encode(info.cw,info.ch,&pixels[..len as usize])?;
    let encode_us=encoding.elapsed().as_micros();
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"model image process exited");
    Ok(json!({"verified":true,"authorization":"local_observation_only","adapter":"wgc_model_image",
        "image":image,"source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},
        "observed_region":observed,"capture_us":info.capture_us,"encode_us":encode_us,"capture_profile":info.profile,"input_dispatched":false,
        "raw_frame_files_retained":0,"qualification":false}))
}

/// Frame approval exposes only a digest and geometry. Pixels remain local.
pub fn visual_frame(req:&crate::visual_model::ImageRequest)->Result<Value>{
    use sha2::{Sha256,Digest};
    ensure!(req.region.is_none(),"visual click frame requires complete window");
    let mut captured=visual_model_image(req)?;
    let image:crate::visual_model::Image=serde_json::from_value(captured.get_mut("image").ok_or_else(||anyhow::anyhow!("missing visual image"))?.take())?;
    image.validate()?;
    let hash=format!("{:x}",Sha256::digest(image.png_base64.as_bytes()));
    if let Some(o)=captured.as_object_mut(){o.remove("image");}
    captured["frame_sha256_base64"]=json!(hash);
    captured["authorization"]=json!("proposal_only");
    captured["executable_target"]=json!(false);
    Ok(captured)
}
/// Pictures and clicks need the window in front.
#[cfg(not(feature="visual-ocr"))]
pub fn visual_front(_:&crate::visual_model::ImageRequest)->Result<Value>{anyhow::bail!("local visual feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_front(req:&crate::visual_model::ImageRequest)->Result<Value>{
    extern "C"{fn od_visual_front(handle:usize,pid:u32)->*const c_char;}
    req.validate()?;scope_check(&req.window,None)?;
    let(_p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale window process");
    check(unsafe{od_visual_front(hwnd(req.window.handle)? as usize,req.window.pid)})?;
    Ok(json!({"verified":true,"adapter":"foreground_window"}))
}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_press(_:&crate::visual_grounding::VisualPressRequest)->Result<Value>{anyhow::bail!("local visual input feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_press(req:&crate::visual_grounding::VisualPressRequest)->Result<Value>{
    use sha2::{Digest,Sha256};
    extern "C"{fn od_visual_press(handle:usize,pid:u32,sx:i32,sy:i32,w:u32,h:u32,x:i32,y:i32)->*const c_char;}
    req.validate()?;scope_check(&req.window,None)?;
    let(_p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale window process");
    let now=visual_model_image(&crate::visual_model::ImageRequest{window:req.window.clone(),process_created:req.process_created,region:Some(req.near)})?;
    ensure!(serde_json::from_value::<crate::visual_grounding::VisualSource>(now["source"].clone())?==req.source,"the window moved");
    let png=now["image"]["png_base64"].as_str().ok_or_else(||anyhow::anyhow!("missing picture"))?;
    ensure!(format!("{:x}",Sha256::digest(png.as_bytes()))==req.near_sha256_base64,"the window changed at that place");
    let(x,y)=req.point();
    check(unsafe{od_visual_press(hwnd(req.window.handle)? as usize,req.window.pid,req.source.x,req.source.y,req.source.width,req.source.height,x,y)})?;
    Ok(json!({"verified":true,"adapter":"picture_press","input_dispatched":true,"outcome_observed":false}))
}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_click(_:&crate::visual_grounding::VisualClickRequest)->Result<Value>{anyhow::bail!("local visual input feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_click(req:&crate::visual_grounding::VisualClickRequest)->Result<Value>{visual_pointer(req,0,None,None)}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_scroll(_:&crate::visual_grounding::VisualScrollRequest)->Result<Value>{anyhow::bail!("local visual input feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_scroll(req:&crate::visual_grounding::VisualScrollRequest)->Result<Value>{req.validate()?;visual_pointer(&req.surface,req.detents*120,None,None)}
#[cfg(feature="visual-ocr")]
pub fn visual_drag(req:&crate::visual_grounding::VisualDragRequest)->Result<Value>{req.validate()?;visual_pointer(&req.surface,0,Some(req.end_point()),None)}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_drag(_:&crate::visual_grounding::VisualDragRequest)->Result<Value>{anyhow::bail!("local visual input feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_type(req:&crate::visual_grounding::VisualTypeRequest)->Result<Value>{req.validate()?;visual_pointer(&req.surface,0,None,Some(&req.text))}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_type(_:&crate::visual_grounding::VisualTypeRequest)->Result<Value>{anyhow::bail!("local visual input feature unavailable")}
#[cfg(feature="visual-ocr")]
fn visual_pointer(req:&crate::visual_grounding::VisualClickRequest,wheel_delta:i32,drag:Option<(i32,i32)>,text:Option<&str>)->Result<Value>{
    use crate::visual_grounding::{VisualGroundRequest,VisualSource};
    use crate::visual_model::ImageRequest;
    use std::time::{Instant,Duration};
    extern "C"{fn od_visual_client_pointer(handle:usize,pid:u32,sx:i32,sy:i32,w:u32,h:u32,x:i32,y:i32,wheel_delta:i32,drag:u32,ex:i32,ey:i32,text:*const u16,text_len:u32,foreground:u32,dispatch:*mut u64)->*const c_char;}
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale visual click process");
    let ground=VisualGroundRequest{window:req.window.clone(),process_created:req.process_created,query:req.witness.clone(),native_target:None,region:None};
    let frame=ImageRequest{window:req.window.clone(),process_created:req.process_created,region:None};
    let check_source=|v:&Value|->Result<()>{
        let source:VisualSource=serde_json::from_value(v["source"].clone())?;
        ensure!(source==req.source,"visual click geometry changed");Ok(())
    };
    let pre_dispatch=Instant::now();
    let absent_start=Instant::now();
    let before=visual_ground_impl(&ground,false)?;check_source(&before)?;
    let witness_absence_us=absent_start.elapsed().as_micros();
    ensure!(before["whole_frame_examined"]==true&&before["status"]=="not_found_in_observed_text","visual outcome witness already visible or ambiguous");
    // Re-capture the whole approved frame immediately before dispatch.
    let frame_start=Instant::now();
    let current=visual_frame(&frame)?;check_source(&current)?;
    let frame_recheck_us=frame_start.elapsed().as_micros();
    ensure!(current["frame_sha256_base64"].as_str()==Some(req.frame_sha256_base64.as_str()),"approved visual frame changed");
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual click process exited");
    let pre_dispatch_us=pre_dispatch.elapsed().as_micros();
    let (x,y)=req.point();let (ex,ey)=drag.unwrap_or((x,y));let mut dispatch=0;
    let units:Vec<u16>=text.unwrap_or("").encode_utf16().collect();
    check(unsafe{od_visual_client_pointer(hwnd(req.window.handle)? as usize,req.window.pid,req.source.x,req.source.y,req.source.width,req.source.height,x,y,wheel_delta,u32::from(drag.is_some()),ex,ey,units.as_ptr(),units.len() as u32,u32::from(req.foreground_pointer),&mut dispatch)})?;
    let done=Instant::now();
    // Read-only observations, never another click. Require the specified
    // previously absent visible witness on two complete scoped captures.
    loop{
        let a=visual_ground_impl(&ground,false)?;check_source(&a)?;
        ensure!(a["whole_frame_examined"]==true,"incomplete visual postcondition");
        let hits=a["candidates"].as_array().ok_or_else(||anyhow::anyhow!("visual witness array"))?;
        ensure!(hits.len()<=1,"visual witness ambiguous; outcome uncertain");
        if hits.len()==1{
            std::thread::sleep(Duration::from_millis(25));
            let b=visual_ground_impl(&ground,false)?;check_source(&b)?;
            ensure!(b["whole_frame_examined"]==true,"incomplete visual postcondition");
            if b["candidates"]==a["candidates"]&&b["status"]=="unique_proposal_requires_review"{
                scope_check(&req.window,None)?;
                ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual click process exited; outcome uncertain");
                return Ok(json!({"verified":true,"adapter":if req.foreground_pointer{"foreground_send_input"}else if text.is_some(){"scoped_window_client_type"}else if drag.is_some(){"scoped_window_client_drag"}else if wheel_delta==0{"scoped_window_client_click"}else{"scoped_window_client_scroll"},"dispatch_us":dispatch,"verify_us":done.elapsed().as_micros(),"pre_dispatch_us":pre_dispatch_us,"witness_absence_us":witness_absence_us,"frame_recheck_us":frame_recheck_us,"visible_witness_verified":true,"native_identity_required":false,"task_outcome_verified":false,"input_dispatched":true,"additional_action_authorized":false,"raw_frame_files_retained":0}));
            }
        }
        ensure!(done.elapsed()<Duration::from_millis(1500),"visual witness not established; outcome uncertain");
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(not(feature="visual-ocr"))]
pub fn visual_watch(_:&crate::visual_delta::VisualWatchRequest)->Result<Value>{
    anyhow::bail!("local visual capture feature unavailable")
}
#[cfg(feature="visual-ocr")]
pub fn visual_watch(req:&crate::visual_delta::VisualWatchRequest)->Result<Value>{
    visual_watch_inner(req,None,None)
}
#[cfg(not(feature="visual-ocr"))]
pub fn visual_feature_watch(_:&crate::visual_features::WatchRequest)->Result<Value>{
    anyhow::bail!("local visual capture feature unavailable")
}
#[cfg(feature="visual-ocr")]
pub fn visual_feature_watch(req:&crate::visual_features::WatchRequest)->Result<Value>{
    let features=crate::visual_features::FeatureWatch::new(req.clone())?;
    visual_watch_inner(&req.watch,Some(features),req.wake_region)
}
#[cfg(feature="visual-ocr")]
fn visual_watch_inner(req:&crate::visual_delta::VisualWatchRequest,
    features:Option<crate::visual_features::FeatureWatch>,wake:Option<crate::visual_grounding::RegionInput>)->Result<Value>{
    use crate::visual_delta::{WatchAccumulator,MAX_PIXELS};
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Info{x:i32,y:i32,w:u32,h:u32,frames:u32,duplicates:u32,elapsed_us:u64,setup_us:u64,readback_p95_us:u64,interval_100ns:u64,gap_p95_us:u64,gap_max_us:u64,gaps_over_60hz:u64,cpu_us:u64,peak_working_set:u64,first_sample_100ns:u64,queued_pairs:u64,callbacks:u64,events:u64,delayed_us:u64,journal_count:u64}
    #[repr(C)]
    #[derive(Clone,Copy,Default)]
    struct Hint{kind:u32,reserved:u32,receipt_100ns:u64}
    type Consumer=extern "C" fn(*mut c_void,u32,u32,*const u8,usize,u64)->i32;
    extern "C"{fn od_visual_watch(handle:usize,pid:u32,duration:u32,events:u32,consumer:Consumer,state:*mut c_void,out:*mut Info,journal:*mut Hint,capacity:u32)->*const c_char;}
    struct WatchState {
        acc:WatchAccumulator,
        features:Option<crate::visual_features::FeatureWatch>,
        wake:Option<crate::visual_grounding::RegionInput>,
        wake_stamp:Option<u64>,
        error:Option<anyhow::Error>,
    }
    // C++ invokes synchronously on the same thread. The pixel slice lives
    // only for the callback; the accumulator owns a bounded previous copy.
    extern "C" fn frame(state:*mut c_void,w:u32,h:u32,pixels:*const u8,len:usize,stamp:u64)->i32{
        if state.is_null()||pixels.is_null()||len>MAX_PIXELS*4{return 0;}
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            let state=unsafe{&mut *state.cast::<WatchState>()};
            let data=unsafe{std::slice::from_raw_parts(pixels,len)};
            let result=(||->Result<bool>{
                let wake=if let Some(region)=state.wake{
                    state.acc.region_changed(w as usize,h as usize,data,region)?
                }else{false};
                state.acc.push(w as usize,h as usize,data)?;
                if let Some(features)=&mut state.features{features.push(w,h,data,stamp)?;}
                Ok(wake)
            })();
            match result{
                Ok(wake)=>{
                    state.acc.sample_stamps.push(stamp);
                    if wake && state.wake_stamp.is_none(){state.wake_stamp=Some(stamp);}
                    if wake{2}else{1}
                },
                Err(error)=>{state.error=Some(error);0},
            }
        })).unwrap_or(0)
    }
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale visual watch process");
    let mut info=Info::default();let mut journal=[Hint::default();512];
    let mut state=WatchState{acc:WatchAccumulator::new(),features,wake,wake_stamp:None,error:None};
    let status=unsafe{od_visual_watch(hwnd(req.window.handle)? as usize,req.window.pid,req.duration_ms,u32::from(req.state_events),frame,(&mut state as *mut WatchState).cast(),&mut info,journal.as_mut_ptr(),journal.len() as u32)};
    let WatchState{mut acc,features,wake_stamp,error,..}=state;
    if let Some(error)=error{return Err(error);}
    check(status)?;
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual watch process exited");
    ensure!(info.frames==acc.frames&&info.frames>0&&info.elapsed_us>0,"watch frame accounting mismatch");
    acc.delta_us.sort_unstable();
    let p95=if acc.delta_us.is_empty(){None}else{Some(acc.delta_us[(acc.delta_us.len()*95).div_ceil(100)-1])};
    let regions=acc.regions();
    let event_refresh=req.state_events && info.journal_count>0;
    let event_records:Vec<_>=journal.iter().take(info.journal_count.min(journal.len() as u64) as usize)
        .map(|h|json!({"win_event":h.kind,"receipt_100ns":h.receipt_100ns})).collect();
    // A provider state change lacks a trusted pixel location. Never restrict
    // follow-up to a visual union that may exclude an unseen state change.
    let suggested_region=if event_refresh{
        Some(crate::visual_grounding::RegionInput{x:0,y:0,width:info.w,height:info.h})
    }else{crate::visual_delta::perception_region(info.w,info.h,&regions)?};
    ensure!(info.duplicates<info.frames,"invalid WGC timestamp accounting");
    let mut result=json!({"verified":true,"adapter":"wgc_bounded_visual_watch","authorization":"observation_only",
        "source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},"frames":info.frames,
        "first_sample_100ns":info.first_sample_100ns,"sample_stamps_100ns":acc.sample_stamps,
        "queued_pairs":info.queued_pairs,"frame_callbacks":info.callbacks,
        "delivery_age_p95_us":info.delayed_us,
        "state_event_hints":req.state_events.then_some(info.events),
        "state_events_prove_presentation":false,
        "window_events":event_records,"window_event_count":info.journal_count,
        "window_event_journal_truncated":info.journal_count>journal.len() as u64,
        "region_transition_counts":acc.counts(),"state_refresh_required":event_refresh,
        "tile_edges_sample_x_y":acc.edges(),"tile_edges_truncated":acc.edges_truncated,
        "unique_sample_times":info.frames-info.duplicates,
        "sample_gap_p95_us":(info.frames>1).then_some(info.gap_p95_us),
        "sample_gap_max_us":(info.frames>1).then_some(info.gap_max_us),
        "sample_gaps_over_60hz_period":info.gaps_over_60hz,
        "worker_cpu_us":(info.cpu_us>0).then_some(info.cpu_us),
        "worker_lifetime_peak_working_set_bytes":(info.peak_working_set>0).then_some(info.peak_working_set),
        "duplicate_timestamps":info.duplicates,"changed_transitions":acc.transitions,"changed_regions":regions,
        "suggested_perception_region":suggested_region,"suggested_region_requires_fresh_approval":true,
        "duration_us":info.elapsed_us,"setup_us":info.setup_us,"consumed_fps":f64::from(info.frames-info.duplicates)*1_000_000.0/info.elapsed_us as f64,
        "delta_p95_us":p95,"readback_p95_us":info.readback_p95_us,"capture_interval_100ns":if info.interval_100ns==0{None}else{Some(info.interval_100ns)},"input_dispatched":false,"raw_frame_files_retained":0,
        "transient_changes_between_samples_unobserved":true,"qualification":false});
    if let Some(features)=features{
        let mut review=features.finish(event_refresh);
        review["last_frame_sha256_base64"]=json!(acc.last_frame_digest());
        review["wake_sample_100ns"]=json!(wake_stamp);
        result["feature_review"]=review;
    }
    Ok(result)
}

#[cfg(not(feature="visual-ocr"))]
pub fn visual_prepare()->Result<Value>{anyhow::bail!("local visual capture feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_prepare()->Result<Value>{
    extern "C"{fn od_visual_prepare(graphics_us:*mut u64,ocr_us:*mut u64)->*const c_char;}
    let start=std::time::Instant::now();let(mut graphics,mut ocr)=(0,0);
    check(unsafe{od_visual_prepare(&mut graphics,&mut ocr)})?;
    Ok(json!({"verified":true,"adapter":"local_visual_prepare","authorization":"observation_only","graphics_us":graphics,"ocr_us":ocr,"observation_us":start.elapsed().as_micros(),"synthetic_image_only":true,"desktop_pixels_read":false,"input_dispatched":false,"qualification":false}))
}

// One separately approved bounded search. Reuses the same page reader and
// deterministic proposal engine; does not make a match executable.
pub fn search(req:&crate::uep_resolver::SearchRequest)->Result<Value>{
    req.validate()?;
    let filter=if req.exact_prefilter.unwrap_or(false){req.query.automation_id.as_deref()}else{None};
    let name_filter=if req.exact_name.unwrap_or(false){req.query.name.as_deref()}else{None};
    let ids:Vec<_>=filter.into_iter().collect();
    crate::uep_resolver::search_with(req,|page|page_mode(page,req.cached,true,&ids,name_filter))
}

// Capability routing is observation-only. Prefer a directly verifiable
// standard native document control where present. Do not silently pick
// among multiple controls or grant mutation authority. Native discovery reads
// no content; UIA discovery can examine bounded ValuePattern metadata.
pub fn document_candidates(req:&crate::semantic::DocumentCandidatesRequest)->Result<Value>{
    use crate::uep_resolver::{Capability,Query,SearchRequest};
    req.validate()?;scope_check(&req.window,None)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale document candidate process");
    let start=std::time::Instant::now();
    let native=crate::windows_edit::document_controls(&req.window)?;
    let controls:Vec<crate::semantic::NativeDocumentTarget>=serde_json::from_value(native["controls"].clone())?;
    let mut candidates=Vec::new();
    for t in controls{
        ensure!(t.root==req.window&&t.process_created==created,"native document candidate scope mismatch");
        if t.multiline==req.multiline||!req.multiline{
            candidates.push(json!({"route":"native_document","target":t}));
        }
    }
    let (route,details)=if candidates.is_empty(){
        let q=SearchRequest{
            root:UiaPageRequest{window:req.window.clone(),hosted:None,process_created:created,path:vec![],parent_runtime:vec![],offset:0,limit:16},
            query:Query{capability:Capability::ReadText,name:None,automation_id:None,role_hint:None,parent_name:None},
            max_pages:24,max_depth:10,cached:false,exact_prefilter:None,exact_name:None,
        };
        let result=search(&q)?;
        // Document roles are semantic evidence, not proof of multiline.
        // Preserve all read-text candidates rather than guess which one.
        for x in result["candidates"].as_array().ok_or_else(||anyhow::anyhow!("missing document candidates"))?{
            candidates.push(json!({"route":"uia_text","target":x["target"],"role":x["role"],"name":x["name"]}));
        }
        ("uia_text",json!({"candidate_count":result["candidate_count"],"visible_traversal_exhausted":result["visible_traversal_exhausted"],"identity_skipped":result["identity_skipped"],"multiline_verified":false,"returned_candidates":result["returned_candidates"]}))
    }else{
        ("native_document",json!({"candidate_count":candidates.len(),"native_inventory_complete":true,"uia_alternatives_examined":false,"multiline_verified":req.multiline}))
    };
    scope_check(&req.window,None)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"document candidate process exited");
    let count=details["candidate_count"].as_u64().unwrap_or(candidates.len() as u64);
    Ok(json!({"verified":true,"authorization":"proposal_only","route":route,"status":if count==0{"no_candidate_in_observed_scope"}else if count>1{"ambiguous"}else{"candidate_requires_review"},"candidate_count":count,"candidates":candidates,"details":details,"whole_tree_complete":false,"content_read":route=="uia_text","document_content_returned":false,"observation_us":start.elapsed().as_micros()}))
}

pub fn search_batch(req:&crate::uep_resolver::BatchRequest)->Result<Value>{
    let requests=req.requests()?;
    let ids:Vec<_>=req.queries.iter().map(|q|q.automation_id.as_deref().expect("validated ID")).collect();
    let result=crate::uep_resolver::search_multi_with(&requests,|page|page_mode(page,false,true,&ids,None))?;
    Ok(json!({"verified":true,"authorization":"proposal_only","results":result,"shared_traversal":true}))
}

// Opt-in, worker-local exact search hint. WinEvents invalidate hints, but
// missing events NEVER prove completeness, identity or unchanged state.
// The hint contains only path/identity, not observed values or permissions.
use std::{cell::{Cell,RefCell},time::{Duration,Instant},ffi::c_void};
use crate::uep_resolver::SearchRequest;
type EventHook=isize;
type EventCallback=unsafe extern "system" fn(EventHook,u32,isize,i32,i32,u32,u32);
#[link(name="user32")]
extern "system"{
    fn SetWinEventHook(min:u32,max:u32,module:isize,callback:Option<EventCallback>,pid:u32,tid:u32,flags:u32)->EventHook;
    fn UnhookWinEvent(hook:EventHook)->i32;
    fn PeekMessageW(msg:*mut c_void,hwnd:isize,min:u32,max:u32,remove:u32)->i32;
    fn DispatchMessageW(msg:*const c_void)->isize;
}
thread_local!{
    static HINT_EVENTS:Cell<u32>=const{Cell::new(0)};
    static SEARCH_HINT:RefCell<Option<SearchHint>>=const{RefCell::new(None)};
}
unsafe extern "system" fn hint_event(_:EventHook,_:u32,_:isize,_:i32,_:i32,_:u32,_:u32){
    // No event payload or sensitive state is retained.
    let _=HINT_EVENTS.try_with(|n|n.set(n.get().saturating_add(1)));
}
fn pump_hint_events()->bool{
    // Aligned storage exceeds native MSG size on Windows 32/64 bit.
    let mut msg=[0usize;16];
    for _ in 0..128{
        if unsafe{PeekMessageW(msg.as_mut_ptr().cast(),0,0,0,1)}==0{
            return HINT_EVENTS.with(|n|n.get()==0);
        }
        // WM_QUIT is treated as invalidation; leave no usable cache.
        let message=unsafe{*(msg.as_ptr().add(1).cast::<u32>())};
        if message==0x12{return false}
        unsafe{DispatchMessageW(msg.as_ptr().cast());}
    }
    false
}
struct SearchHint{
    hook:EventHook,created:Instant,request:SearchRequest,
    parent:UiaPageRequest,target:UiaTarget,
}
impl Drop for SearchHint{
    fn drop(&mut self){if self.hook!=0{unsafe{UnhookWinEvent(self.hook);}}}
}
struct PendingHook(EventHook);
impl Drop for PendingHook{fn drop(&mut self){if self.0!=0{unsafe{UnhookWinEvent(self.0);}}}}
fn new_hint(req:&SearchRequest,result:&Value,hook:EventHook)->Result<Option<SearchHint>>{
    if result["visible_traversal_exhausted"]!=true||result["candidate_count"]!=1{return Ok(None)}
    let c=&result["candidates"][0];
    let target:UiaTarget=serde_json::from_value(c["target"].clone())?;
    target.validate()?;
    ensure!(target.root==req.root.window&&target.hosted==req.root.hosted&&target.process_created==req.root.process_created,"hint scope mismatch");
    let mut path=target.tree_path.clone().ok_or_else(||anyhow::anyhow!("hint path missing"))?;
    let offset=path.pop().ok_or_else(||anyhow::anyhow!("empty hint path"))?;
    let mut parent=req.root.clone();parent.path=path;parent.offset=offset;parent.limit=1;
    parent.parent_runtime=serde_json::from_value(c["observed_parent_runtime"].clone())?;
    ensure!(!parent.parent_runtime.is_empty(),"hint parent identity missing");
    parent.validate()?;
    Ok(Some(SearchHint{hook,created:Instant::now(),request:req.clone(),parent,target}))
}
fn try_hint(req:&SearchRequest,h:&SearchHint)->Result<Option<Value>>{
    if &h.request!=req||h.created.elapsed()>Duration::from_secs(30)||!pump_hint_events(){return Ok(None)}
    let start=Instant::now();
    let page=page_mode(&h.parent,false,false,&[req.query.automation_id.as_deref().unwrap()],
        if req.exact_name==Some(true){req.query.name.as_deref()}else{None})?;
    let proposal=crate::uep_resolver::propose(&page,&req.query)?;
    let candidates=proposal["candidates"].as_array().ok_or_else(||anyhow::anyhow!("missing hint candidates"))?;
    if candidates.len()!=1||!pump_hint_events(){return Ok(None)}
    let c=&candidates[0];
    let fresh:UiaTarget=serde_json::from_value(c["target"].clone())?;
    if fresh!=h.target||req.query.name.as_ref().is_some_and(|n|req.exact_name==Some(true)&&&fresh.name!=n){return Ok(None)}
    Ok(Some(json!({"verified":true,"authorization":"proposal_only","whole_tree_complete":false,
        "visible_traversal_exhausted":false,"candidate_count":1,"returned_candidates":1,
        "status":"local_candidate_requires_review","index_hit":true,"global_uniqueness_verified":false,
        "absence_of_events_proves_unchanged":false,"candidates":candidates,
        "observation_us":start.elapsed().as_micros()})))
}
pub fn indexed_search(req:&SearchRequest)->Result<Value>{
    req.validate_indexed()?;
    scope_check(&req.root.window,req.root.hosted.as_ref())?;
    let(p,created)=process(req.root.window.pid)?;
    ensure!(created==req.root.process_created,"stale indexed search process");
    let prior=SEARCH_HINT.with(|h|h.borrow_mut().take());
    if let Some(h)=prior{
        // A failed read-only hint may fall back to a fresh bounded search;
        // no mutation or uncertain action is ever retried.
        if let Ok(Some(v))=try_hint(req,&h){
            ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"indexed process exited");
            SEARCH_HINT.with(|slot|*slot.borrow_mut()=Some(h));
            return Ok(v)
        }
        drop(h);
    }
    HINT_EVENTS.with(|n|n.set(0));
    // Queue must exist before installing the process-scoped WinEvent hook.
    let mut msg=[0usize;16];
    unsafe{PeekMessageW(msg.as_mut_ptr().cast(),0,0,0,0);}
    let mut hook=PendingHook(unsafe{SetWinEventHook(0x8000,0x800E,0,Some(hint_event),req.root.window.pid,0,0)});
    let mut result=search(req)?;
    let mut stored=false;
    if hook.0!=0&&pump_hint_events(){
        if let Some(h)=new_hint(req,&result,hook.0)?{
            hook.0=0;
            SEARCH_HINT.with(|slot|*slot.borrow_mut()=Some(h));
            stored=true;
        }
    }
    result["index_hit"]=json!(false);
    result["index_stored"]=json!(stored);
    result["global_uniqueness_verified"]=json!(false);
    result["absence_of_events_proves_unchanged"]=json!(false);
    Ok(result)
}
pub fn invalidate_search_hint(){
    SEARCH_HINT.with(|h|{h.borrow_mut().take();});
}


#[repr(C)]
#[derive(Clone,Copy)]
struct LegacyChildNative{id:i32,flags:u32,name:[u16;257]}
#[repr(C)]
struct LegacyNative{parent:u64,runtime:[i32;32],n:i32,role:i32,child:i32,count:u32,items:[LegacyChildNative;64]}
impl LegacyNative{
    fn empty()->Self{Self{parent:0,runtime:[0;32],n:0,role:0,child:0,count:0,items:[LegacyChildNative{id:0,flags:0,name:[0;257]};64]}}
}
extern "C"{
    fn od_legacy_observe(root:usize,pid:u32,role:i32,label:*const u16,out:*mut LegacyNative)->*const c_char;
    fn od_legacy_select(root:usize,pid:u32,label:*const u16,approved:*const LegacyNative,dispatch:*mut u64,verify:*mut u64)->*const c_char;
}
pub fn legacy_observe(root:&Window,role:i32,name:&str)->Result<Value>{
    use crate::semantic::{LegacyChild,LegacySelectionTarget};
    LegacySelectionTarget::query(root,role,name)?;root_check(root)?;let(p,created)=process(root.pid)?;
    let label=wide(name);let mut n=LegacyNative::empty();
    check(unsafe{od_legacy_observe(hwnd(root.handle)? as usize,root.pid,role,label.as_ptr(),&mut n)})?;
    ensure!((1..=32).contains(&n.n)&&(1..=64).contains(&n.count)&&n.role==role,"legacy observation bounds");
    let inventory=n.items[..n.count as usize].iter().map(|x|Ok(LegacyChild{id:x.id,flags:x.flags,name:text(&x.name)?})).collect::<Result<Vec<_>>>()?;
    let t=LegacySelectionTarget{root:root.clone(),process_created:created,parent:n.parent,parent_runtime:n.runtime[..n.n as usize].to_vec(),role,name:name.into(),child_id:n.child,inventory};
    t.validate()?;root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"legacy target exited");
    Ok(json!({"verified":true,"adapter":"native_msaa_selection","target":t}))
}
pub fn legacy_select(t:&crate::semantic::LegacySelectionTarget)->Result<Value>{
    t.validate()?;root_check(&t.root)?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale legacy process");
    let mut n=LegacyNative::empty();n.parent=t.parent;n.role=t.role;n.child=t.child_id;n.n=t.parent_runtime.len() as i32;n.runtime[..t.parent_runtime.len()].copy_from_slice(&t.parent_runtime);n.count=t.inventory.len() as u32;
    for (item,x) in n.items.iter_mut().zip(&t.inventory){item.id=x.id;item.flags=x.flags;for (i,c) in x.name.encode_utf16().enumerate(){item.name[i]=c;}}
    let label=wide(&t.name);let(mut dispatch,mut verify)=(0,0);
    check(unsafe{od_legacy_select(hwnd(t.root.handle)? as usize,t.root.pid,label.as_ptr(),&n,&mut dispatch,&mut verify)})?;
    root_check(&t.root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"legacy process exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"native_msaa_selection","dispatch_us":dispatch,"verify_us":verify,"selected":true}))
}


extern "C"{
    fn od_selection_unique(root:usize,pid:u32,role:i32,label:*const u16)->*const c_char;
    fn od_selection_role(root:usize,pid:u32,label:*const u16,role:*mut i32)->*const c_char;
}
/// Read-only provider negotiation. A proposed mutation requires its own
/// ordinary broker approval; no write is executed by this function.
pub fn selection_observe(root:&Window,role:i32,name:&str)->Result<Value>{
    use crate::engine::{Action,Plan};
    use anyhow::Context;
    let query=Action::DesktopSelectionObserve{window:root.clone(),role,name:name.into()};
    Plan{version:1,steps:vec![query]}.validate()?;
    let start=std::time::Instant::now();
    root_check(root)?;let(p,created)=process(root.pid)?;let label=wide(name);
    let native=hwnd(root.handle)? as usize;
    let discover_role=||->Result<i32>{
        let mut candidate=0;
        check(unsafe{od_selection_role(native,root.pid,label.as_ptr(),&mut candidate)})?;
        ensure!(matches!(candidate,50007|50013|50019|50024|50029),"invalid resolved selection role");
        Ok(candidate)
    };
    let negotiated=role==0;
    let role=if negotiated{discover_role()?}else{role};
    let unique=||check(unsafe{od_selection_unique(native,root.pid,role,label.as_ptr())});
    unique()?;
    let discovery_us=start.elapsed().as_micros();
    let provider_start=std::time::Instant::now();
    let action=match observe_named(root,role,name){
        Ok(obs)=>{
            let controls=obs["controls"].as_array().context("selection candidates missing")?;
            ensure!(controls.len()==1,"selection target absent or ambiguous");
            let candidate=&controls[0];
            if candidate["select"]==true&&candidate["selected"]==false{
                let target:UiaTarget=serde_json::from_value(candidate["target"].clone())?;
                ensure!(target.root==*root&&target.role==role&&target.name==name&&target.process_created==created,"selection identity mismatch");
                Action::DesktopUiaSelect{target}
            }else{
                ensure!(candidate["selected"]!=true&&matches!(role,50007|50019),"selection unsupported or already selected");
                let obs=legacy_observe(root,role,name)?;
                Action::DesktopLegacySelect{target:serde_json::from_value(obs["target"].clone())?}
            }
        },
        Err(err)=>{
            // Only the known missing provider identity is a negotiation
            // outcome. Scope, budget, stale and other errors remain terminal.
            if !may_use_legacy(role,&err){return Err(err);}
            let obs=legacy_observe(root,role,name)?;
            Action::DesktopLegacySelect{target:serde_json::from_value(obs["target"].clone())?}
        }
    };
    if let Action::DesktopLegacySelect{target}=&action{
        ensure!(target.root==*root&&target.role==role&&target.name==name&&target.process_created==created,"legacy selection identity mismatch");
    }
    Plan{version:1,steps:vec![action.clone()]}.validate()?;
    let provider_us=provider_start.elapsed().as_micros();
    let revalidate_start=std::time::Instant::now();
    if negotiated{ensure!(discover_role()?==role,"selection candidate role changed");}
    unique()?;root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"selection process exited");
    Ok(json!({"verified":true,"authorization":"proposal_only","task_outcome_verified":false,
        "input_dispatched":false,"action":action,"resolved_role":role,"role_negotiated":negotiated,
        "discovery_us":discovery_us,"provider_preparation_us":provider_us,"revalidate_us":revalidate_start.elapsed().as_micros()}))
}


pub fn scoped_selection_observe(scope:&UiaPageRequest,role:i32,name:&str)->Result<Value>{
    use crate::engine::{Action,Plan};
    let action=Action::DesktopScopedSelectionObserve{scope:scope.clone(),role,name:name.into()};
    Plan{version:1,steps:vec![action]}.validate()?;
    root_check(&scope.window)?;
    let(p,created)=process(scope.window.pid)?;
    ensure!(created==scope.process_created,"stale selection scope process");
    let result=selection_observe(&scope.window,role,name)?;
    root_check(&scope.window)?;
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"selection scope process exited");
    ensure!(result["action"]["target"]["process_created"].as_u64()==Some(created),"selection scope changed");
    Ok(result)
}


pub fn visual_resolve(req:&crate::visual_grounding::VisualResolveRequest)->Result<Value>{
    use anyhow::Context;
    req.validate()?;
    let v=visual_ground(&crate::visual_grounding::VisualGroundRequest{
        window:req.window.clone(),process_created:req.process_created,query:req.query.clone(),native_target:None,region:None})?;
    ensure!(v["verified"]==true&&v["authorization"]=="proposal_only"&&v["whole_frame_examined"]==true&&v["input_dispatched"]==false&&v["candidates"].as_array().is_some_and(|a|a.len()==1),"visual disambiguation requires one whole-frame phrase");
    let x=i32::try_from(v["physical_point"]["x"].as_i64().context("missing visual x")?)?;
    let y=i32::try_from(v["physical_point"]["y"].as_i64().context("missing visual y")?)?;
    let mut matched=None;
    for t in &req.targets{
        match hit(t,x,y){
            Ok(_)=>{ensure!(matched.is_none(),"multiple native candidates match visual phrase");matched=Some(t);},
            Err(err)=>{
                // These are geometric/nonmatching identity observations,
                // not stale, protected, scope, provider or transport errors.
                // All other failures remain terminal.
                ensure!(matches!(err.to_string().as_str(),
                    "UIA hit verification: point outside live target bounds"|
                    "UIA hit verification: point resolves to a different actionable element"|
                    "UIA hit verification: point does not identify the approved control"),"{err}");
            }
        }
    }
    let t=matched.context("visual phrase matches no approved native candidate")?;
    hit(t,x,y)?;
    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,"native_hit_verified":true,"whole_frame_examined":true,"executable_target":false,"candidate_count":req.targets.len(),"target":t}))
}
