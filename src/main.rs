use anyhow::{ensure,Context,Result};
use opendive::{desktop::NativeDesktop,engine::{Cancel,Engine,Plan},planner,workspace::Workspace,policy::{Mode,Policy}};
use std::{env,path::PathBuf};
mod workspace_grants;

fn main()->Result<()>{
    #[cfg(windows)]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("windows-aec")){
        extern "C" { fn od_aec_capture(probe: i32) -> i32; }
        let args = env::args().skip(2).collect::<Vec<_>>();
        ensure!(args==["--probe"] || args==["--consented-capture"], "select --probe or explicitly consented capture");
        let result=unsafe {od_aec_capture(i32::from(args==["--probe"]))};
        ensure!(result==0,"Windows communications AEC unavailable");
        return Ok(());
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("adaptive")){return opendive::adaptive::cli();}
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("skill")){return opendive::skills::cli();}
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-action-worker")){return opendive::worker::entry();}
    #[cfg(windows)]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-appcontainer-launcher")){return opendive::worker::windows_launcher_entry();}
    #[cfg(windows)]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("isolation-profile")){
        let root=PathBuf::from(env::args_os().nth(2).ok_or_else(||anyhow::anyhow!("usage: opendive isolation-profile WORKSPACE"))?);
        ensure!(env::args_os().nth(3).is_none(),"unexpected profile argument");
        let identity=Workspace::open(&root)?.identity()?;
        println!("{}",serde_json::json!({"read":{"name":opendive::windows_appcontainer::profile_name(identity,false),"sid":opendive::windows_appcontainer::profile_sid(identity,false)?},"create":{"name":opendive::windows_appcontainer::profile_name(identity,true),"sid":opendive::windows_appcontainer::profile_sid(identity,true)?}}));
        return Ok(());
    }
    #[cfg(any(target_os="linux",windows))]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-desktop-worker")){return opendive::worker::desktop_entry();}
    #[cfg(any(target_os="linux",windows))]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-live-planner")){return opendive::worker::live_planner_entry();}
    #[cfg(windows)]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("desktop-session")){return opendive::desktop_session::cli();}
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("vision-providers")){
        ensure!(env::args_os().nth(2).is_none(),"unexpected provider discovery argument");
        println!("{}",opendive::perception_provider::Settings::configured()?.describe()?);
        return Ok(());
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("browser")){return opendive::browser::cli();}
    let mut args=env::args().skip(1);
    let root=PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("usage: opendive WORKSPACE [--execute (--isolated | --trusted-workspace)] [--cloud] [--desktop] [--session-read] [--session-create] [--cache DIR] [--expect-plan-sha256 HEX] (--intent TEXT | --plan FILE | --voice-helper ABSOLUTE_EXE [--voice-script ABSOLUTE_PY])"))?);
    let mut session_read=false;let mut session_create=false;
    let mut execute=false;let mut cloud=false;let mut voice_cloud=false;let mut voice_context=false;let mut desktop=false;let mut cache=None;let mut intent=None;let mut plan_path=None;let mut expected_digest:Option<String>=None;let mut mode=None;let mut voice_helper:Option<PathBuf>=None;let mut voice_script:Option<PathBuf>=None;
    while let Some(a)=args.next(){match a.as_str(){
        "--session-read"=>{ensure!(!session_read,"duplicate session read");session_read=true;},
        "--session-create"=>{ensure!(!session_create,"duplicate session create");session_create=true;},
        "--execute"=>execute=true,"--cloud"=>cloud=true,"--voice-cloud"=>voice_cloud=true,"--voice-context"=>voice_context=true,"--desktop"=>desktop=true,
        "--isolated"=>{ensure!(mode.is_none(),"duplicate mode");mode=Some(Mode::Isolated);},
        "--trusted-workspace"=>{ensure!(mode.is_none(),"duplicate mode");mode=Some(Mode::TrustedWorkspace);},
        "--cache"=>cache=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing cache directory"))?)),
        "--intent"=>intent=Some(args.next().ok_or_else(||anyhow::anyhow!("missing intent"))?),
        "--voice-helper"=>{ensure!(voice_helper.is_none(),"duplicate voice helper");voice_helper=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing local voice helper path"))?));},
        "--voice-script"=>{ensure!(voice_script.is_none(),"duplicate voice script");voice_script=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing voice script path"))?));},
        "--plan"=>{ensure!(plan_path.is_none(),"duplicate plan");plan_path=Some(PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("missing plan file"))?));},
        "--expect-plan-sha256"=>{
            ensure!(expected_digest.is_none(),"duplicate plan digest");
            let digest=args.next().ok_or_else(||anyhow::anyhow!("missing plan digest"))?;
            ensure!(digest.len()==64&&digest.bytes().all(|b|b.is_ascii_hexdigit()),"invalid plan digest");
            expected_digest=Some(digest.to_ascii_lowercase());
        },
        _=>anyhow::bail!("unknown option: {a}"),
    }}
    ensure!(usize::from(intent.is_some())+usize::from(plan_path.is_some())+usize::from(voice_helper.is_some())==1,"choose exactly one input");
    ensure!(expected_digest.is_none()||(plan_path.is_some()&&!cloud&&cache.is_none()),"plan digest requires explicit --plan without cloud or cache");
    ensure!(voice_script.is_none()||voice_helper.is_some(),"voice script requires explicit voice helper");
    ensure!(!voice_cloud||(voice_helper.is_some()&&cloud&&mode==Some(Mode::TrustedWorkspace)&&cfg!(feature="model")),
        "voice cloud requires explicit --cloud --voice-cloud --trusted-workspace and model support");
    ensure!(!voice_context||voice_cloud,"voice context requires explicit voice cloud opt-in");
    ensure!(voice_helper.is_none()||((!cloud||voice_cloud)&&cache.is_none()&&!desktop),
        "voice mode is uncached workspace only; cloud requires explicit voice opt-in");
    ensure!(!execute||mode.is_some(),"execution requires --isolated or --trusted-workspace");
    ensure!(!(session_read||session_create)||(execute&&plan_path.is_some()&&!cloud&&cache.is_none()&&!desktop),
        "workspace grants require an explicit local workspace-only execution plan");
    let policy=Policy{mode:mode.unwrap_or(Mode::TrustedWorkspace),desktop,cloud,cache:cache.is_some()};
    policy.validate()?;
    let cancel=Cancel::default();
    // Trusted broker only; action worker confines itself before dispatch.
    let mut signal_installed=false;
    let workspace=Workspace::open(&root)?;
    let mut voice_transcript:Option<String>=None;
    // Lifetime extends through approval and supervised execution.
    #[cfg(windows)]
    let _voice = if let Some(helper)=voice_helper.as_deref(){
        opendive::engine::install_cli_signal_handler(&cancel)?;signal_installed=true;
        eprintln!("Local voice helper requested for one command. Follow its microphone controls; press Ctrl+C to stop. Voice never approves actions.");
        let v=opendive::voice::Voice::start_with_script_context(helper,voice_script.as_deref(),&cancel,voice_cloud,voice_context)?;
        match v.intent()?{
            opendive::voice::VoiceRequest::Offline(i)=>intent=Some(i),
            opendive::voice::VoiceRequest::CloudTranscript(t)=>voice_transcript=Some(t),
        }
        Some(v)
    }else{None};
    #[cfg(not(windows))]
    ensure!(voice_helper.is_none(),"local voice helper is Windows-only");

    let direct=intent.as_deref().and_then(planner::offline);
    // Anything that needs a model runs as one objective: the same planning,
    // authorization, condition checks and verification as the Workbench.
    // Speech may ask for information, but it never changes anything.
    if let Some(instruction)=voice_transcript.as_ref().or(intent.as_ref().filter(|_|direct.is_none())){
        ensure!(cloud,"unknown offline intent; cloud requires explicit --cloud");
        if !signal_installed{opendive::engine::install_cli_signal_handler(&cancel)?;}
        return opendive::adaptive::instruction(workspace.root(),cache.as_deref(),instruction,voice_transcript.is_some(),execute,&cancel);
    }
    let mut source="explicit";
    let plan=if let Some(path)=plan_path{
        use std::io::Read;
        let mut b=Vec::new();std::fs::File::open(path)?.take(262145).read_to_end(&mut b)?;
        ensure!(b.len()<=262144,"plan file too large");serde_json::from_slice::<Plan>(&b)?
    }else{
        source="offline";
        direct.context("missing instruction")?
    };
    policy.preflight(&plan)?;
    use sha2::{Digest,Sha256};
    // Hash the canonical typed plan, rather than its whitespace or input path.
    // This binds the action sequence, not the workspace or future UI state.
    let plan_digest=format!("{:x}",Sha256::digest(serde_json::to_vec(&plan)?));
    if let Some(expected)=expected_digest{ensure!(expected==plan_digest,"reviewed plan digest mismatch");}
    println!("{}",serde_json::json!({"source":source,"plan":plan,"execute":execute,"plan_sha256":plan_digest}));
    if !execute{return Ok(());}
    if !signal_installed{opendive::engine::install_cli_signal_handler(&cancel)?;}

    let mut grants=workspace_grants::WorkspaceGrants::review(&plan,&workspace,session_read,session_create,&cancel)?;
    let mut engine=Engine{workspace,desktop:NativeDesktop,allow_desktop:desktop,cancel:cancel.clone()};
    #[cfg(any(target_os="linux",windows))]
    let mut persistent:Option<opendive::worker::PersistentDesktop>=None;
    engine.run_using(&plan,|a|grants.approve(a,&cancel),|e|println!("{}",serde_json::to_string(&e).expect("serializable event")),
        |e,a|{
            #[cfg(any(target_os="linux",windows))]
            if a.desktop(){
                if persistent.is_none(){persistent=Some(opendive::worker::PersistentDesktop::start(policy,&e.cancel)?);}
                return persistent.as_mut().unwrap().action(a,policy,&e.cancel);
            }
            opendive::worker::action(&e.workspace,policy,a,&e.cancel)
        })?;
    #[cfg(any(target_os="linux",windows))]
    drop(persistent);
    Ok(())
}
