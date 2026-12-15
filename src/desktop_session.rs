//! Interactive trusted desktop broker. No model, workspace writes or implicit
//! approval. A single bounded stdin reader owns framing and consent replies.
use anyhow::{ensure,Result,Context};
use crate::{engine::{Action,Plan,Cancel,MAX_STEPS},policy::{Mode,Policy},worker::PersistentDesktop};
use std::{io::{self,BufRead,Read,Write},sync::mpsc,time::{Duration,Instant}};
pub fn cli()->Result<()>{
    let args:Vec<_>=std::env::args().skip(2).collect();
    ensure!(args==["--execute","--trusted-desktop-session"],"explicit trusted desktop session required");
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
    emit(serde_json::json!({"ready":true,"max_actions":MAX_STEPS}))?;
    for step in 1..=MAX_STEPS{
        let Some(raw)=read(262144)? else{return Ok(())};
        let a:Action=serde_json::from_slice(&raw)?;
        ensure!(a.desktop(),"only desktop actions allowed");
        policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
        emit(serde_json::json!({"approval_required":true,"step":step,"action":a}))?;
        let answer=read(128)?.context("approval input closed")?;
        ensure!(std::str::from_utf8(&answer)?.trim()=="y","action declined");
        cancel.check()?;
        let start=Instant::now();
        if worker.is_none(){worker=Some(PersistentDesktop::start(policy,&cancel)?);}
        let result=worker.as_mut().unwrap().action(&a,policy,&cancel);
        cancel.check()?;
        match result{
            Ok(v)=>emit(serde_json::json!({"ok":true,"step":step,"micros":start.elapsed().as_micros(),"observation":v}))?,
            Err(e)=>{emit(serde_json::json!({"ok":false,"step":step,"error":e.to_string()}))?;return Err(e)}
        }
    }
    Ok(())
}
