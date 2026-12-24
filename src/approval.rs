//! Bounded, cancellation-aware console consent for the one-shot CLI.
//! A blocked stdin reader may live until process exit; cancellation is terminal.
use anyhow::{ensure,Result};
use crate::engine::Cancel;
use std::{io::{self,BufRead,IsTerminal,Read,Write},sync::mpsc,time::{Duration,Instant}};
const POLL:Duration=Duration::from_millis(20);
/// People read long plans. Waiting is not charged as work, and the total
/// objective limit still ends an abandoned review.
const DEADLINE:Duration=Duration::from_secs(900);
pub fn await_reply(rx:mpsc::Receiver<Result<bool>>,cancel:&Cancel,deadline:Duration)->Result<bool>{
    await_frame(rx,cancel,deadline)
}
fn await_frame<T>(rx:mpsc::Receiver<Result<T>>,cancel:&Cancel,deadline:Duration)->Result<T>{
    let start=Instant::now();
    loop {
        cancel.check()?;
        let remaining=deadline.saturating_sub(start.elapsed());
        ensure!(!remaining.is_zero(),"nobody answered the review in time, so nothing more was done; start the task again to continue");
        match rx.recv_timeout(remaining.min(POLL)){
            Ok(result)=>{cancel.check()?;return result;}
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>anyhow::bail!("approval input unavailable"),
        }
    }
}
struct Prompt{machine_id:Option<u64>,review:Option<String>}

impl Prompt{
    fn emit(prompt:&str,preview:Option<&crate::visual_model::Image>,lasting:Option<&serde_json::Value>)->Result<Self>{
        use std::sync::atomic::{AtomicU64,Ordering};
        static NEXT:AtomicU64=AtomicU64::new(1);
        let protocol=std::env::var("OPENDIVE_OPERATOR_PROTOCOL").unwrap_or_default();
        let prompt=visible_text(prompt);
        let mut review=None;
        let machine_id=match protocol.as_str(){
            "1"|"2"=>{
                let id=NEXT.fetch_add(1,Ordering::Relaxed);
                let mut event=serde_json::json!({"id":id,"prompt":prompt});
                if protocol=="2"{
                    use sha2::{Digest,Sha256};
                    let session=std::env::var("OPENDIVE_OPERATOR_SESSION").map_err(|_|anyhow::anyhow!("missing approval session"))?;
                    ensure!(session.len()==32&&session.bytes().all(|byte|byte.is_ascii_hexdigit()),
                        "invalid approval session");
                    let mut digest=Sha256::new();
                    digest.update(session.as_bytes());
                    digest.update(id.to_be_bytes());
                    digest.update(prompt.as_bytes());
                    if let Some(image)=preview{
                        image.validate()?;
                        let transmitted_hash=format!("{:x}",Sha256::digest(image.png_base64.as_bytes()));
                        digest.update(transmitted_hash.as_bytes());
                        event["image_review"]=serde_json::json!({"image":image,"sha256_base64":transmitted_hash});
                    }
                    if let Some(app)=lasting{
                        for part in ["id","name"]{digest.update(app[part].as_str().unwrap_or_default().as_bytes());digest.update([0]);}
                        event["lasting"]=app.clone();
                    }
                    review=Some(format!("{:x}",digest.finalize()));
                    event["review"]=serde_json::json!(review);
                }
                eprintln!("OPENDIVE_APPROVAL {event}");
                Some(id)
            }
            ""=>{
                ensure!(io::stdin().is_terminal()&&io::stderr().is_terminal()||
                    std::env::var("OPENDIVE_SUPERVISED_STDIN").as_deref()==Ok("1"),
                    "interactive approval required; use the operator protocol or explicitly enable supervised stdin");
                eprintln!("{prompt} [y/N]");
                None
            }
            _=>anyhow::bail!("unknown operator approval protocol"),
        };
        io::stderr().flush()?;
        Ok(Self{machine_id,review})
    }

    fn answer(self,line:&[u8])->Result<bool>{
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Reply{id:u64,allow:bool,review:Option<String>}
        if let Some(id)=self.machine_id{
            let reply:Reply=serde_json::from_slice(line)?;
            ensure!(reply.id==id&&reply.review==self.review,"stale or unrelated operator approval response");
            Ok(reply.allow)
        }else{
            Ok(std::str::from_utf8(line)?.trim()=="y")
        }
    }
}

pub fn consent(prompt:&str,cancel:&Cancel)->Result<bool>{consent_place(prompt,None,cancel)}
pub(crate) fn consent_place(prompt:&str,lasting:Option<&serde_json::Value>,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    let _waiting=cancel.reviewing();
    let prompt=Prompt::emit(prompt,None,lasting)?;
    if let Some(id)=prompt.machine_id{
        // An answer to a review that was withdrawn may still arrive.
        while let Some(line)=inbox::answer(cancel){
            let line=match line{
                Ok(line)=>line,
                Err(error)=>{println!("{}",serde_json::json!({"event":"live_question_closed","id":id}));return Err(error);}
            };
            if serde_json::from_slice::<serde_json::Value>(&line).is_ok_and(|reply|reply["id"].as_u64().is_some_and(|given|given<id)){continue;}
            return prompt.answer(&line);
        }
    }
    prompt.answer(&read_frame(128,cancel)?)
}

pub(crate) fn consent_image(prompt:&str,image:&crate::visual_model::Image,cancel:&Cancel)->Result<bool>{
    cancel.check()?;
    let _waiting=cancel.reviewing();
    let prompt=Prompt::emit(prompt,Some(image),None)?;
    prompt.answer(&read_frame(128,cancel)?)
}

/// Input of a Live session. The operator may answer a review, correct the task or
/// say stop at any moment, so one reader sorts every line as it arrives.
pub(crate) mod inbox{
    use super::*;
    use std::{collections::VecDeque,sync::{atomic::{AtomicBool,Ordering},Condvar,Mutex,OnceLock}};
    #[derive(Default)]
    struct Queues{answers:VecDeque<Vec<u8>>,said:VecDeque<(String,Instant)>,closed:bool,starting:bool,idle:bool}
    static QUEUES:OnceLock<(Mutex<Queues>,Condvar)>=OnceLock::new();
    static SPOKEN:AtomicBool=AtomicBool::new(false);
    static HALTED:AtomicBool=AtomicBool::new(false);
    /// End the instruction that is being carried out, and keep the session.
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Halt{halt:bool}
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Spoken{say:String}

    pub(crate) fn open(cancel:&Cancel)->Result<()>{
        ensure!(QUEUES.set(Default::default()).is_ok(),"Live input is already open");
        let cancel=cancel.clone();
        std::thread::Builder::new().name("live-input".into()).spawn(move||{
            let mut input=io::BufReader::new(io::stdin());
            loop{
                let mut line=Vec::new();
                let read=input.by_ref().take(16385).read_until(b'\n',&mut line);
                let Some((queues,signal))=QUEUES.get() else{return;};
                let Ok(mut queues)=queues.lock() else{return;};
                if !matches!(read,Ok(1..=16384))||line.last()!=Some(&b'\n'){
                    // Nobody is left to watch, so nothing may continue.
                    queues.closed=true;
                    signal.notify_all();
                    cancel.stop();
                    return;
                }
                if serde_json::from_slice::<Halt>(&line).is_ok_and(|line|line.halt){
                    // What was said before it is taken back as well.
                    queues.said.clear();
                    SPOKEN.store(false,Ordering::Release);
                    // With nothing under way there is nothing to end, and the next instruction is not meant.
                    if queues.idle{println!("{}",serde_json::json!({"event":"live_idle"}));}else{HALTED.store(true,Ordering::Release);}
                    signal.notify_all();
                    continue;
                }
                match serde_json::from_slice::<Spoken>(&line){
                    Ok(Spoken{say}) if !say.trim().is_empty()&&say.len()<=4096&&!say.chars().any(char::is_control)=>{
                        queues.said.push_back((say,Instant::now()));
                        SPOKEN.store(true,Ordering::Release);
                    }
                    Ok(_)=>{}
                    Err(_)=>queues.answers.push_back(line),
                }
                signal.notify_all();
            }
        })?;
        Ok(())
    }
    /// Whether the user said something that has not been considered yet.
    pub(crate) fn waiting()->bool{SPOKEN.load(Ordering::Acquire)||halted()}
    pub(crate) fn halted()->bool{HALTED.load(Ordering::Acquire)}
    /// While Live is being approved, early words wait instead of withdrawing the review.
    pub(crate) fn starting(on:bool){if let Some((queues,_))=QUEUES.get(){if let Ok(mut queues)=queues.lock(){queues.starting=on;}}}
    fn pop(queues:&mut Queues)->Option<(String,Instant)>{
        let found=queues.said.pop_front();
        SPOKEN.store(!queues.said.is_empty(),Ordering::Release);
        found
    }
    pub(crate) fn take()->Option<(String,Instant)>{QUEUES.get().and_then(|(queues,_)|queues.lock().ok().and_then(|mut queues|pop(&mut queues)))}
    /// The next instruction, or none once the session has been idle too long.
    pub(crate) fn wait(cancel:&Cancel,limit:Duration)->Result<Option<(String,Instant)>>{
        let (queues,signal)=QUEUES.get().ok_or_else(||anyhow::anyhow!("Live input is not open"))?;
        let started=Instant::now();
        let mut held=queues.lock().map_err(|_|anyhow::anyhow!("Live input failed"))?;
        // It was meant for the instruction that just ended.
        HALTED.store(false,Ordering::Release);
        held.idle=true;
        loop{
            cancel.check()?;
            if let Some(found)=pop(&mut held){held.idle=false;return Ok(Some(found));}
            if held.closed||started.elapsed()>=limit{return Ok(None);}
            held=signal.wait_timeout(held,POLL).map_err(|_|anyhow::anyhow!("Live input failed"))?.0;
        }
    }
    /// The answer to a review. New words from the user withdraw the review.
    pub(super) fn answer(cancel:&Cancel)->Option<Result<Vec<u8>>>{
        let (queues,signal)=QUEUES.get()?;
        let started=Instant::now();
        Some((||{
            let mut held=queues.lock().map_err(|_|anyhow::anyhow!("Live input failed"))?;
            loop{
                cancel.check()?;
                if let Some(line)=held.answers.pop_front(){return Ok(line);}
                ensure!(held.starting||held.said.is_empty()&&!halted(),"the review was withdrawn because the user said something new");
                ensure!(!held.closed,"approval input unavailable");
                ensure!(started.elapsed()<DEADLINE,"nobody answered the review in time, so nothing more was done; start the task again to continue");
                held=signal.wait_timeout(held,POLL).map_err(|_|anyhow::anyhow!("Live input failed"))?.0;
            }
        })())
    }
}

#[cfg(target_os="linux")]
pub(crate) fn read_frame(limit:usize,cancel:&Cancel)->Result<Vec<u8>>{
    let start=Instant::now();let mut line=Vec::with_capacity(limit.min(128));
    // The one-shot CLI exclusively owns stdin. Poll and read at most one
    // byte at a time: no speculative read of a later action's approval.
    while line.len()<limit{
        cancel.check()?;
        let remaining=DEADLINE.saturating_sub(start.elapsed());
        ensure!(!remaining.is_zero(),"nobody answered the review in time, so nothing more was done; start the task again to continue");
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
        if byte==b'\n'{cancel.check()?;return Ok(line);}
    }
    anyhow::bail!("approval input incomplete or too long")
}
#[cfg(not(target_os="linux"))]
pub(crate) fn read_frame(limit:usize,cancel:&Cancel)->Result<Vec<u8>>{
    cancel.check()?;
    let (tx,rx)=mpsc::sync_channel(1);
    let reader=std::thread::Builder::new().name("operator-input".into()).spawn(move||{
        let result=(||->Result<Vec<u8>>{
            let stdin=io::stdin();
            let mut reader=stdin.lock().take(limit as u64);
            let mut line=Vec::new();
            reader.read_until(b'\n',&mut line)?;
            // Never accept a truncated or unterminated confirmation.
            ensure!(line.last()==Some(&b'\n'),"approval input incomplete or too long");
            Ok(line)
        })();
        let _=tx.send(result);
    })?;
    let result=await_frame(rx,cancel,DEADLINE);
    if result.is_ok(){reader.join().map_err(|_|anyhow::anyhow!("approval reader panicked"))?;}
    result
}

/// Serialize for terminal display, not for the machine-readable event stream.
/// Format characters that could be lost or reordered in terminal or GUI review.
pub(crate) fn review_escape(c:char)->bool{
    c.is_control()||matches!(c,
        '\u{00AD}'|'\u{034F}'|'\u{061C}'|'\u{115F}'..='\u{1160}'|
        '\u{17B4}'..='\u{17B5}'|'\u{180B}'..='\u{180F}'|
        '\u{200B}'..='\u{200F}'|'\u{2028}'..='\u{202E}'|'\u{2060}'..='\u{206F}'|
        '\u{3164}'|'\u{FE00}'..='\u{FE0F}'|'\u{FEFF}'|'\u{FFA0}'|
        '\u{FFF0}'..='\u{FFFB}'|'\u{1BCA0}'..='\u{1BCA3}'|
        '\u{1D173}'..='\u{1D17A}'|'\u{E0000}'..='\u{E0FFF}')
}

fn visible_text(text:&str)->String{
    use std::fmt::Write as _;
    let mut out=String::with_capacity(text.len());
    for c in text.chars(){
        if review_escape(c){
            for unit in c.encode_utf16(&mut [0;2]){
                write!(&mut out,"\\u{unit:04x}").expect("formatting a string cannot fail");
            }
        }else{out.push(c);}
    }
    out
}

/// Escape formatting without changing the original Unicode path or literal.
pub fn display_json<T:serde::Serialize+?Sized>(value:&T)->Result<String>{
    Ok(visible_text(&serde_json::to_string(value)?))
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
        assert!(Prompt{machine_id:Some(4),review:None}.answer(br#"{"id":4,"allow":true}"#).unwrap());
        assert!(Prompt{machine_id:Some(4),review:None}.answer(br#"{"id":3,"allow":true}"#).is_err());
        assert!(Prompt{machine_id:Some(4),review:None}.answer(b"y\n").is_err());
    }
    #[test]
    fn workbench_approval_requires_current_review(){
        let prompt=||Prompt{machine_id:Some(4),review:Some("current".into())};
        assert!(prompt().answer(br#"{"id":4,"allow":true}"#).is_err());
        assert!(prompt().answer(br#"{"id":4,"allow":true,"review":"old"}"#).is_err());
        assert!(prompt().answer(br#"{"id":4,"allow":true,"review":"current"}"#).unwrap());
    }
    #[test]
    fn terminal_json_escapes_controls_without_changing_value(){
        let s="a\u{202e}\u{0085}\u{001b}\u{200b}\u{200d}\u{feff}\u{e0100}\nతెలుగు";
        let shown=display_json(s).unwrap();
        assert!(!shown.contains('\u{202e}')&&!shown.contains('\u{0085}')&&!shown.contains('\u{001b}'));
        for escaped in [r"\u200b",r"\u200d",r"\ufeff",r"\udb40\udd00"]{
            assert!(shown.contains(escaped));
        }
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
