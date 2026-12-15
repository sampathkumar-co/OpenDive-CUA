use anyhow::{ensure,Result};
use opendive::{desktop::NativeDesktop,engine::{Cancel,Engine,Plan},memory::{Memory,BUDGET},planner,workspace::Workspace};
use std::{env,io::{self,BufRead,Read,Write},path::PathBuf,sync::mpsc,time::Duration};
// The main thread must be able to stop even if the user never presses Enter.
fn read_approval(cancel: &Cancel) -> Result<bool> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("opendive-approval-input".into()).spawn(move || {
        let mut line = Vec::new();
        let result = io::stdin().lock().take(64).read_until(b'\n', &mut line).map(|_| {
            line.ends_with(b"\n") && std::str::from_utf8(&line).is_ok_and(|s| s.trim() == "y")
        });
        let _ = tx.send(result);
    })?;
    loop {
        cancel.check()?;
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(answer) => { cancel.check()?; return Ok(answer?); }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("approval input unavailable"),
        }
    }
}

fn main()->Result<()>{
    let mut args=env::args().skip(1);
    let root=PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("usage: opendive WORKSPACE [--execute] [--cloud] [--desktop] [--cache DIR] (--intent TEXT | --plan FILE)"))?);
    let mut execute=false;let mut cloud=false;let mut desktop=false;let mut cache=None;let mut intent=None;let mut plan_path=None;
    while let Some(a)=args.next(){match a.as_str(){
        "--execute"=>execute=true,"--cloud"=>cloud=true,"--desktop"=>desktop=true,
        "--cache"=>cache=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing cache directory"))?)),
        "--intent"=>intent=Some(args.next().ok_or_else(||anyhow::anyhow!("missing intent"))?),
        "--plan"=>plan_path=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing plan file"))?)),
        _=>anyhow::bail!("unknown option: {a}"),
    }}
    ensure!(intent.is_some()!=plan_path.is_some(),"choose exactly one input");
    let workspace=Workspace::open(&root)?;
    let direct=intent.as_deref().and_then(planner::offline);
    let memory=if direct.is_some() || plan_path.is_some() { None } else { cache.as_deref().map(|p|Memory::open(p,BUDGET)).transpose()? };
    let mut source="explicit";
    let plan=if let Some(path)=plan_path{
        use std::io::Read;
        let mut b=Vec::new();std::fs::File::open(path)?.take(262145).read_to_end(&mut b)?;
        ensure!(b.len()<=262144,"plan file too large");serde_json::from_slice::<Plan>(&b)?
    }else{
        let i=intent.as_deref().unwrap();
        if let Some(p)=direct{source="offline";p}
        else if let Some(p)=memory.as_ref().map(|m|m.recall(i,workspace.root())).transpose()?.flatten(){source="cache";p}
        else{ensure!(cloud,"unknown offline intent; cloud requires explicit --cloud");source="cloud";planner::cloud(i)?}
    };
    plan.validate()?;
    println!("{}",serde_json::json!({"source":source,"plan":plan,"execute":execute}));
    if !execute{return Ok(());}
    let cancel=Cancel::default();let c=cancel.clone();ctrlc::set_handler(move||c.stop())?;
    let approval_cancel = cancel.clone();
    let mut engine=Engine{workspace,desktop:NativeDesktop,allow_desktop:desktop,cancel};
    engine.run(&plan,|a|{
        eprintln!("Approve exact action? {} [y/N]",serde_json::to_string(a)?);io::stderr().flush()?;
        read_approval(&approval_cancel)
    },|e|println!("{}",serde_json::to_string(&e).expect("serializable event")))?;
    if let (Some(m),Some(i))=(memory.as_ref(),intent.as_deref()){
        let stored=m.remember_verified(i,engine.workspace.root(),&plan)?;
        let (entries,bytes)=m.stats()?;println!("{}",serde_json::json!({"learned":stored,"entries":entries,"bytes":bytes}));
    }
    Ok(())
}
