//! Experimental local voice transport. Speech is never action approval.
use crate::engine::Cancel;
use anyhow::{ensure,Result,Context};
use std::{io::{BufRead,BufReader,Read},path::Path,process::{Child,Command,Stdio},sync::mpsc,time::{Duration,Instant}};
fn events(mut input:impl BufRead,tx:mpsc::SyncSender<String>,stop:Cancel) {
    let mut delivered=false;
    loop {
        let mut line=Vec::new();
        if input.by_ref().take(129).read_until(b'\n',&mut line).ok().filter(|n|*n>0&&*n<=128).is_none() || line.last()!=Some(&b'\n') {break;}
        let Ok(line)=std::str::from_utf8(&line) else {break;};
        match line.trim_end_matches(['\r','\n']) {
            "STOP"=>break,
            "INTENT list"|"INTENT exists notes.txt"|"INTENT read notes.txt"=>{
                if delivered||stop.check().is_err()||tx.try_send(line.trim().strip_prefix("INTENT ").unwrap().to_owned()).is_err(){break;}
                delivered=true;
            }
            _=>break,
        }
    }
    // All protocol faults, EOF, and stop requests are terminal.
    stop.stop();
}
pub struct Voice { child:Child, rx:mpsc::Receiver<String>, cancel:Cancel }
impl Voice {
    pub fn start(helper:&Path,cancel:&Cancel)->Result<Self>{
        ensure!(helper.is_absolute() && helper.is_file(),"explicit absolute local voice helper required");
        let mut child=Command::new(helper).arg("--live-local-mic")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().context("start local voice helper")?;
        let out=child.stdout.take().expect("piped stdout");
        let (tx,rx)=mpsc::sync_channel(1);
        let stop=cancel.clone();
        let reader=std::thread::Builder::new().name("local-voice-events".into()).spawn(move||events(BufReader::new(out),tx,stop));
        if let Err(e)=reader{let _=child.kill();let _=child.wait();return Err(e.into());}
        Ok(Self{child,rx,cancel:cancel.clone()})
    }
    pub fn intent(&self)->Result<String>{
        let deadline=Instant::now()+Duration::from_secs(120);
        loop {
            self.cancel.check()?;
            let left=deadline.saturating_duration_since(Instant::now());
            ensure!(!left.is_zero(),"voice timeout");
            match self.rx.recv_timeout(left.min(Duration::from_millis(20))){
                Ok(intent)=>{self.cancel.check()?;return Ok(intent);},
                Err(mpsc::RecvTimeoutError::Timeout)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>anyhow::bail!("voice helper stopped"),
            }
        }
    }
}
impl Drop for Voice {
    fn drop(&mut self){self.cancel.stop();let _=self.child.kill();let _=self.child.wait();}
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn voice_protocol_faults_fail_closed(){
        let oversized=vec![b'x';130];
        for bytes in [b"STOP\n".as_slice(),b"yes\n",b"INTENT mkdir unsafe\n",b"INTENT list",b"INTENT list\nINTENT read notes.txt\n",b"\xff\n",&oversized] {
            let cancel=Cancel::default();let (tx,_rx)=mpsc::sync_channel(1);
            events(Cursor::new(bytes),tx,cancel.clone());assert!(cancel.check().is_err());
        }
    }
    #[test]
    fn voice_stop_invalidates_queued_intent(){
        let cancel=Cancel::default();let (tx,rx)=mpsc::sync_channel(1);
        events(Cursor::new(b"INTENT list\r\nSTOP\n"),tx,cancel.clone());
        assert_eq!(rx.recv().unwrap(),"list");assert!(cancel.check().is_err());
    }
    #[test]
    fn voice_stop_cancels_pending_approval_100_trials(){
        let mut timings=Vec::new();
        for _ in 0..100{
            let cancel=Cancel::default();let c=cancel.clone();let (_approval,rx)=mpsc::channel();
            let (tx,_intent)=mpsc::sync_channel(1);
            let begin=Instant::now();
            let t=std::thread::spawn(move||events(Cursor::new(b"STOP\n"),tx,c));
            assert!(crate::approval::await_reply(rx,&cancel,Duration::from_secs(1)).is_err());
            t.join().unwrap();timings.push(begin.elapsed().as_micros());
        }
        timings.sort();println!("G5_PROTOCOL_STOP trials=100 cancelled=100 p95_us={}",timings[94]);
        assert!(timings[94]<=250000);
    }
}

#[cfg(test)]
pub(crate) fn inject_stop(cancel: Cancel) {
    // Fail if the parser needs EOF or a protocol error to stop.
    struct StillOpen;
    impl Read for StillOpen {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("STOP must terminate without waiting for EOF");
        }
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let bytes = &b"INTENT list\r\nSTOP\r\n"[..];
    events(BufReader::new(bytes.chain(StillOpen)), tx, cancel.clone());
    assert!(cancel.check().is_err());
    assert_eq!(rx.recv().unwrap(), "list");
    assert!(rx.try_recv().is_err());
}
