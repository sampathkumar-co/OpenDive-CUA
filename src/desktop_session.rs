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
    let visual_model=args==["--execute","--trusted-desktop-session","--goals","--visual-model"]||args==["--execute","--trusted-desktop-session","--goals","--visual-model","--visual-input"];
    let offline=args==["--execute","--trusted-desktop-session","--goals","--local-visual-model"]||args==["--execute","--trusted-desktop-session","--goals","--local-visual-model","--visual-input"];
    let mut local=if offline{Some(crate::visual_local::Session::configured()?)}else{None};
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
    let capabilities=local.as_mut().map(|session|session.capabilities(&cancel)).transpose()?;
    if goals{emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS,"structured_goals":true,"foreground_keys":foreground_keys,"visual_confirmed_goals":cfg!(feature="visual-ocr"),"selective_visual_goals":cfg!(feature="visual-ocr"),"auto_invoke_goals":visual_input&&cfg!(feature="visual-ocr"),"ordered_workflows":true,"max_workflow_goals":8,"pinned_grid_read_series":true,"max_grid_series_cells":8,"visual_model_enabled":visual_model,"offline_model":capabilities,"visual_client_input_enabled":visual_input&&cfg!(feature="visual-ocr")}))?;}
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
    enum Frame{VisualControlGoal{goal:crate::visual_controls::Goal},IconGoal{goal:crate::visual_reference::icon::Goal},
        CrossWindowDrag{drag:cross_window::Drag},
        KeyboardFocus{scope:foreground_keys::Scope},
        KeyboardStroke{stroke:foreground_keys::Stroke},
        VisualModel{ground:crate::visual_model::GroundRequest,#[serde(default)] witness:Option<String>,#[serde(default)] native:Option<crate::desktop_goal::Goal>},Action{action:Action},Goal{goal:crate::desktop_goal::Goal},VisualGoal{goal:crate::desktop_goal::Goal,phrase:String},AssistedGoal{goal:crate::desktop_goal::Goal,phrase:String},AutoInvoke{goal:crate::desktop_goal::Goal,phrase:String},Workflow{workflow:crate::desktop_goal::Workflow},GridReadSeries{series:crate::desktop_goal::GridReadSeries},DocumentRead{scope:crate::semantic::DocumentCandidatesRequest},DocumentReplace{scope:crate::semantic::DocumentCandidatesRequest,value:String,allow_format_loss:bool}}
    for _ in 0..MAX_STEPS{
        let Some(raw)=read(262144)? else{return Ok(())};
        if enabled && matches!(raw.as_slice(),b"revoke\n"|b"revoke\r\n"){
            grants.borrow_mut().revoke();
            if let Some(session)=local.as_mut(){session.clear();}
            emit(serde_json::json!({"permissions_revoked":true}))?;
            continue;
        }
        if !goals{let action:Action=serde_json::from_slice(&raw)?;ensure!(!matches!(action,Action::DesktopVisualModelImage{..}),"use explicit visual model request");execute(&action)?;continue;}
        let result=match serde_json::from_slice::<Frame>(&raw)?{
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
            Frame::VisualModel{ground:request,witness,native}=>(||->Result<serde_json::Value>{
                ensure!((offline||visual_model&&cfg!(feature="model"))&&cfg!(feature="visual-ocr"),"visual model session not enabled");
                request.validate()?;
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
                if let Some(info)=&capabilities{
                    ensure!(witness.is_none(),"offline model supports review only");
                    ensure!(info["runtime"]["can_attempt"]==true,"offline model dependencies or pinned cache unavailable");
                }
                if let Some(w)=&witness{
                    ensure!(visual_input&&request.capture.region.is_none(),"model client action requires explicit visual input and whole window");
                    crate::visual_grounding::VisualGroundRequest{window:request.capture.window.clone(),process_created:request.capture.process_created,query:w.clone(),native_target:None,region:None}.validate()?;
                }
                ensure!(steps.get()+if witness.is_some(){3}else{2}<=MAX_STEPS,"insufficient action budget");
                let captured=execute(&Action::DesktopVisualModelImage{request:request.capture.clone()})?;
                let frame=crate::visual_model::PerceptionFrame::from_capture(&request.capture,captured)?;
                let region=frame.region;
                let digest=frame.digest.clone();
                if let Some(session)=local.as_mut(){
                    steps.set(steps.get()+1);
                    let result=session.ground(&request,frame.source,region,&frame.image,witness,&cancel)?;
                    return frame.review(result,"local");
                }
                let model=crate::visual_model::model_name()?;
                let step=steps.get()+1;steps.set(step);
                emit(serde_json::json!({"approval_required":true,"step":step,"kind":"visual_model_upload","provider":"OpenAI","model":model,
                    "query":request.query,"source":frame.source,"observed_region":region,"image_sha256_base64":digest,"encoded_bytes":frame.image.png_base64.len(),
                    "notice":"Upload the approved window image to OpenAI; it may include sensitive visible content. No input will be executed."}))?;
                let answer=read(128)?.context("upload approval input closed")?;
                ensure!(std::str::from_utf8(&answer)?.trim()=="y","visual model upload declined");
                cancel.check()?;
                let mut response=crate::worker::visual_model(&model,&request.query,frame.image.clone(),policy,&cancel)?;
                cancel.check()?;
                let proposal:crate::visual_model::Proposal=serde_json::from_value(response["proposal"].clone())?;
                let candidate=proposal.map(region)?;
                response["candidate_frame_box"]=serde_json::to_value(candidate)?;
                response["authorization"]=serde_json::json!("proposal_only");
                response["source"]=serde_json::to_value(frame.source)?;
                response["image_sha256_base64"]=serde_json::json!(digest);
                response["input_dispatched"]=serde_json::json!(false);
                response["executable_target"]=serde_json::json!(false);
                response["task_outcome_verified"]=serde_json::json!(false);
                response["fresh_native_validation_required"]=serde_json::json!(true);
                response["visual_client_click_eligible"]=serde_json::json!(visual_input&&region.x==0&&region.y==0&&frame.source.width==region.width&&frame.source.height==region.height&&candidate.is_some());
                if let Some(w)=witness{
                    let source=frame.source;
                    let click=crate::visual_model::compile_client_click(&request.capture,source,region,digest,&proposal,w)?;
                    // User sees the model proposal before the distinct exact
                    // action approval. Upload consent never grants input.
                    emit(serde_json::json!({"model_grounding_proposal":true,"observation":response.clone()}))?;
                    let result=execute(&Action::DesktopVisualClick{request:click})?;
                    return Ok(serde_json::json!({"verified":true,"route":"model_grounded_visual_client","proposal":response,"result":result,"automatic_approval":false,"task_outcome_verified":false}));
                }
                frame.review(response,"authorized_remote")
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
