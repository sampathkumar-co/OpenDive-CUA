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
pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    eprintln!("{prompt} [y/N]");io::stderr().flush()?;
    let (tx,rx)=mpsc::sync_channel(1);
    std::thread::Builder::new().name("approval-reader".into()).spawn(move||{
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
    await_reply(rx,cancel,DEADLINE)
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
