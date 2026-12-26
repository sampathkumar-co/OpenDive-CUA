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
#[cfg(target_os="linux")]
pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    eprintln!("{prompt} [y/N]");io::stderr().flush()?;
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
        if byte==b'\n'{cancel.check()?;return Ok(std::str::from_utf8(&line)?.trim()=="y");}
    }
    anyhow::bail!("approval input incomplete or too long")
}
#[cfg(not(target_os="linux"))]
pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    eprintln!("{prompt} [y/N]");io::stderr().flush()?;
    let (tx,rx)=mpsc::sync_channel(1);
    let reader=std::thread::Builder::new().name("approval-reader".into()).spawn(move||{
        let result=(||->Result<bool>{
            let stdin=io::stdin();
            let mut reader=stdin.lock().take(128);
            let mut line=Vec::new();
            reader.read_until(b'\n',&mut line)?;
            // Never accept a truncated or unterminated confirmation.
            ensure!(line.last()==Some(&b'\n'),"approval input incomplete or too long");
            Ok(std::str::from_utf8(&line)?.trim()=="y")
        })();
        let _=tx.send(result);
    })?;
    let result=await_reply(rx,cancel,DEADLINE);
    if result.is_ok(){reader.join().map_err(|_|anyhow::anyhow!("approval reader panicked"))?;}
    result
}
#[cfg(test)]
mod tests{
    use super::*;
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
