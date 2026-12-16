//! Native COM adapter, with typed request validation in Rust.
#![cfg(windows)]
use anyhow::{ensure,Result};
use serde_json::{json,Value};
use crate::semantic::{Window,UiaTarget};
use crate::windows_edit::{root_check,process,hwnd};
use std::{ffi::c_char,os::windows::io::AsRawHandle};
#[repr(C)]
#[derive(Clone)]
struct Node{runtime:[i32;32],n:i32,role:i32,flags:i32,name:[u16;257],id:[u16;257],value:[u16;2049]}
extern "C"{
    fn od_surface_invoke(root:usize,pid:u32,x:i32,y:i32,witness:*const Node,expected:*const u16,after:*const u16,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64)->*const c_char;
    fn od_uia_bind_vision(root:usize,pid:u32,x:i32,y:i32,out:*mut Node)->*const c_char;
    fn od_uia_observe(root:usize,pid:u32,out:*mut Node,cap:u32,count:*mut u32)->*const c_char;
    fn od_uia_change(root:usize,pid:u32,target:*const Node,op:i32,expected:*const u16,value:*const u16,postcondition:*const u16,witness:*const Node,dispatch:*mut u64,prepare:*mut u64,verify:*mut u64,visual_hit:i32,x:i32,y:i32)->*const c_char;
}
#[link(name="kernel32")]extern "system"{fn WaitForSingleObject(h:*mut std::ffi::c_void,ms:u32)->u32;}
fn empty()->Node{Node{runtime:[0;32],n:0,role:0,flags:0,name:[0;257],id:[0;257],value:[0;2049]}}
fn text(v:&[u16])->Result<String>{let end=v.iter().position(|x|*x==0).ok_or_else(||anyhow::anyhow!("UIA unterminated text"))?;Ok(String::from_utf16(&v[..end])?)}
fn target_node(t:&UiaTarget)->Result<Node>{t.validate()?;let mut n=empty();n.n=t.runtime.len() as i32;n.runtime[..t.runtime.len()].copy_from_slice(&t.runtime);n.role=t.role;for (i,x) in t.name.encode_utf16().enumerate(){n.name[i]=x;}for(i,x)in t.automation_id.encode_utf16().enumerate(){n.id[i]=x;}Ok(n)}
fn check(p:*const c_char)->Result<()>{if !p.is_null(){let m=unsafe{std::ffi::CStr::from_ptr(p)}.to_string_lossy();anyhow::bail!("{}",m);}Ok(())}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
pub fn observe(root:&Window)->Result<Value>{
    root_check(root)?;let(p,created)=process(root.pid)?;let mut nodes=vec![empty();64];let mut count=0;
    check(unsafe{od_uia_observe(hwnd(root.handle)? as usize,root.pid,nodes.as_mut_ptr(),64,&mut count)})?;
    ensure!(count<=64,"UIA node count");let mut out=Vec::new();
    for n in &nodes[..count as usize]{
        ensure!((1..=32).contains(&n.n),"UIA runtime ID length");
        let t=UiaTarget{root:root.clone(),process_created:created,runtime:n.runtime[..n.n as usize].to_vec(),role:n.role,name:text(&n.name)?,automation_id:text(&n.id)?};
        t.validate()?;
        out.push(json!({"target":t,"value":if n.flags&46!=0{Some(text(&n.value)?)}else{None},"set_value":n.flags&2!=0,"toggle":n.flags&4!=0,"invoke":n.flags&16!=0,"select":n.flags&32!=0}));
    }
    root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"UIA target exited");
    Ok(json!({"verified":true,"adapter":"native_uia","process_created":created,"controls":out}))
}
pub fn change(t:&UiaTarget,op:i32,expected:&str,value:&str,witness:Option<&UiaTarget>)->Result<Value>{
    change_verified(t,op,expected,value,value,witness)
}
pub fn change_verified(t:&UiaTarget,op:i32,expected:&str,value:&str,postcondition:&str,witness:Option<&UiaTarget>)->Result<Value>{
    change_with_hit(t,op,expected,value,postcondition,witness,None)
}
fn change_with_hit(t:&UiaTarget,op:i32,expected:&str,value:&str,postcondition:&str,witness:Option<&UiaTarget>,point:Option<(i32,i32)>)->Result<Value>{
    crate::semantic::validate_uia_change(expected,postcondition)?;ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"invalid input");let n=target_node(t)?;
    root_check(&t.root)?;let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale UIA process");
    let witness=witness.map(|w|{ensure!(w.root==t.root&&w.process_created==created&&w.runtime!=t.runtime,"invalid UIA witness");target_node(w)}).transpose()?;
    let old=wide(expected);let new=wide(value);let after=wide(postcondition);let mut dispatch=0;let mut prepare=0;let mut verify=0;
    check(unsafe{od_uia_change(hwnd(t.root.handle)? as usize,t.root.pid,&n,op,old.as_ptr(),new.as_ptr(),after.as_ptr(),witness.as_ref().map_or(std::ptr::null(),|w|w as *const Node),&mut dispatch,&mut prepare,&mut verify,if point.is_some(){1}else{0},point.map_or(0,|p|p.0),point.map_or(0,|p|p.1))})?;
    root_check(&t.root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"UIA target exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"native_uia","dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify,"value":postcondition}))
}

/// Re-capture the whole approved window, require one exact OCR candidate,
/// independently bind its live point to the approved native control, then
/// use the existing typed invoke and witness verification. A failed
/// postcondition is an uncertain outcome, never a reason to replay.
pub fn visual_invoke(req:&crate::visual_grounding::VisualInvokeRequest)->Result<Value>{
    use anyhow::Context;
    req.validate()?;
    let obs=visual_ground(&req.ground())?;
    ensure!(obs["verified"]==true&&obs["whole_frame_examined"]==true&&obs["status"]=="unique_proposal_requires_review"&&obs["candidates"].as_array().is_some_and(|a|a.len()==1),"visual invoke requires unique whole-frame observation");
    let point=&obs["physical_point"];
    let coord=|k:&str|->Result<i32>{
        let v=point[k].as_i64().filter(|v|(-131072..=131072).contains(v)).context("invalid visual point")?;
        Ok(v as i32)
    };
    let x=coord("x")?;let y=coord("y")?;
    let mut result=change_with_hit(&req.target,3,&req.expected,&req.value,&req.value,Some(&req.witness),Some((x,y)))?;
    result["adapter"]=json!("visual_grounded_native_invoke");
    result["native_hit_verified"]=json!(true);
    result["witness_verified"]=json!(true);
    result["input_dispatched"]=json!(true);
    result["coordinate_input_dispatched"]=json!(false);
    result["capture_us"]=obs["capture_us"].clone();
    result["perception_us"]=obs["perception_us"].clone();
    Ok(result)
}

// Ported scoped observation-only OCR from G4 e6be936ecf1daed43bf32dd3af015d2b73153921.
#[cfg(not(feature="visual-ocr"))]
pub fn visual_ground(_:&crate::visual_grounding::VisualGroundRequest)->Result<Value>{
    anyhow::bail!("local visual OCR feature unavailable")
}
#[cfg(feature="visual-ocr")]
pub fn visual_ground(req:&crate::visual_grounding::VisualGroundRequest)->Result<Value>{
    use anyhow::Context;
    use crate::visual_grounding::{Line,Word,RegionInput};
    #[repr(C)]
    #[derive(Clone)]
    struct RawWord{line:u32,x:u32,y:u32,w:u32,h:u32,text:[u16;257]}
    #[repr(C)]
    #[derive(Default)]
    struct Info{x:i32,y:i32,w:u32,h:u32,count:u32,capture_us:u64,ocr_us:u64,graphics_reused:u32,ocr_reused:u32,crop_x:u32,crop_y:u32,crop_w:u32,crop_h:u32}
    extern "C"{fn od_visual_ocr(handle:usize,pid:u32,crop_x:u32,crop_y:u32,crop_w:u32,crop_h:u32,words:*mut RawWord,cap:u32,info:*mut Info)->*const std::ffi::c_char;}
    req.validate()?;root_check(&req.window)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale visual process");
    let start=std::time::Instant::now();
    let mut raw=vec![RawWord{line:0,x:0,y:0,w:0,h:0,text:[0;257]};512];
    let mut info=Info::default();
    let crop=req.region.unwrap_or(RegionInput{x:0,y:0,width:0,height:0});
    check(unsafe{od_visual_ocr(hwnd(req.window.handle)? as usize,req.window.pid,crop.x,crop.y,crop.width,crop.height,raw.as_mut_ptr(),raw.len() as u32,&mut info)})?;
    root_check(&req.window)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual process exited");
    ensure!(info.count as usize<=raw.len(),"visual word count invalid");
    let observed_region=RegionInput{x:info.crop_x,y:info.crop_y,width:info.crop_w,height:info.crop_h};observed_region.validate(info.w,info.h)?;
    let whole_frame=info.crop_x==0&&info.crop_y==0&&info.crop_w==info.w&&info.crop_h==info.h;
    ensure!(req.region.is_none_or(|r|r==observed_region),"visual crop mismatch");
    let mut lines:Vec<Line>=Vec::new();
    let mut prior=None;
    for w in &raw[..info.count as usize]{
        ensure!(w.line<128&&prior.is_none_or(|v|v<=w.line),"invalid OCR line ordering");
        while lines.len()<=w.line as usize{lines.push(Line{words:Vec::new()});}
        lines[w.line as usize].words.push(Word{text:text(&w.text)?,bounds:RegionInput{x:w.x,y:w.y,width:w.w,height:w.h}});
        prior=Some(w.line);
    }
    let begin=std::time::Instant::now();
    let grounding=crate::visual_grounding::ground_text(info.w,info.h,&lines,&req.query)?;
    let grounding_us=begin.elapsed().as_micros();
    // Never emit full recognized text. All visual-only boxes remain proposals.
    let mut point=None;
    let fused=false;
    if grounding.candidates.len()==1{
        let r=grounding.candidates[0];
        let x=info.x.checked_add((r.x+r.width/2) as i32).context("visual x overflow")?;
        let y=info.y.checked_add((r.y+r.height/2) as i32).context("visual y overflow")?;
        ensure!((-131072..=131072).contains(&x)&&(-131072..=131072).contains(&y),"visual coordinate budget");
        point=Some(json!({"x":x,"y":y}));
    }
    root_check(&req.window)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"visual process exited");
    Ok(json!({"verified":true,"adapter":"wgc_local_ocr","authorization":"proposal_only","status":if !whole_frame&&grounding.candidates.len()==1{"unique_in_region_requires_review"}else{grounding.status},
        "candidates":grounding.candidates,"physical_point":point,"native_hit_verified":fused,
        "source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},"coordinate_space":"frame_pixels",
        "capture_us":info.capture_us,"perception_us":info.ocr_us+grounding_us as u64,"observation_us":start.elapsed().as_micros(),
        "graphics_reused":info.graphics_reused==1,"ocr_reused":info.ocr_reused==1,
        "observed_region":observed_region,"whole_frame_examined":whole_frame,"global_uniqueness_verified":false,
        "input_dispatched":false,"executable_target":false,"transcript_returned":false,"qualification":false}))
}


#[cfg(not(feature="visual-ocr"))]
pub fn visual_model_image(_:&crate::visual_model::ImageRequest)->Result<Value>{anyhow::bail!("local visual feature unavailable")}
#[cfg(feature="visual-ocr")]
pub fn visual_model_image(req:&crate::visual_model::ImageRequest)->Result<Value>{
    use crate::visual_grounding::RegionInput;
    #[repr(C)]#[derive(Default)]
    struct Info{x:i32,y:i32,w:u32,h:u32,cx:u32,cy:u32,cw:u32,ch:u32,capture_us:u64}
    extern "C"{fn od_visual_reference(handle:usize,pid:u32,cx:u32,cy:u32,cw:u32,ch:u32,out:*mut u8,capacity:usize,info:*mut Info)->*const c_char;}
    req.validate()?;root_check(&req.window)?;
    let(p,created)=process(req.window.pid)?;ensure!(created==req.process_created,"stale model image process");
    let crop=req.region.unwrap_or(RegionInput{x:0,y:0,width:0,height:0});
    let cap=if req.region.is_some(){(u64::from(crop.width)*u64::from(crop.height)).min(crate::visual_delta::MAX_PIXELS as u64) as usize*4}else{crate::visual_delta::MAX_PIXELS*4};
    let mut pixels=vec![0u8;cap];let mut info=Info::default();
    check(unsafe{od_visual_reference(hwnd(req.window.handle)? as usize,req.window.pid,crop.x,crop.y,crop.width,crop.height,pixels.as_mut_ptr(),pixels.len(),&mut info)})?;
    root_check(&req.window)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"model image process exited");
    let observed=RegionInput{x:info.cx,y:info.cy,width:info.cw,height:info.ch};observed.validate(info.w,info.h)?;
    ensure!(req.region.is_none_or(|r|r==observed),"model image crop mismatch");
    let len=u64::from(info.cw)*u64::from(info.ch)*4;ensure!(len<=pixels.len() as u64,"model image overflow");
    let image=crate::visual_model::encode(info.cw,info.ch,&pixels[..len as usize])?;
    root_check(&req.window)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"model image process exited");
    Ok(json!({"verified":true,"authorization":"local_observation_only","adapter":"wgc_model_image",
        "image":image,"source":{"x":info.x,"y":info.y,"width":info.w,"height":info.h},
        "observed_region":observed,"capture_us":info.capture_us,"input_dispatched":false,
        "raw_frame_files_retained":0,"qualification":false}))
}


pub fn bind_vision(e:&crate::visual_model::VisionEvidence)->Result<Value>{
    let(x,y)=e.point()?;
    e.verify_capture(&visual_model_image(&e.capture)?)?;
    let root=&e.capture.window;
    root_check(root)?;let(p,created)=process(root.pid)?;ensure!(created==e.capture.process_created,"stale vision process");
    let mut n=empty();
    check(unsafe{od_uia_bind_vision(hwnd(root.handle)? as usize,root.pid,x,y,&mut n)})?;
    ensure!((1..=32).contains(&n.n)&&n.flags&16!=0,"invalid vision binding");
    let target=UiaTarget{root:root.clone(),process_created:created,runtime:n.runtime[..n.n as usize].to_vec(),role:n.role,name:text(&n.name)?,automation_id:text(&n.id)?};
    target.validate()?;
    root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"vision target exited");
    Ok(json!({"verified":true,"target":target,"native_hit_verified":true,"input_dispatched":false,"authorization":"proposal_only"}))
}
pub fn invoke_vision(r:&crate::visual_model::VisionInvoke)->Result<Value>{
    r.validate()?;
    // Re-capture after human consent, then repeat the native hit verification
    // inside the existing typed invoke immediately before dispatch.
    r.evidence.verify_capture(&visual_model_image(&r.evidence.capture)?)?;
    let point=r.evidence.point()?;
    let mut result=change_with_hit(&r.target,3,&r.expected,&r.value,&r.value,Some(&r.witness),Some(point))?;
    result["adapter"]=json!("multimodal_grounded_native_invoke");
    result["native_hit_verified"]=json!(true);result["witness_verified"]=json!(true);
    result["input_dispatched"]=json!(true);result["coordinate_input_dispatched"]=json!(false);
    Ok(result)
}

pub fn invoke_surface(r:&crate::visual_model::SurfaceInvoke)->Result<Value>{
    r.validate()?;
    r.evidence.verify_capture(&visual_model_image(&r.evidence.capture)?)?;
    let(x,y)=r.evidence.point()?;
    let root=&r.evidence.capture.window;
    root_check(root)?;let(p,created)=process(root.pid)?;ensure!(created==r.evidence.capture.process_created,"stale surface process");
    let witness=target_node(&r.witness)?;
    let expected=wide(&r.expected);let after=wide(&r.value);
    let(mut dispatch,mut prepare,mut verify)=(0,0,0);
    check(unsafe{od_surface_invoke(hwnd(root.handle)? as usize,root.pid,x,y,&witness,expected.as_ptr(),after.as_ptr(),&mut dispatch,&mut prepare,&mut verify)})?;
    root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"surface process exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"scoped_root_client_surface","witness_verified":true,"root_hit_verified":true,"input_dispatched":true,"coordinate_input_dispatched":true,"global_input_dispatched":false,"dispatch_us":dispatch,"prepare_us":prepare,"verify_us":verify}))
}
