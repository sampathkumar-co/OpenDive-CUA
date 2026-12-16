//! Interactive trusted desktop broker. No model, workspace writes or implicit
//! approval. A single bounded stdin reader owns framing and consent replies.
use anyhow::{ensure,Result,Context};
use crate::{engine::{Action,Plan,Cancel,MAX_STEPS},policy::{Mode,Policy},worker::PersistentDesktop};
use std::{io::{self,BufRead,Read,Write},sync::mpsc,time::{Duration,Instant}};
pub fn cli()->Result<()>{
    let args:Vec<_>=std::env::args().skip(2).collect();
    let goals=args==["--execute","--trusted-desktop-session","--goals"];
    ensure!(goals||args==["--execute","--trusted-desktop-session"],"explicit trusted desktop session required");
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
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
    if goals{emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS,"structured_goals":true,"ordered_workflows":true,"max_workflow_goals":8,"pinned_grid_read_series":true,"max_grid_series_cells":8}))?;}
    else{emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS}))?;}
    let steps=std::cell::Cell::new(0usize);
    let mut execute=|a:&Action|->Result<serde_json::Value>{
        let step=steps.get()+1;
        ensure!(step<=MAX_STEPS,"session action budget exhausted");steps.set(step);
        ensure!(a.desktop(),"only desktop actions allowed");
        policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
        emit(serde_json::json!({"approval_required":true,"step":step,"action":a}))?;
        let answer=read(128)?.context("approval input closed")?;
        ensure!(std::str::from_utf8(&answer)?.trim()=="y","action declined");
        cancel.check()?;
        let start=Instant::now();
        if worker.is_none(){worker=Some(PersistentDesktop::start(policy,&cancel)?);}
        let result=worker.as_mut().unwrap().action(a,policy,&cancel);
        cancel.check()?;
        match result{
            Ok(v)=>{emit(serde_json::json!({"ok":true,"step":step,"micros":start.elapsed().as_micros(),"observation":v}))?;Ok(v)},
            Err(e)=>{emit(serde_json::json!({"ok":false,"step":step,"error":e.to_string()}))?;Err(e)}
        }
    };
    // Separate opt-in framing. Existing clients retain the same protocol.
    #[derive(serde::Deserialize)]
    #[serde(tag="request",rename_all="snake_case",deny_unknown_fields)]
    enum Frame{Action{action:Action},Goal{goal:crate::desktop_goal::Goal},Workflow{workflow:crate::desktop_goal::Workflow},GridReadSeries{series:crate::desktop_goal::GridReadSeries},DocumentRead{scope:crate::semantic::DocumentCandidatesRequest},DocumentReplace{scope:crate::semantic::DocumentCandidatesRequest,value:String,allow_format_loss:bool}}
    for _ in 0..MAX_STEPS{
        let Some(raw)=read(262144)? else{return Ok(())};
        if !goals{execute(&serde_json::from_slice(&raw)?)?;continue;}
        let result=match serde_json::from_slice::<Frame>(&raw)?{
            Frame::Action{action}=>{execute(&action)?;continue},
            Frame::Goal{goal}=>crate::desktop_goal::run(&goal,&mut execute),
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
