//! Bounded, cancellation-aware console consent for the one-shot CLI.
//! A blocked stdin reader may live until process exit; cancellation is terminal.
use anyhow::{ensure,Result};
use crate::engine::Cancel;
use std::{io::{self,BufRead,Read,Write},sync::mpsc,time::{Duration,Instant}};
const POLL:Duration=Duration::from_millis(20);
const DEADLINE:Duration=Duration::from_secs(120);
pub fn await_reply(rx:mpsc::Receiver<Result<bool>>,cancel:&Cancel,deadline:Duration)->Result<bool>{
    let start=Instant::now();
    loop {
        cancel.check()?;
        let remaining=deadline.saturating_sub(start.elapsed());
        ensure!(!remaining.is_zero(),"approval timed out");
        match rx.recv_timeout(remaining.min(POLL)){
            Ok(result)=>{cancel.check()?;return result;}
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>anyhow::bail!("approval input unavailable"),
        }
    }
}
struct Prompt{machine_id:Option<u64>}

impl Prompt{
    fn emit(prompt:&str)->Result<Self>{
        use std::sync::atomic::{AtomicU64,Ordering};
        static NEXT:AtomicU64=AtomicU64::new(1);
        let machine_id=if std::env::var_os("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Some(std::ffi::OsStr::new("1")){
            let id=NEXT.fetch_add(1,Ordering::Relaxed);
            eprintln!("OPENDIVE_APPROVAL {}",serde_json::json!({"id":id,"prompt":prompt}));
            Some(id)
        }else{
            eprintln!("{prompt} [y/N]");
            None
        };
        io::stderr().flush()?;
        Ok(Self{machine_id})
    }

    fn answer(self,line:&[u8])->Result<bool>{
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Reply{id:u64,allow:bool}
        if let Some(id)=self.machine_id{
            let reply:Reply=serde_json::from_slice(line)?;
            ensure!(reply.id==id,"stale operator approval response");
            Ok(reply.allow)
        }else{
            Ok(std::str::from_utf8(line)?.trim()=="y")
        }
    }
}

#[cfg(target_os="linux")]
pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    let prompt=Prompt::emit(prompt)?;
    let start=Instant::now();let mut line=Vec::with_capacity(128);
    // The one-shot CLI exclusively owns stdin. Poll and read at most one
    // byte at a time: no speculative read of a later action's approval.
    while line.len()<128{
        cancel.check()?;
        let remaining=DEADLINE.saturating_sub(start.elapsed());
        ensure!(!remaining.is_zero(),"approval timed out");
        let mut p=libc::pollfd{fd:libc::STDIN_FILENO,events:libc::POLLIN,revents:0};
        let ms=remaining.min(POLL).as_millis().max(1) as libc::c_int;
        let rc=unsafe{libc::poll(&mut p,1,ms)};
        if rc<0{
            let e=io::Error::last_os_error();
            if e.kind()==io::ErrorKind::Interrupted{continue;}
            return Err(e.into());
        }
        if rc==0{continue;}
        cancel.check()?;
        ensure!(p.revents & (libc::POLLERR|libc::POLLNVAL)==0,"approval input unavailable");
        let mut byte=0u8;
        let n=unsafe{libc::read(libc::STDIN_FILENO,(&mut byte as *mut u8).cast(),1)};
        if n<0{
            let e=io::Error::last_os_error();
            if matches!(e.kind(),io::ErrorKind::Interrupted|io::ErrorKind::WouldBlock){continue;}
            return Err(e.into());
        }
        ensure!(n==1,"approval input incomplete or too long");
        line.push(byte);
        if byte==b'\n'{cancel.check()?;return prompt.answer(&line);}
    }
    anyhow::bail!("approval input incomplete or too long")
}
#[cfg(not(target_os="linux"))]
pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    let prompt=Prompt::emit(prompt)?;
    let (tx,rx)=mpsc::sync_channel(1);
    let reader=std::thread::Builder::new().name("approval-reader".into()).spawn(move||{
        let result=(||->Result<bool>{
            let stdin=io::stdin();
            let mut reader=stdin.lock().take(128);
            let mut line=Vec::new();
            reader.read_until(b'\n',&mut line)?;
            // Never accept a truncated or unterminated confirmation.
            ensure!(line.last()==Some(&b'\n'),"approval input incomplete or too long");
            prompt.answer(&line)
        })();
        let _=tx.send(result);
    })?;
    let result=await_reply(rx,cancel,DEADLINE);
    if result.is_ok(){reader.join().map_err(|_|anyhow::anyhow!("approval reader panicked"))?;}
    result
}

/// Serialize for terminal display, not for the machine-readable event stream.
/// JSON already escapes ASCII controls; additionally escape terminal C1 and
/// bidi formatting controls. The displayed JSON still round-trips exactly.
pub fn display_json<T:serde::Serialize+?Sized>(value:&T)->Result<String>{
    let json=serde_json::to_string(value)?;
    let mut out=String::new();
    for c in json.chars(){
        if c.is_control()||matches!(c,'\u{061C}'|'\u{200E}'|'\u{200F}'|'\u{202A}'..='\u{202E}'|'\u{2066}'..='\u{2069}'){
            use std::fmt::Write as _;
            write!(&mut out,"\\u{:04x}",c as u32)?;
        }else{out.push(c);}
    }
    Ok(out)
}

/// Large create requests require a deliberate review followed by fresh
/// exact-action consent. Neither summary nor the first answer authorizes
/// dispatch. The CLI JSON plan on stdout is unchanged for existing clients.
pub fn consent_action(action:&crate::engine::Action,cancel:&Cancel)->Result<bool>{
    use crate::engine::Action;
    if let Action::Create{path,text}=action{
        if text.chars().count()>200{
            use sha2::{Digest,Sha256};
            let digest=format!("{:x}",Sha256::digest(text.as_bytes()));
            let path=display_json(path)?;
            if !consent(&format!("Review full create payload? path={path}, bytes={}, sha256={digest}",text.len()),cancel)?{
                return Ok(false);
            }
            // JSON string chunks concatenate to the exact proposed text.
            // No truncation, lossy conversion, or executable terminal escapes.
            eprintln!("Exact payload follows; concatenate the decoded JSON strings in order:");
            let mut chunk=String::new();
            let mut count=0;
            for c in text.chars(){
                cancel.check()?;
                chunk.push(c);count+=1;
                if count==80{eprintln!("{}",display_json(&chunk)?);chunk.clear();count=0;}
            }
            if !chunk.is_empty(){eprintln!("{}",display_json(&chunk)?);}
            cancel.check()?;
            return consent(&format!("Approve exact action? create path={path}, bytes={}, sha256={digest}",text.len()),cancel);
        }
    }
    consent(&format!("Approve exact action? {}",display_json(action)?),cancel)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn machine_approval_is_exact_and_single_request(){
        assert!(Prompt{machine_id:Some(4)}.answer(br#"{"id":4,"allow":true}"#).unwrap());
        assert!(Prompt{machine_id:Some(4)}.answer(br#"{"id":3,"allow":true}"#).is_err());
        assert!(Prompt{machine_id:Some(4)}.answer(b"y\n").is_err());
    }
    #[test]
    fn terminal_json_escapes_controls_without_changing_value(){
        let s="a\u{202e}\u{0085}\u{001b}\nతెలుగు";
        let shown=display_json(s).unwrap();
        assert!(!shown.contains('\u{202e}')&&!shown.contains('\u{0085}')&&!shown.contains('\u{001b}'));
        assert_eq!(serde_json::from_str::<String>(&shown).unwrap(),s);
    }
    #[test]
    fn cancellation_unblocks_wait(){
        let (_tx,rx)=mpsc::channel();let cancel=Cancel::default();let c=cancel.clone();
        let worker=std::thread::spawn(move||{std::thread::sleep(Duration::from_millis(10));c.stop();});
        assert!(await_reply(rx,&cancel,Duration::from_secs(2)).is_err());worker.join().unwrap();
    }
    #[test]
    fn no_confirmation_after_cancel(){
        let (tx,rx)=mpsc::channel();tx.send(Ok(true)).unwrap();let cancel=Cancel::default();cancel.stop();
        assert!(await_reply(rx,&cancel,Duration::from_secs(1)).is_err());
    }
    #[test]
    fn approval_timeout_fails_closed(){
        let (_tx,rx)=mpsc::channel();
        assert!(await_reply(rx,&Cancel::default(),Duration::from_millis(5)).is_err());
    }
}
