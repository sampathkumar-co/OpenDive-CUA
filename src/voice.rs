//! Experimental local voice transport. Speech is never action approval.
use crate::engine::Cancel;
use anyhow::{ensure,Result,Context};
use std::{io::{BufRead,BufReader,Read},path::Path,process::{Child,Command,Stdio},sync::mpsc,time::{Duration,Instant}};
// Explicit click-to-talk transcripts can only select read-only local workspace
// actions. Never interpret dictated text as approval, shell code or a plan.
pub(crate) fn spoken_intent(text:&str)->Option<String>{
    if text.is_empty() || !text.is_ascii() || text.chars().any(char::is_control) {return None;}
    let text=text.trim().to_ascii_lowercase();
    if matches!(text.as_str(),"list files"|"show files"|"list the files"|"show the directory"|"list directory"|"list"){return Some("list".into());}
    let (verb,path)=if let Some(p)=text.strip_prefix("check if ").and_then(|s|s.strip_suffix(" exists")){("exists",p)}
        else if let Some(p)=text.strip_prefix("list files in ").or_else(||text.strip_prefix("show files in ")){("list",p)}
        else if let Some(p)=text.strip_prefix("read the file ").or_else(||text.strip_prefix("read file ")).or_else(||text.strip_prefix("read ")){("read",p)}
        else if let Some(p)=text.strip_prefix("check file ").or_else(||text.strip_prefix("exists ")){("exists",p)}
        else{return None;};
    let path=path.trim().replace(" dot ",".").replace(" slash ","/");
    if path.is_empty() || path.starts_with(' ') || path.split('/').any(|p|p.starts_with(' ')) ||
        !path.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b' '|b'.'|b'_'|b'-'|b'/')) ||
        crate::workspace::validate_path(&path).is_err(){return None;}
    Some(format!("{verb} {path}"))
}

#[derive(Debug,PartialEq,Eq)]
pub enum VoiceRequest {
    Offline(String),
    CloudTranscript(String),
}
fn request_for_text(text:&str,allow_cloud:bool)->Option<VoiceRequest>{
    request_for_text_mode(text,allow_cloud,false)
}
fn request_for_text_mode(text:&str,allow_cloud:bool,require_context:bool)->Option<VoiceRequest>{
    if text.is_empty()||text.len()>120||!text.is_ascii()||text.chars().any(char::is_control){return None;}
    let lower=text.trim().to_ascii_lowercase();
    if lower.is_empty()||matches!(lower.trim_end_matches(['.','?','!']).trim(),
        "stop"|"stop now"|"stop opendive"|"cancel"|"cancel task"|"yes"|"y"|"approve"|"no"|"n"){return None;}
    if let Some(intent)=spoken_intent(text){
        if !require_context||intent=="list"{return Some(VoiceRequest::Offline(intent));}
    }
    if allow_cloud{Some(VoiceRequest::CloudTranscript(text.to_owned()))}else{None}
}
fn events(input:impl BufRead,tx:mpsc::SyncSender<VoiceRequest>,stop:Cancel,allow_cloud:bool) {
    events_mode(input,tx,stop,allow_cloud,false)
}
fn events_mode(mut input:impl BufRead,tx:mpsc::SyncSender<VoiceRequest>,stop:Cancel,allow_cloud:bool,require_context:bool) {
    let mut delivered=false;
    loop {
        let mut line=Vec::new();
        if input.by_ref().take(129).read_until(b'\n',&mut line).ok().filter(|n|*n>0&&*n<=128).is_none() || line.last()!=Some(&b'\n') {break;}
        let Ok(line)=std::str::from_utf8(&line) else {break;};
        match line.trim_end_matches(['\r','\n']) {
            "STOP"=>break,
            "INTENT list"|"INTENT exists notes.txt"|"INTENT read notes.txt"=>{
                let literal=line.trim().strip_prefix("INTENT ").unwrap();
                let request=if require_context&&literal!="list"{VoiceRequest::CloudTranscript(literal.to_owned())}else{VoiceRequest::Offline(literal.to_owned())};
                if delivered||stop.check().is_err()||tx.try_send(request).is_err(){break;}
                delivered=true;
            }
            line if line.starts_with("TEXT ")=>{
                if delivered||stop.check().is_err(){break;}
                let Some(intent)=request_for_text_mode(&line[5..],allow_cloud,require_context) else {break;};
                if tx.try_send(intent).is_err(){break;}
                delivered=true;
            }
            _=>break,
        }
    }
    // All protocol faults, EOF, and stop requests are terminal.
    stop.stop();
}
pub struct Voice { child:Child, rx:mpsc::Receiver<VoiceRequest>, cancel:Cancel }
impl Voice {
    pub fn start(helper:&Path,cancel:&Cancel)->Result<Self>{
        Self::start_with_script(helper,None,cancel)
    }
    pub fn start_with_script(helper:&Path,script:Option<&Path>,cancel:&Cancel)->Result<Self>{
        Self::start_with_script_mode(helper,script,cancel,false)
    }
    pub fn start_with_script_mode(helper:&Path,script:Option<&Path>,cancel:&Cancel,allow_cloud:bool)->Result<Self>{
        Self::start_with_script_context(helper,script,cancel,allow_cloud,false)
    }
    pub fn start_with_script_context(helper:&Path,script:Option<&Path>,cancel:&Cancel,allow_cloud:bool,require_context:bool)->Result<Self>{
        ensure!(!require_context||allow_cloud,"context route requires explicit opt-in");
        ensure!(helper.is_absolute() && helper.is_file(),"explicit absolute local voice helper required");
        let mut command=Command::new(helper);
        if let Some(script)=script {
            ensure!(script.is_absolute() && script.is_file(),"explicit absolute local voice script required");
            command.arg("-E").arg("-s").arg(script);
            // Ignore PYTHON* environment injection and user site packages.
            // The chosen script and interpreter must both be trusted by the user.
        }
        // The local helper does not need the cloud planner's credential.
        command.env_remove("OPENDIVE_API_KEY").env_remove("OPENAI_API_KEY");
        let mut child=command.arg("--live-local-mic")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().context("start local voice helper")?;
        let out=child.stdout.take().expect("piped stdout");
        let (tx,rx)=mpsc::sync_channel(1);
        let stop=cancel.clone();
        let reader=std::thread::Builder::new().name("local-voice-events".into()).spawn(move||events_mode(BufReader::new(out),tx,stop,allow_cloud,require_context));
        if let Err(e)=reader{let _=child.kill();let _=child.wait();return Err(e.into());}
        Ok(Self{child,rx,cancel:cancel.clone()})
    }
    pub fn intent(&self)->Result<VoiceRequest>{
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
    fn contextual_voice_never_bypasses_grounding(){
        for t in ["read file Budget dot csv","check if a.txt exists","list files in documents"]{
            assert_eq!(request_for_text_mode(t,true,true),Some(VoiceRequest::CloudTranscript(t.into())));
        }
        assert_eq!(request_for_text_mode("list files",true,true),Some(VoiceRequest::Offline("list".into())));
        let cancel=Cancel::default();let(tx,rx)=mpsc::sync_channel(1);
        events_mode(Cursor::new(b"INTENT read notes.txt\nSTOP\n"),tx,cancel.clone(),true,true);
        assert_eq!(rx.recv().unwrap(),VoiceRequest::CloudTranscript("read notes.txt".into()));
        assert!(cancel.check().is_err());
    }
    #[test]
    fn cloud_fallback_is_explicit_and_separate(){
        let natural="could you show me the contents of documents";
        assert_eq!(request_for_text(natural,false),None);
        assert_eq!(request_for_text(natural,true),Some(VoiceRequest::CloudTranscript(natural.into())));
        assert_eq!(request_for_text("list files",true),Some(VoiceRequest::Offline("list".into())));
        // Typed write commands cannot accidentally become an offline plan.
        assert_eq!(request_for_text("mkdir blocked",true),Some(VoiceRequest::CloudTranscript("mkdir blocked".into())));
        for t in ["yes","approve","stop now","STOP!","cancel task","", "a\nb"]{
            assert_eq!(request_for_text(t,true),None);
        }
        let cancel=Cancel::default();let (tx,rx)=mpsc::sync_channel(1);
        events(Cursor::new(b"TEXT could you show me the contents of documents\nSTOP\n"),tx,cancel.clone(),true);
        assert_eq!(rx.recv().unwrap(),VoiceRequest::CloudTranscript(natural.into()));
        assert!(cancel.check().is_err());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn voice_spoken_intent_is_bounded_read_only(){
        for (input,expected) in [
            ("Show files","list"),("Read file report dot txt","read report.txt"),
            ("list files in documents slash reports","list documents/reports"),
            ("check if budget.csv exists","exists budget.csv"),("read project notes.txt","read project notes.txt")
        ]{assert_eq!(spoken_intent(input).as_deref(),Some(expected));}
        for input in ["yes","mkdir x","read ../outside","read C:/secret","read /root",
                      "read CON.txt","read a\\b","read a\nb","read a|b","do not read notes.txt",
                      "stop now","read","read a//b"]{assert_eq!(spoken_intent(input),None,"{input}");}
    }
    #[test]
    fn voice_text_protocol_is_one_command_and_fail_closed(){
        for bytes in [b"TEXT read file report dot txt\nSTOP\n".as_slice(),
                      b"TEXT read file report dot txt\nTEXT list files\n",
                      b"TEXT read file report dot txt\nINTENT list\n"] {
            let cancel=Cancel::default();let (tx,rx)=mpsc::sync_channel(1);
            events(Cursor::new(bytes),tx,cancel.clone(),false);
            assert_eq!(rx.recv().unwrap(),VoiceRequest::Offline("read report.txt".into()));
            assert!(rx.try_recv().is_err());assert!(cancel.check().is_err());
        }
        for bytes in [b"TEXT mkdir bad\n".as_slice(),b"TEXT read ../bad\n",b"TEXT yes\n",b"TEXT read file report.txt"]{
            let cancel=Cancel::default();let (tx,rx)=mpsc::sync_channel(1);
            events(Cursor::new(bytes),tx,cancel.clone(),false);
            assert!(rx.try_recv().is_err());assert!(cancel.check().is_err());
        }
    }
    #[test]
    fn voice_protocol_faults_fail_closed(){
        let oversized=vec![b'x';130];
        for bytes in [b"STOP\n".as_slice(),b"yes\n",b"INTENT mkdir unsafe\n",b"INTENT list",b"INTENT list\nINTENT read notes.txt\n",b"\xff\n",&oversized] {
            let cancel=Cancel::default();let (tx,_rx)=mpsc::sync_channel(1);
            events(Cursor::new(bytes),tx,cancel.clone(),false);assert!(cancel.check().is_err());
        }
    }
    #[test]
    fn voice_stop_invalidates_queued_intent(){
        let cancel=Cancel::default();let (tx,rx)=mpsc::sync_channel(1);
        events(Cursor::new(b"INTENT list\r\nSTOP\n"),tx,cancel.clone(),false);
        assert_eq!(rx.recv().unwrap(),VoiceRequest::Offline("list".into()));assert!(cancel.check().is_err());
    }
    #[test]
    fn voice_stop_cancels_pending_approval_100_trials(){
        let mut timings=Vec::new();
        for _ in 0..100{
            let cancel=Cancel::default();let c=cancel.clone();let (_approval,rx)=mpsc::channel();
            let (tx,_intent)=mpsc::sync_channel(1);
            let begin=Instant::now();
            let t=std::thread::spawn(move||events(Cursor::new(b"STOP\n"),tx,c,false));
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
    events(BufReader::new(bytes.chain(StillOpen)), tx, cancel.clone(),false);
    assert!(cancel.check().is_err());
    assert_eq!(rx.recv().unwrap(), VoiceRequest::Offline("list".into()));
    assert!(rx.try_recv().is_err());
}
