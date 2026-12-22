//! Interactive trusted desktop broker. No implicit model calls, workspace writes or
//! approval. A single bounded stdin reader owns framing and consent replies.
#[path="foreground_keys.rs"] mod foreground_keys;
#[path="cross_window.rs"] mod cross_window;
use anyhow::{ensure,Result,Context};
use crate::{engine::{Action,Plan,Cancel,MAX_STEPS},policy::{Mode,Policy},worker::PersistentDesktop};
use std::{io::{self,BufRead,Read,Write},sync::mpsc,time::{Duration,Instant}};
pub fn cli()->Result<()>{
    let mut args:Vec<_>=std::env::args().skip(2).collect();
    let enabled=args.last().is_some_and(|a|a=="--session-permissions");
    if enabled{args.pop();}
    let foreground_keys=args.last().is_some_and(|a|a=="--foreground-keys");
    if foreground_keys{args.pop();}
    let grants=std::cell::RefCell::new(crate::permissions::Session::default());
    // Preview-aware clients opt in to receiving exact PNG bytes on their private
    // broker channel. Existing supervised console clients keep their protocol.
    let visual_approval_preview=args.last().is_some_and(|a|a=="--visual-approval-preview");
    if visual_approval_preview{args.pop();}
    let visual_model=args==["--execute","--trusted-desktop-session","--goals","--visual-model"]||args==["--execute","--trusted-desktop-session","--goals","--visual-model","--visual-input"];
    ensure!(!visual_approval_preview||visual_model,"visual approval preview requires remote visual review");
    let offline=args==["--execute","--trusted-desktop-session","--goals","--local-visual-model"]||args==["--execute","--trusted-desktop-session","--goals","--local-visual-model","--visual-input"];
    let mut local=if offline{Some(crate::visual_local::Session::configured()?)}else{None};
    let remote=if visual_model&&cfg!(feature="model"){Some(crate::perception_provider::Settings::configured()?)}else{None};
    let visual_input=(offline&&args.last().is_some_and(|s|s=="--visual-input"))||args==["--execute","--trusted-desktop-session","--goals","--visual-input"]||args==["--execute","--trusted-desktop-session","--goals","--visual-model","--visual-input"];
    let goals=offline||visual_model||visual_input||args==["--execute","--trusted-desktop-session","--goals"];
    ensure!(!foreground_keys||goals,"keyboard requires structured goals");
    ensure!(goals||args==["--execute","--trusted-desktop-session"],"explicit trusted desktop session required");
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:visual_model,cache:false};
    let (tx,rx)=mpsc::sync_channel::<Result<Option<Vec<u8>>>>(0);
    let (request,next)=mpsc::sync_channel::<usize>(0);
    std::thread::Builder::new().name("desktop-session-input".into()).spawn(move||{
        let stdin=io::stdin();let mut r=stdin.lock();
        while let Ok(limit)=next.recv(){
            let mut b=Vec::new();
            let result=(||->Result<Option<Vec<u8>>>{
                let n=r.by_ref().take(limit as u64+1).read_until(b'\n',&mut b)?;
                if n==0{return Ok(None)}
                ensure!(b.len()<=limit&&b.last()==Some(&b'\n'),"invalid session frame");
                Ok(Some(b))
            })();
            let terminal=!matches!(&result,Ok(Some(_)));
            if tx.send(result).is_err()||terminal{break}
        }
    })?;
    let read=|limit:usize|->Result<Option<Vec<u8>>>{
        cancel.check()?;
        request.send(limit).context("session input closed")?;
        let start=Instant::now();
        loop{
            cancel.check()?;
            ensure!(start.elapsed()<Duration::from_secs(120),"session input deadline");
            match rx.recv_timeout(Duration::from_millis(20)){
                Ok(v)=>{cancel.check()?;return v},
                Err(mpsc::RecvTimeoutError::Timeout)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>anyhow::bail!("session input disconnected")
            }
        }
    };
    let emit=|v:serde_json::Value|->Result<()>{let mut out=io::stdout().lock();writeln!(out,"{}",v)?;out.flush()?;Ok(())};
    let mut worker=None;
    let mut tracker=crate::visual_tracking::Tracker::default();
    let mut remote_review=crate::visual_model::ReviewCache::default();
    let mut pending_vision=None;
    let mut semantics=crate::visual_semantics::Tracker::default();
    let capabilities=local.as_mut().map(|session|session.capabilities(&cancel)).transpose()?;
    if goals{emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS,"structured_goals":true,"foreground_keys":foreground_keys,"visual_confirmed_goals":cfg!(feature="visual-ocr"),"selective_visual_goals":cfg!(feature="visual-ocr"),"auto_invoke_goals":visual_input&&cfg!(feature="visual-ocr"),"ordered_workflows":true,"max_workflow_goals":8,"pinned_grid_read_series":true,"max_grid_series_cells":8,"visual_model_enabled":visual_model,"visual_model_acceptance":visual_input&&cfg!(feature="visual-ocr")&&(offline||remote.is_some()),"remote_model":remote.as_ref().map(|s|s.describe()).transpose()?,"offline_model":capabilities,"visual_client_input_enabled":visual_input&&cfg!(feature="visual-ocr"),"local_visual_tracking":cfg!(feature="visual-ocr"),"local_visual_feature_watch":cfg!(feature="visual-ocr"),"continuous_semantic_observation":cfg!(feature="visual-ocr"),"semantic_reflex":visual_input&&cfg!(feature="visual-ocr"),"remote_review_reuse":remote.is_some()&&cfg!(feature="visual-ocr")}))?;}
    else{emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS}))?;}
    let steps=std::cell::Cell::new(0usize);
    let mut execute=|a:&Action|->Result<serde_json::Value>{
        let step=steps.get()+1;
        ensure!(step<=MAX_STEPS,"session action budget exhausted");steps.set(step);
        ensure!(a.desktop(),"only desktop actions allowed");
        if matches!(a,Action::DesktopVisualClick{..}|Action::DesktopVisualScroll{..}|Action::DesktopVisualDrag{..}|Action::DesktopVisualType{..}|Action::DesktopVisualFrame{..}){ensure!(visual_input&&cfg!(feature="visual-ocr"),"explicit visual input session required");}
        policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
        let scope=if enabled{crate::permissions::desktop(a)}else{None};
        grants.borrow_mut().authorize(scope,step,a,&cancel,&emit,||read(128)?.context("approval input closed"))?;
        cancel.check()?;
        let start=Instant::now();
        if worker.is_none(){worker=Some(PersistentDesktop::start(policy,&cancel)?);}
        let result=worker.as_mut().unwrap().action(a,policy,&cancel);
        cancel.check()?;
        match result{
            Ok(v)=>{
                if matches!(a,Action::DesktopVisualModelImage{..}){
                    let mut summary=v.clone();if let Some(o)=summary.as_object_mut(){o.remove("image");}
                    emit(serde_json::json!({"ok":true,"step":step,"micros":start.elapsed().as_micros(),"observation":summary}))?;
                }else{emit(serde_json::json!({"ok":true,"step":step,"micros":start.elapsed().as_micros(),"observation":v}))?;}
                Ok(v)
            },
            Err(e)=>{emit(serde_json::json!({"ok":false,"step":step,"error":e.to_string()}))?;Err(e)}
        }
    };
    // Separate opt-in framing. Existing clients retain the same protocol.
    #[derive(serde::Deserialize)]
    #[serde(tag="request",rename_all="snake_case",deny_unknown_fields)]
    enum Frame{
        SemanticEnroll{goal:crate::visual_semantics::Enrollment},
        SemanticObserve{goal:crate::visual_semantics::Observe},
        SemanticReact{goal:crate::visual_semantics::Reflex},
        SemanticReview{id:String,query:String},
        VisualModelAccept{approval:crate::visual_model::VisionAcceptance},
        TrackEnroll{goal:crate::visual_tracking::Enrollment},
        TrackObserve,
        TrackActivate{goal:crate::visual_tracking::Activation},
        VisualControlGoal{goal:crate::visual_controls::Goal},IconGoal{goal:crate::visual_reference::icon::Goal},
        CrossWindowDrag{drag:cross_window::Drag},
        KeyboardFocus{scope:foreground_keys::Scope},
        KeyboardStroke{stroke:foreground_keys::Stroke},
        VisualModel{ground:crate::visual_model::GroundRequest,#[serde(default)] prepare_click:bool,#[serde(default)] reuse_review:bool,#[serde(default)] witness:Option<String>,#[serde(default)] native:Option<crate::desktop_goal::Goal>},Action{action:Action},Goal{goal:crate::desktop_goal::Goal},VisualGoal{goal:crate::desktop_goal::Goal,phrase:String},AssistedGoal{goal:crate::desktop_goal::Goal,phrase:String},AutoInvoke{goal:crate::desktop_goal::Goal,phrase:String},Workflow{workflow:crate::desktop_goal::Workflow},GridReadSeries{series:crate::desktop_goal::GridReadSeries},DocumentRead{scope:crate::semantic::DocumentCandidatesRequest},DocumentReplace{scope:crate::semantic::DocumentCandidatesRequest,value:String,allow_format_loss:bool}}
    for _ in 0..MAX_STEPS{
        let Some(raw)=read(262144)? else{return Ok(())};
        if enabled && matches!(raw.as_slice(),b"revoke\n"|b"revoke\r\n"){
            grants.borrow_mut().revoke();
            tracker.clear();
            pending_vision=None;
            semantics.clear();
            remote_review.clear();
            if let Some(session)=local.as_mut(){session.clear();}
            emit(serde_json::json!({"permissions_revoked":true}))?;
            continue;
        }
        if !goals{let action:Action=serde_json::from_slice(&raw)?;ensure!(!matches!(action,Action::DesktopVisualModelImage{..}),"use explicit visual model request");execute(&action)?;continue;}
        let frame=serde_json::from_slice::<Frame>(&raw)?;
        let review_continuation=matches!(&frame,Frame::SemanticReview{..});
        let frame=match frame{
            Frame::SemanticReview{id,query}=>Frame::VisualModel{
                ground:semantics.review_request(&id,query)?,prepare_click:false,reuse_review:false,witness:None,native:None,
            },
            otherwise=>otherwise,
        };
        if !matches!(&frame,Frame::TrackObserve|Frame::TrackActivate{..}){
            tracker.clear();
        }
        if !matches!(&frame,Frame::VisualModel{witness:None,native:None,..}){
            if let Some(session)=local.as_mut(){session.invalidate_review();}
        }
        if !matches!(&frame,Frame::VisualModel{reuse_review:true,witness:None,native:None,..}){
            remote_review.clear();
        }
        if !review_continuation&&!matches!(&frame,Frame::SemanticObserve{..}|Frame::SemanticReact{..}){
            semantics.clear();
        }
        if !matches!(&frame,Frame::VisualModelAccept{..}){pending_vision=None;}
        let semantic_controls=crate::visual_semantics::MAX_CONTROLS;
        let result=match frame{
            Frame::SemanticReview{..}=>unreachable!("semantic review routed before dispatch"),
            Frame::SemanticEnroll{goal}=>(||{
                ensure!(cfg!(feature="visual-ocr")&&steps.get()+1+semantic_controls<=MAX_STEPS,
                    "semantic enrollment requires visual capture and available observations");
                semantics.enroll(goal,&cancel,&mut execute)
            })(),
            Frame::SemanticObserve{goal}=>(||{
                ensure!(cfg!(feature="visual-ocr")&&steps.get()+2+semantic_controls<=MAX_STEPS,
                    "semantic observation requires visual capture and available observations");
                semantics.observe(goal,&cancel,&mut execute)
            })(),
            Frame::SemanticReact{goal}=>(||{
                ensure!(visual_input&&cfg!(feature="visual-ocr")&&steps.get()+4+semantic_controls<=MAX_STEPS,
                    "semantic reflex requires explicit visual input and available actions");
                semantics.react(goal,&cancel,&mut execute)
            })(),
            Frame::TrackEnroll{goal}=>(|| {
                ensure!(cfg!(feature="visual-ocr")&&steps.get()+2<=MAX_STEPS,
                    "local visual tracking requires the visual feature and two available actions");
                tracker.enroll(goal,&cancel,&mut execute)
            })(),
            Frame::TrackObserve=>(|| {
                ensure!(cfg!(feature="visual-ocr")&&steps.get()<MAX_STEPS,
                    "local visual tracking requires the visual feature and an available action");
                tracker.update(None,&cancel,&mut execute)
            })(),
            Frame::TrackActivate{goal}=>(|| {
                ensure!(visual_input&&cfg!(feature="visual-ocr")&&steps.get()+3<=MAX_STEPS,
                    "tracked activation requires explicit visual input and three available actions");
                tracker.update(Some(goal),&cancel,&mut execute)
            })(),
            Frame::CrossWindowDrag{drag}=>{
                ensure!(visual_input&&cfg!(feature="visual-ocr"),"explicit visual input session required");
                ensure!(steps.get()<MAX_STEPS,"session budget exhausted");
                steps.set(steps.get()+1);
                cross_window::run(&drag,&cancel,&emit,||read(128)?.context("approval input closed"))
            },
            Frame::KeyboardFocus{scope}=>{
                ensure!(foreground_keys&&steps.get()<MAX_STEPS,"keyboard disabled or budget exhausted");
                steps.set(steps.get()+1);
                emit(serde_json::json!({"approval_required":true,"step":steps.get(),"kind":"keyboard_focus","scope":scope}))?;
                ensure!(read(128)?.is_some_and(|b|b==b"y\n"||b==b"y\r\n"),"focus read declined");
                cancel.check()?;
                foreground_keys::run(&scope,None,&cancel)
            },
            Frame::KeyboardStroke{stroke}=>{
                ensure!(foreground_keys&&steps.get()<MAX_STEPS,"keyboard disabled or budget exhausted");
                steps.set(steps.get()+1);
                emit(serde_json::json!({"approval_required":true,"step":steps.get(),"kind":"keyboard_stroke","stroke":stroke,
                    "notice":"Global foreground input. A focus change may redirect input. Approve this exact chord only."}))?;
                ensure!(read(128)?.is_some_and(|b|b==b"y\n"||b==b"y\r\n"),"keyboard declined");
                cancel.check()?;
                foreground_keys::run(stroke.scope(),Some(&stroke),&cancel)
            },
            Frame::Action{action}=>{ensure!(!matches!(action,Action::DesktopVisualModelImage{..}),"use explicit visual model request");execute(&action)?;continue},
            Frame::VisualControlGoal{goal}=>{
                ensure!(visual_input&&cfg!(feature="visual-ocr")&&steps.get()+4<=MAX_STEPS,
                    "approved visual input session and four actions required");
                goal.run(&mut execute)
            },
            Frame::IconGoal{goal}=>{
                ensure!(visual_input&&cfg!(feature="visual-ocr")&&steps.get()+if goal.right_label.is_some(){3}else{2}<=MAX_STEPS,"approved visual input session and sufficient actions required");
                goal.run(&mut execute)
            },
            Frame::VisualModelAccept{approval}=>(||->Result<serde_json::Value>{
                ensure!(visual_input&&cfg!(feature="visual-ocr"),"explicit visual input session required");
                let proposal:crate::visual_model::PendingVisionClick=pending_vision.take()
                    .context("no pending visual proposal")?;
                let (result,_)=crate::visual_model::execute_review_click(proposal,approval,&mut execute)?;
                Ok(serde_json::json!({"route":"G4","accepted_model_review":true,"action_consumed":true,
                    "model_calls":0,"result":result}))
            })(),
            Frame::VisualModel{ground:request,prepare_click,reuse_review,witness,native}=>(||->Result<serde_json::Value>{
                ensure!((offline||visual_model&&cfg!(feature="model"))&&cfg!(feature="visual-ocr"),"visual model session not enabled");
                request.validate()?;
                ensure!(!prepare_click||visual_input&&!reuse_review&&witness.is_none()&&request.capture.region.is_none(),
                    "visual acceptance requires a fresh full-window review and visual input opt-in");
                ensure!(!reuse_review||remote.is_some()&&native.is_none()&&witness.is_none()&&request.capture.region.is_none(),
                    "remote review reuse requires an explicit full-window remote review");
                if let Some(native)=native{
                    ensure!(witness.is_none(),"selective model fallback supports proposals only");
                    ensure!(request.capture.window==native.scope.window &&
                        request.capture.process_created==native.scope.process_created &&
                        native.scope.path.is_empty() && native.scope.parent_runtime.is_empty() &&
                        native.scope.hosted.is_none() && request.capture.region.is_none(),"perception fallback scope mismatch");
                    match crate::desktop_goal::run(&native,&mut execute){
                        Ok(result)=>return Ok(serde_json::json!({"route":"G2","model_calls":0,"result":result})),
                        Err(error) if crate::desktop_goal::absent_before_mutation(&error)=>{},
                        Err(error)=>return Err(error),
                    }
                }
                ensure!(witness.is_none(),"model perception is review-only");
                if let Some(info)=&capabilities{
                    ensure!(info["runtime"]["can_attempt"]==true,"offline model dependencies or pinned cache unavailable");
                }
                ensure!(steps.get()+2<=MAX_STEPS,"insufficient action budget");
                let captured=execute(&Action::DesktopVisualModelImage{request:request.capture.clone()})?;
                let frame=crate::visual_model::PerceptionFrame::from_capture(&request.capture,captured)?;
                if let Some(session)=local.as_mut(){
                    steps.set(steps.get()+1);
                    let result=session.ground(&request,frame.source,frame.region,&frame.image,None,&cancel)?;
                    let mut result=frame.review(result,"local")?;
                    if prepare_click{
                        pending_vision=crate::visual_model::PendingVisionClick::from_review(&frame,&mut result,true,Instant::now())?;
                    }
                    return Ok(result);
                }
                if reuse_review{
                    cancel.check()?;
                    if let Some(review)=remote_review.get(&request,&frame,Instant::now())?{
                        return Ok(review);
                    }
                }
                let mut result=crate::perception_provider::review_remote(remote.as_ref().context("missing perception configuration")?,
                    &frame,&request.query,policy,&cancel,|mut approval,image|{
                        let step=steps.get()+1;
                        ensure!(step<=MAX_STEPS,"session action budget exhausted");
                        steps.set(step);
                        approval["approval_required"]=serde_json::json!(true);
                        approval["step"]=serde_json::json!(step);
                        approval["kind"]=serde_json::json!("visual_model_upload");
                        approval["provider"]=approval["destination"]["provider"].clone();
                        approval["model"]=approval["destination"]["model"].clone();
                        let digest=approval["transmitted_sha256_base64"].as_str()
                            .context("visual approval missing image digest")?.to_owned();
                        if visual_approval_preview{
                            approval["image_review"]=serde_json::json!({"image":image,"sha256_base64":digest});
                        }
                        emit(approval)?;
                        let answer=read(128)?.context("upload approval input closed")?;
                        let expected=if visual_approval_preview{format!("y {step} {digest}")}else{"y".into()};
                        ensure!(std::str::from_utf8(&answer)?.trim()==expected,"visual model upload declined");
                        Ok(())
                    })?;
                result["cache_hit"]=serde_json::json!(false);
                result["transmitted_this_request"]=serde_json::json!(true);
                if reuse_review{remote_review.store(&request,&frame,Instant::now(),&result);}
                if prepare_click{
                    pending_vision=crate::visual_model::PendingVisionClick::from_review(&frame,&mut result,false,Instant::now())?;
                }
                Ok(result)
            })(),
            Frame::Goal{goal}=>crate::desktop_goal::run(&goal,&mut execute),
            Frame::AutoInvoke{goal,phrase}=>(||->Result<serde_json::Value>{
                ensure!(visual_input&&cfg!(feature="visual-ocr"),"auto invoke requires explicit visual input");
                ensure!(steps.get()+3<=MAX_STEPS,"insufficient auto invoke action budget");
                crate::desktop_goal::run_auto_invoke(&goal,&phrase,&mut execute)
            })(),
            Frame::AssistedGoal{goal,phrase}=>(||->Result<serde_json::Value>{
                ensure!(cfg!(feature="visual-ocr"),"assisted goal requires local OCR feature");
                ensure!(steps.get()+3<=MAX_STEPS,"insufficient assisted goal action budget");
                crate::desktop_goal::run_assisted(&goal,&phrase,&mut execute)
            })(),
            Frame::VisualGoal{goal,phrase}=>(||->Result<serde_json::Value>{
                ensure!(cfg!(feature="visual-ocr"),"visual goal requires local OCR feature");
                ensure!(steps.get()+3<=MAX_STEPS,"insufficient visual goal action budget");
                crate::desktop_goal::run_visual(&goal,&phrase,&mut execute)
            })(),
            Frame::Workflow{workflow}=>(||->Result<serde_json::Value>{
                workflow.validate()?;
                ensure!(workflow.max_actions()<=MAX_STEPS-steps.get(),"insufficient remaining session action budget for workflow");
                crate::desktop_goal::run_workflow(&workflow,&mut execute)
            })(),
            Frame::GridReadSeries{series}=>(||->Result<serde_json::Value>{
                series.validate()?;
                ensure!(series.max_actions()<=MAX_STEPS-steps.get(),"insufficient remaining session action budget for grid series");
                crate::desktop_goal::read_grid_series(&series,&mut execute)
            })(),
            Frame::DocumentRead{scope}=>crate::desktop_goal::read_document(&scope,&mut execute),
            Frame::DocumentReplace{scope,value,allow_format_loss}=>crate::desktop_goal::replace_document(&scope,&value,allow_format_loss,&mut execute),
        };
        match result{
            Ok(v)=>emit(serde_json::json!({"goal_done":true,"ok":true,"observation":v}))?,
            Err(e)=>{emit(serde_json::json!({"goal_done":true,"ok":false,"error":format!("{e:#}")}))?;return Err(e)}
        }
    }
    Ok(())
}
