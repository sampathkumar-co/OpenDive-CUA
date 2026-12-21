//! Typed, independently checked objectives for one approved browser document.
use super::*;
use crate::browser::Action as BrowserAction;
use std::{cell::Cell,time::Duration};

#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum DiscoveryScope{Search,PublicWeb,InstalledApplication}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiscoveryPlan{
    pub(crate) terms:Vec<String>,
    #[serde(default)]
    pub(crate) application:Option<String>,
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum BrowserObjective{
    Form{goals:Vec<FieldGoal>,follow_up:bool},
    Research{citations:Vec<CitationProposal>,#[serde(default)] output:Option<String>,
        #[serde(default)] answer:Option<String>},
    Satisfied{},
    Abstain{},
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObjectiveQuery{
    observation:BrowserQuery,
    verified_requirements:Vec<FieldGoal>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    research:Vec<ResearchPage>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    research_destination:bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    repair:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    rejected_answer:Option<String>,
}

impl ObjectiveQuery{
    pub(crate) fn research_pages(&self)->usize{self.research.len()}
    pub(crate) fn research_selection_view(&self)->Value{
        let pages:Vec<_>=self.research.iter().map(|page|{
            let passages:Vec<_>=page.passages.iter().enumerate().map(|(index,text)|
                json!({"position":index+1,"text":text})).collect();
            json!({"page":page.number,"title":page.title,"passages":passages})
        }).collect();
        let mut view=json!({"instruction":self.observation.intent,"quote_only":quote_only(&self.observation.intent),"pages":pages});
        if self.repair{
            view["previous_review"]=json!("The prior draft or quotations lacked support. Find evidence addressing the exact requested condition or mechanism. Do not repeat an incomplete draft.");
            view["rejected_answer"]=json!(self.rejected_answer);
        }
        view
    }
    pub(crate) fn is_research(&self)->bool{!self.research.is_empty()}
    pub(crate) fn allows_output(&self)->bool{names_text_output(&self.observation.intent)}

    pub(crate) fn validate(&self)->Result<()>{
        if self.is_research(){
            ensure!(self.observation.controls.is_empty()&&self.verified_requirements.is_empty()&&
                (1..=3).contains(&self.research.len())&&serde_json::to_vec(self)?.len()<=32768,
                "invalid public research metadata");
            if let Some(answer)=&self.rejected_answer{
                ensure!(self.repair,"prior answer requires a recovery observation");
                validate_research_answer(answer)?;
            }
            for (i,page) in self.research.iter().enumerate(){
                ensure!(page.number as usize==i+1&&page.title.len()<=640&&
                    (1..=9).contains(&page.passages.len())&&page.passages.iter().all(|p|!p.is_empty()&&p.len()<=850),
                    "invalid public research page");
                crate::browser::public_research_origin(&page.url)?;
            }
            RouteQuery{intent:self.observation.intent.clone(),offers:vec![
                RouteOffer{route:Route::Browser,label:"Approved public pages".into()}]}.validate()?;
            return Ok(());
        }
        self.observation.validate()?;
        ensure!(!self.repair&&self.rejected_answer.is_none()&&self.verified_requirements.len()<=4,"invalid browser objective metadata");
        Ok(())
    }
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum FieldGoal{
    Fill{label:String,value:String},
    FillFromFile{label:String,path:String},
    Select{label:String,value:String},
    Checkbox{label:String,checked:bool},
    Read{label:String,#[serde(default,skip_serializing_if="Option::is_none")] output:Option<String>},
}

impl FieldGoal{
    fn label(&self)->&str{
        match self{
            Self::Fill{label,..}|Self::FillFromFile{label,..}|Self::Select{label,..}
                |Self::Checkbox{label,..}|Self::Read{label,..}=>label,
        }
    }

    fn resolve<'a>(&self,controls:&'a [BrowserControl])->Result<&'a BrowserControl>{
        let mut matches=controls.iter().filter(|control|control.label==self.label());
        let control=matches.next().context("approved objective label is absent in the current document")?;
        ensure!(matches.next().is_none(),"approved objective label is ambiguous in the current document");
        let compatible=match(self,&control.kind){
            (Self::Fill{..}|Self::FillFromFile{..},ControlKind::Edit)=>true,
            (Self::Select{value,..},ControlKind::Select)=>control.options.iter().filter(|option|*option==value).count()==1,
            (Self::Checkbox{..},ControlKind::Checkbox)|(Self::Read{..},ControlKind::Text)=>true,
            _=>false,
        };
        ensure!(compatible,"approved field capability or option changed");
        Ok(control)
    }
}

impl BrowserObjective{
    pub(crate) fn validate(&self)->Result<()>{
        if let Self::Research{citations,output,answer}=self{
            ensure!((1..=9).contains(&citations.len())&&citations.iter().all(CitationProposal::valid)
                &&citations.iter().collect::<BTreeSet<_>>().len()==citations.len(),"invalid or repeated research citation");
            if let Some(path)=output{validate_output_name(path)?;}
            if let Some(answer)=answer{validate_research_answer(answer)?;}
            return Ok(());
        }
        let Self::Form{goals,..}=self else{return Ok(())};
        ensure!((1..=4).contains(&goals.len()),"browser objective field budget");
        let mut seen=BTreeSet::new();
        for goal in goals{
            let label=goal.label();
            ensure!(label.trim()==label&&!label.is_empty()&&label.len()<=160&&!label.chars().any(char::is_control)
                &&seen.insert(label),"invalid or repeated objective label");
            match goal{
                FieldGoal::Fill{value,..}|FieldGoal::Select{value,..}=>{
                    ensure!(!value.is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control),
                        "invalid objective value");
                }
                FieldGoal::Read{output:Some(path),..}=>validate_output_name(path)?,
                FieldGoal::FillFromFile{path,..}=>{
                    crate::workspace::validate_path(path)?;
                    ensure!(path!="."&&!path.contains(['/', '\\']),"objective source must be a workspace root file");
                }
                _=>{}
            }
        }
        Ok(())
    }
}

pub(super) fn limiter()->Result<u8>{
    limiter_with_default(2)
}

fn limiter_with_default(default:u8)->Result<u8>{
    match std::env::var("OPENDIVE_OBJECTIVE_CALL_LIMIT"){
        Ok(value)=>{
            let limit:u8=value.parse().context("invalid objective planning budget")?;
            ensure!(limit<=3,"objective planning budget exceeds three calls");
            Ok(limit)
        }
        Err(std::env::VarError::NotPresent)=>Ok(default),
        Err(error)=>Err(error.into()),
    }
}

fn research_recovery_budget()->Result<usize>{
    match std::env::var("OPENDIVE_RESEARCH_RECOVERY_CALLS"){
        Ok(raw)=>{
            let count:usize=raw.parse().context("invalid research recovery budget")?;
            ensure!(count<=2,"research recovery budget exceeds two calls");
            Ok(count)
        }
        Err(std::env::VarError::NotPresent)=>Ok(0),
        Err(error)=>Err(error.into()),
    }
}

pub(super) fn recovery_delay(error:&anyhow::Error)->Option<Duration>{
    let status=error.downcast_ref::<crate::planner::PlanningHttp>()?;
    match(status.code,status.retry_after_secs){
        (503,None)=>Some(Duration::from_millis(500)),
        (503,Some(seconds @ 0..=2))=>Some(Duration::from_secs(seconds)),
        _=>None,
    }
}

fn research_retry_delay(error:&anyhow::Error)->Option<Duration>{
    recovery_delay(error).or_else(||error.is::<crate::planner::InvalidPlanningReply>().then_some(Duration::ZERO))
}

pub(super) fn wait_for_research_retry(task:&ObjectiveSession<'_>,delay:Duration)->Result<()>{
    let start=Instant::now();
    while start.elapsed()<delay{
        task.check()?;
        std::thread::sleep(delay.saturating_sub(start.elapsed()).min(Duration::from_millis(20)));
    }
    task.check()
}

pub(super) struct ObjectiveSession<'a>{
    cancel:&'a Cancel,
    started:Instant,
    approval:Cell<u128>,
    _deadline:std::sync::mpsc::Sender<()>,
}

pub(super) fn approve_escalation(task:&ObjectiveSession<'_>,budget:&mut crate::planner::escalation::Budget,
    failures:u8,phase:&str,payload:&impl Serialize)->Result<Option<crate::planner::escalation::Profile>>{
    let Some((profile,reserve))=budget.available(failures) else{return Ok(None)};
    task.approve(&format!("Allow one reasoning escalation for {phase} to {} using {}? Estimated cost ceiling {reserve} microdollars. {}",
        profile.endpoint,crate::approval::display_json(&profile.model)?,crate::approval::display_json(payload)?))?;
    let selected=budget.reserve(failures).context("reasoning escalation budget changed")?;
    println!("{}",json!({"event":"model_call_attempt","phase":phase,"escalated":true,"reserved_microusd":reserve}));
    Ok(Some(selected))
}

impl<'a> ObjectiveSession<'a>{
    pub(super) fn start(cancel:&'a Cancel)->Result<Self>{
        let started=Instant::now();
        let (live,ended)=std::sync::mpsc::channel();
        let stop=cancel.clone();
        std::thread::Builder::new().name("objective-deadline".into()).spawn(move||{
            if ended.recv_timeout(Duration::from_secs(150))==Err(std::sync::mpsc::RecvTimeoutError::Timeout){
                stop.stop();
            }
        })?;
        Ok(Self{cancel,started,approval:Cell::new(0),_deadline:live})
    }
    fn check(&self)->Result<()>{
        self.cancel.check()?;
        ensure!(self.started.elapsed()<Duration::from_secs(150),"objective time limit exceeded");
        Ok(())
    }
    pub(super) fn approve(&self,prompt:&str)->Result<()>{
        self.check()?;
        let start=Instant::now();
        let allowed=consent(prompt,self.cancel)?;
        self.approval.set(self.approval.get()+start.elapsed().as_micros());
        ensure!(allowed,"objective approval declined");
        self.check()
    }
    pub(super) fn approval_us(&self)->u128{self.approval.get()}
}

pub(crate) fn validate_output_name(path:&str)->Result<()>{
    crate::workspace::validate_path(path)?;
    ensure!(path.len()>4&&path.ends_with(".txt")&&!path.contains(['/', '\\']),
        "objective output must be a new workspace-root .txt file");
    Ok(())
}

pub(crate) fn names_text_output(intent:&str)->bool{
    let intent=intent.to_ascii_lowercase();
    intent.split(|c:char|!c.is_ascii_alphabetic()).any(|word|matches!(word,"save"|"write"|"export"|"create"))&&
        intent.split_whitespace().any(|word|word.trim_matches(['"', '\'', '`', '.', ',', ':', '(', ')']).ends_with(".txt"))
}

pub(super) fn names_output(intent:&str,path:&str)->bool{
    intent.match_indices(path).any(|(start,_)|{
        let end=start+path.len();
        let boundary=|c:char|c.is_whitespace()||matches!(c,'"'|'\''|'`'|','|':'|'('|')');
        intent[..start].chars().next_back().is_none_or(boundary)&&
            (intent[end..].chars().next().is_none_or(boundary)||
                intent[end..].strip_prefix('.').is_some_and(|rest|rest.chars().next().is_none_or(boundary)))
    })
}

pub(super) fn save_verified_output(
    workspace:&Path,task:&ObjectiveSession<'_>,intent:&str,path:&str,expected:&str,
    objective:Option<&Coordinator<'_>>,observe:impl FnOnce()->Result<String>,
)->Result<()>{
    validate_output_name(path)?;
    ensure!(names_output(intent,path),"output file is not explicitly named in the objective");
    ensure!(expected.len()<=crate::workspace::MAX_FILE_BYTES&&!expected.contains('\0'),"invalid output text");
    let scope=Workspace::open(workspace)?;
    let action=Action::Create{path:path.to_owned(),text:expected.to_owned()};
    if let Some(state)=objective{state.progress(Progress::ActionProposed);}
    task.approve(&format!("Create this exact new text file in the selected workspace? {}",
        crate::approval::display_json(&json!({"workspace":scope.root(),"action":action}))?))?;
    if let Some(state)=objective{state.progress(Progress::ActionApproved);}
    ensure!(observe()?==expected,"approved output source changed before dispatch");
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    if let Some(state)=objective{state.dispatch_mutation()?;}
    worker::action(&scope,policy,&action,task.cancel)?;
    let observed=worker::action(&scope,policy,&Action::Read{path:path.to_owned()},task.cancel)?;
    ensure!(observed["text"].as_str()==Some(expected),"saved output could not be independently verified");
    if let Some(state)=objective{state.verify_mutation();}
    println!("{}",json!({"event":"objective_output_verified","path":path,"bytes":expected.len()}));
    Ok(())
}

#[derive(Clone,Debug,Deserialize,Serialize,PartialEq,Eq,PartialOrd,Ord)]
#[serde(deny_unknown_fields)]
pub(crate) struct Citation{pub(crate) page:u8,pub(crate) passage:u8}

#[derive(Clone,Debug,Deserialize,Serialize,PartialEq,Eq,PartialOrd,Ord)]
#[serde(untagged)]
pub(crate) enum CitationProposal{
    Index(Citation),
    ExactText(String),
}
impl CitationProposal{
    fn valid(&self)->bool{
        match self{
            Self::Index(c)=>(1..=3).contains(&c.page)&&(1..=9).contains(&c.passage),
            Self::ExactText(text)=>!text.is_empty()&&text.len()<=850&&!text.chars().any(char::is_control),
        }
    }

    #[cfg(any(windows,target_os="linux",test))]
    fn resolve(&self,pages:&[ResearchPage])->Result<Citation>{
        ensure!(self.valid(),"invalid public citation");
        match self{
            Self::Index(c)=>{
                ensure!(pages.get(c.page as usize-1).and_then(|p|p.passages.get(c.passage as usize-1)).is_some(),
                    "unobserved research citation");
                Ok(c.clone())
            }
            Self::ExactText(text)=>{
                let mut matches=pages.iter().flat_map(|page|page.passages.iter().enumerate()
                    .filter(|(_,passage)|*passage==text)
                    .map(|(index,_)|Citation{page:page.number,passage:index as u8+1}));
                let found=matches.next().context("unobserved public excerpt")?;
                ensure!(matches.next().is_none(),"public excerpt does not uniquely identify a source");
                Ok(found)
            }
        }
    }
}

#[derive(Clone,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct ResearchPage{number:u8,url:String,title:String,passages:Vec<String>}

fn quote_only(intent:&str)->bool{
    let text=intent.to_ascii_lowercase();
    ["quote only","only original quotations","only the quotation","without a summary"]
        .iter().any(|phrase|text.contains(phrase))
}

fn validate_research_answer(answer:&str)->Result<()>{
    ensure!(!answer.trim().is_empty()&&answer.len()<=600&&!answer.chars().any(char::is_control),
        "invalid proposed research answer");
    Ok(())
}

fn has_complete_research_sentence(text:&str)->bool{
    let mut start=0;
    for (index,ch) in text.char_indices(){
        if !matches!(ch,'.'|'!'|'?'){continue;}
        let rest=text[index+1..].trim_start_matches([')',']','"','‘','’','“','”','\'']);
        if !rest.is_empty()&&!rest.starts_with(char::is_whitespace){continue;}
        if text[start..index].split_whitespace().filter(|word|word.chars().any(char::is_alphabetic))
            .take(4).count()==4{return true;}
        start=index+1;
    }
    false
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResearchSupportQuery{
    intent:String,
    sources:Vec<ResearchPage>,
    answer:Option<String>,
    destination:ResearchDestination,
}

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum ResearchDestination{Display,Workspace,Native}

#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResearchCoverage{
    pub(crate) decision:ResearchDecision,
    evidence:Vec<(u8,usize)>,
    #[serde(default)]
    coverage:Vec<AnswerCoverage>,
}

#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerCoverage{
    request_excerpt:String,
    answer_excerpt:String,
    source_excerpt:String,
    evidence_id:(u8,usize),
}

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub(crate) enum ResearchDecision{Supported,Insufficient,Unsupported}

impl ResearchSupportQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!((1..=3).contains(&self.sources.len())&&serde_json::to_vec(self)?.len()<=32768,
            "invalid research support scope");
        RouteQuery{intent:self.intent.clone(),offers:vec![RouteOffer{route:Route::Browser,
            label:"Approved public evidence".into()}]}.validate()?;
        if let Some(answer)=&self.answer{validate_research_answer(answer)?;}
        for source in &self.sources{
            crate::browser::public_research_origin(&source.url)?;
            ensure!((1..=3).contains(&source.passages.len())&&source.passages.iter().all(|p|!p.is_empty()&&p.len()<=850),
                "invalid research support passages");
        }
        Ok(())
    }

    pub(crate) fn review_view(&self)->Value{
        let sources:Vec<_>=self.sources.iter().map(|source|{
            let passages:Vec<_>=source.passages.iter().enumerate().map(|(index,text)|
                json!({"evidence_id":[source.number,index+1],"text":text})).collect();
            json!({"url":source.url,"title":source.title,"passages":passages})
        }).collect();
        json!({"instruction":self.intent,"sources":sources,"answer":self.answer,
            "approved_destination":self.destination,
            "deliverable":if quote_only(&self.intent){"quotation"}else{"answer"}})
    }

    pub(crate) fn verify(&self,coverage:ResearchCoverage)->Result<ResearchDecision>{
        ensure!(coverage.evidence.len()<=9,"research review citation budget");
        let mut cited=BTreeSet::new();
        for &(page,passage) in &coverage.evidence{
            let text=self.sources.iter().find(|source|source.number==page)
                .and_then(|source|passage.checked_sub(1).and_then(|index|source.passages.get(index)))
                .context("coverage cited an unobserved excerpt")?;
            // A bare heading or identifier can be retrieved accurately without
            // containing a statement. Preserve complete sentences and structured
            // rows as candidate evidence for the independent semantic check.
            if self.answer.is_none()&&!has_complete_research_sentence(text)&&
                text.matches('|').count()<4{
                return Ok(ResearchDecision::Insufficient);
            }
            ensure!(cited.insert((page,passage)),"coverage repeated an excerpt");
        }
        if coverage.decision==ResearchDecision::Supported{
            ensure!(self.sources.iter().all(|source|cited.iter().any(|(page,_)|*page==source.number)),
                "review did not bind every approved source to evidence");
            if !quote_only(&self.intent){
                let Some(answer)=&self.answer else{return Ok(ResearchDecision::Insufficient);};
                ensure!((1..=6).contains(&coverage.coverage.len()),"answer lacks bounded condition coverage");
                let mut requirements=BTreeSet::new();
                for item in coverage.coverage{
                    let (page,passage)=item.evidence_id;
                    let source=self.sources.iter().find(|source|source.number==page)
                        .and_then(|source|passage.checked_sub(1).and_then(|index|source.passages.get(index)));
                    let excerpt=|whole:&str,part:&str|(4..=600).contains(&part.len())&&part==part.trim()
                        &&whole.contains(part);
                    ensure!(cited.contains(&(page,passage))&&requirements.insert(item.request_excerpt.clone())
                        &&excerpt(&self.intent,&item.request_excerpt)&&excerpt(answer,&item.answer_excerpt)
                        &&source.is_some_and(|source|excerpt(source,&item.source_excerpt)),
                        "research answer coverage does not match the reviewed observation");
                }
            }
        }else{
            ensure!(cited.is_empty()&&coverage.coverage.is_empty(),
                "inconclusive review included completion evidence");
        }
        Ok(coverage.decision)
    }
}

#[cfg(any(windows,target_os="linux"))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicResearchOffer{
    #[serde(default)]
    urls:Vec<String>,
    #[serde(default)]
    discover:bool,
    #[serde(default)]
    discover_destination:bool,
    python:std::path::PathBuf,
}

#[cfg(any(windows,target_os="linux"))]
#[derive(Deserialize)]
#[serde(tag="mode",rename_all="snake_case",deny_unknown_fields)]
enum ResearchCheckpoint{Pause{name:String},Resume{name:String}}

#[cfg(any(windows,target_os="linux"))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicResearchRequest{
    intent:String,public_research:PublicResearchOffer,
    #[serde(default)]
    desktop:Option<DesktopOffer>,
    #[serde(default)]
    checkpoint:Option<ResearchCheckpoint>,
    #[serde(default="yes")]
    use_skills:bool,
    #[serde(default)]
    learn:bool,
}

#[cfg(any(windows,target_os="linux"))]
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct ResearchReceipt{
    before_write:bool,
    #[serde(default)]
    support_version:u8,
    excerpts:Vec<(u8,String)>,
    output:Option<String>,
}

#[cfg(any(windows,target_os="linux"))]
impl ResearchReceipt{
    fn digest(page:&ResearchPage,text:&str)->Result<String>{
        Ok(crate::workflow_checkpoint::workflow_digest(&serde_json::to_vec(&(&page.url,&page.title,text))?))
    }

    fn from_observations(pages:&[ResearchPage],citations:&[Citation],output:Option<String>)->Result<Self>{
        let mut excerpts=Vec::with_capacity(citations.len());
        for c in citations{
            let page=&pages[c.page as usize-1];
            excerpts.push((c.page,Self::digest(page,&page.passages[c.passage as usize-1])?));
        }
        Ok(Self{before_write:true,support_version:3,excerpts,output})
    }

    fn resolve(self,pages:&[ResearchPage])->Result<BrowserObjective>{
        ensure!(self.before_write&&self.support_version==3&&(1..=9).contains(&self.excerpts.len()),
            "research checkpoint needs verified semantic support");
        let mut citations=Vec::new();
        for (number,digest) in self.excerpts{
            ensure!(number>0,"invalid checkpoint source number");
            let page=pages.get(number as usize-1).context("checkpoint source unavailable")?;
            let mut found=None;
            for (index,text) in page.passages.iter().enumerate(){
                if Self::digest(page,text)?==digest{
                    ensure!(found.replace(index).is_none(),"checkpoint excerpt is now ambiguous");
                }
            }
            citations.push(CitationProposal::Index(Citation{page:number,
                passage:found.context("checkpoint excerpt changed")? as u8+1}));
        }
        let plan=BrowserObjective::Research{citations,output:self.output,answer:None};
        plan.validate()?;
        Ok(plan)
    }
}

#[cfg(any(windows,target_os="linux"))]
fn research_output_parameter(intent:&str)->Option<String>{
    let mut names=intent.split_whitespace()
        .map(|word|word.trim_matches(['"','\'','`','.',',',':','(',')']))
        .filter(|word|validate_output_name(word).is_ok()&&names_output(intent,word));
    let name=names.next()?;
    (names.next().is_none()&&intent.match_indices(name).count()==1).then(||name.to_owned())
}

#[cfg(any(windows,target_os="linux"))]
fn research_terms(intent:&str)->Vec<String>{
    let mut seen=BTreeSet::new();
    intent.split(|c:char|!c.is_alphanumeric()&&!matches!(c,'.'|'-'))
        .map(|word|word.trim_matches(['.','-']).to_lowercase())
        .filter(|word|(3..=64).contains(&word.len())&&
            !matches!(word.as_str(),"this"|"that"|"with"|"from"|"into"|"both"|"page"|"pages"|"same"|"each"|
                "what"|"when"|"why"|"how"|"the"|"and"|"for"|"can"|"happen"|"define"|"explain"|"quote"|
                "compare"|"find"|"extract"|"public"|"approved"|"selected"|"save"|"export"|"workspace"|"file"|"copy"|
                "source"|"sources"|"supporting"|"relevant"|"excerpts"|"paragraph"|"paragraphs"|
                "only"|"original"|"passage"|"quotation"|"quotations"|"quoting"|"defining"|"definitive"|
                "transfer"|"receiving"|"note"|"return"|"output"|"cite"|"counts"))
        .filter(|word|!word.ends_with(".txt")&&seen.insert(word.clone()))
        .take(16).collect()
}

#[cfg(any(windows,target_os="linux"))]
fn observe_research_page(dispatch:&mut dyn FnMut(&BrowserAction)->Result<Value>,index:usize,url:&str,terms:&[String])->Result<ResearchPage>{
    let reply=dispatch(&BrowserAction::PublicResearchText{terms:terms.to_vec()})?;
    ensure!(reply["verified"]==true&&reply["document_bound"]==true&&reply["url"]==url,
        "public research observation lost its exact document");
    Ok(ResearchPage{number:index as u8+1,url:url.to_owned(),
        title:reply["title"].as_str().context("missing public page title")?.to_owned(),
        passages:serde_json::from_value(reply["passages"].clone())?})
}

#[cfg(any(windows,target_os="linux"))]
const PUBLIC_INDEX:&str="https://en.wikipedia.org";

#[cfg(any(windows,target_os="linux"))]
fn query_value(value:&str)->String{
    value.bytes().map(|byte|if byte.is_ascii_alphanumeric()||matches!(byte,b'-'|b'_'|b'.'|b'~'){
        char::from(byte).to_string()
    }else{format!("%{byte:02X}")}).collect()
}

#[cfg(any(windows,target_os="linux"))]
fn discover_research_sources(
    python:&Path,intent:&str,endpoint:Option<&str>,discover_destination:bool,
    task:&ObjectiveSession<'_>,cancel:&Cancel,
)->Result<(Vec<String>,Option<String>)>{
    if let Some(url)=endpoint{
        crate::browser::public_research_origin(url)?;
        ensure!(!url.contains('?'),"search endpoint must have an explicit path and no existing query");
    }
    task.approve(&format!("Send this instruction to {} to propose public search terms? {}",
        crate::planner::planning_destination()?,crate::approval::display_json(&intent)?))?;
    println!("{}",json!({"event":"model_call_attempt","phase":"public_research_discovery","call":1}));
    let scope=if endpoint.is_some(){DiscoveryScope::PublicWeb}else{DiscoveryScope::Search};
    let DiscoveryPlan{terms:queries,application}=worker::objective_discovery(intent,scope,discover_destination,cancel)?;
    ensure!(application.is_some()==discover_destination,"no unambiguous application destination in request");
    if let Some(name)=&application{crate::app_identity::query_valid(name)?;}
    ensure!((1..=3).contains(&queries.len())&&queries.iter().all(|q|
        !q.trim().is_empty()&&q.len()<=120&&!q.chars().any(char::is_control)),
        "no bounded public search terms were proposed");
    let service=endpoint.unwrap_or(PUBLIC_INDEX);
    task.approve(&format!("Send these exact anonymous public searches to {service}? {}",
        crate::approval::display_json(&queries)?))?;
    let mut selected=Vec::new();
    for term in queries{
        if let Some(url)=endpoint{
            let url=format!("{url}?format=json&categories=general&q={}",query_value(&term));
            let result=crate::browser::public_json_get(python,&url,cancel)?;
            ensure!(result["query"]==term,"search response did not match the requested query");
            let results=result["results"].as_array().context("invalid public search response")?;
            let source=results.iter().take(10).filter_map(|entry|entry["url"].as_str())
                .find(|url|crate::browser::public_research_origin(url).is_ok()&&
                    !selected.iter().any(|old|old==url)).context("public search returned no eligible new result")?;
            selected.push(source.to_owned());
            continue;
        }
        let url=format!("{PUBLIC_INDEX}/w/api.php?action=opensearch&format=json&namespace=0&limit=5&search={}",
            query_value(&term));
        let results=crate::browser::public_json_get(python,&url,cancel)?;
        ensure!(results[0]==term,"search response did not match the requested query");
        let links=results[3].as_array().filter(|links|links.len()<=5).context("invalid search response")?;
        let first=links.first().and_then(Value::as_str).context("public search found no candidate page")?;
        ensure!(first.starts_with(&format!("{PUBLIC_INDEX}/wiki/"))&&
            crate::browser::public_research_origin(first)?==PUBLIC_INDEX,"search candidate is outside the discovery provider");
        if !selected.iter().any(|url|url==first){selected.push(first.to_owned());}
    }
    if endpoint.is_none(){
        task.approve(&format!("Resolve the article identities of these results through the same encyclopedia API? {}",
            crate::approval::display_json(&selected)?))?;
        let mut articles=Vec::new();
        for url in &selected{
            let title=index_title(url)?;
            let endpoint=format!("{PUBLIC_INDEX}/w/api.php?action=query&prop=info&inprop=url&redirects=1&titles={title}&format=json&formatversion=2");
            let response=crate::browser::public_json_get(python,&endpoint,cancel)?;
            let pages=response["query"]["pages"].as_array().filter(|pages|pages.len()==1)
                .context("invalid search article identity response")?;
            ensure!(pages[0]["ns"]==0&&pages[0]["pageid"].as_u64().is_some(),"search result is not an article");
            let article=pages[0]["fullurl"].as_str().context("search article URL missing")?;
            index_title(article)?;
            if !articles.iter().any(|url|url==article){articles.push(article.to_owned());}
        }
        selected=articles;
    }
    Ok((selected,application))
}

#[cfg(any(windows,target_os="linux"))]
fn index_title(url:&str)->Result<&str>{
    ensure!(crate::browser::public_research_origin(url)?==PUBLIC_INDEX,"article origin changed");
    let article=url.strip_prefix("https://en.wikipedia.org/wiki/").filter(|name|!name.is_empty()&&
        name.len()<=200&&!name.contains(['?','#','&','/','|'])).context("invalid encyclopedia article")?;
    // The result supplies an encoded path component. Reject encoded reserved
    // separators before carrying it into the fixed query parameter.
    ensure!(!article.to_ascii_lowercase().contains("%7c"),"multi-article API request denied");
    Ok(article)
}

#[cfg(any(windows,target_os="linux"))]
fn research_tab(index:usize)->String{
    if index==0 {"main".into()}else{format!("research{}",index+1)}
}

#[cfg(any(windows,target_os="linux"))]
fn verify_research_selection(
    observe:&mut dyn FnMut(usize)->Result<ResearchPage>,
    pages:&[ResearchPage],citations:&[Citation],answer:Option<&str>,
)->Result<String>{
    let mut report=String::new();
    if let Some(answer)=answer{
        report.push_str(answer);
        report.push_str("\n\n");
    }
    for (index,page) in pages.iter().enumerate(){
        let fresh=observe(index)?;
        ensure!(fresh.url==page.url&&fresh.title==page.title,"approved public page identity changed");
        if !page.title.trim().is_empty(){
            report.push_str(&page.title);
            report.push('\n');
        }
        report.push_str(&page.url);
        report.push('\n');
        for c in citations.iter().filter(|c|c.page==page.number){
            let index=c.passage as usize-1;
            let old=page.passages.get(index).context("invalid approved passage")?;
            ensure!(fresh.passages.get(index)==Some(old),"approved public passage changed");
            report.push_str("- ");
            report.push_str(old);
            report.push('\n');
        }
        report.push('\n');
    }
    Ok(report)
}

#[cfg(any(windows,target_os="linux"))]
pub(super) fn research(workspace:&Path,cache:&Path,raw:&[u8],cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<()>{
    let request:PublicResearchRequest=serde_json::from_slice(raw)?;
    let PublicResearchOffer{mut urls,discover,discover_destination,python}=request.public_research;
    ensure!(python.is_absolute()&&python.is_file(),"explicit absolute browser interpreter required");
    ensure!((discover&&urls.is_empty())||(!discover&&(1..=3).contains(&urls.len())&&
        urls.iter().collect::<BTreeSet<_>>().len()==urls.len()),"choose discovery or one to three exact public pages");
    RouteQuery{intent:request.intent.clone(),offers:vec![RouteOffer{route:Route::Browser,
        label:"Approved public pages".into()}]}.validate()?;
    #[cfg(not(windows))]
    ensure!(request.desktop.is_none()&&!discover_destination,"public research to native requires Windows");
    ensure!(!discover_destination||(discover&&request.desktop.is_none()&&!names_text_output(&request.intent)
        &&request.checkpoint.is_none()),"discovered destination requires web discovery and one native output");
    if let Some(destination)=&request.desktop{
        destination.window.validate()?;
        ensure!(!names_text_output(&request.intent),"choose a native destination or a workspace copy");
    }
    let standalone;
    let task=if let Some(state)=objective{state.session()}else{
        standalone=ObjectiveSession::start(cancel)?;
        &standalone
    };
    let requirements=objective.map(|state|{
        let answer=state.require(Criterion::Answer);
        let delivery=(request.desktop.is_some()||discover_destination||names_text_output(&request.intent))
            .then(||state.require(Criterion::Delivery));
        (answer,delivery)
    });
    let plan_budget=usize::from(limiter_with_default(3)?);
    let mut escalation=crate::planner::escalation::Budget::load()?;
    let recovery_budget=research_recovery_budget()?;
    // Discovery already spends one planning call. Its native handoff accepts
    // only an exact editable label named by the user and freshly observed.
    let destination_calls=usize::from(!discover&&request.desktop.is_some());
    ensure!(plan_budget>=destination_calls,"public research objective exceeds the configured planning budget");
    let start=Instant::now();
    let mut research_calls=usize::from(discover);
    #[allow(unused_mut)]
    let mut destination_used=0usize;
    let search_endpoint=std::env::var("OPENDIVE_PUBLIC_SEARCH_ENDPOINT").ok().filter(|url|!url.is_empty());
    let mut application=None;
    if discover{
        ensure!(plan_budget>=research_calls+2,"public discovery requires a three-call model budget");
        (urls,application)=discover_research_sources(&python,&request.intent,search_endpoint.as_deref(),
            discover_destination,&task,cancel)?;
    }
    let origin=crate::browser::public_research_origin(&urls[0])?.to_owned();
    let mut learned=false;
    let mut reused=false;
    let mut recipe=None;
    let mut session=None;
    let output_parameter=names_text_output(&request.intent).then(||research_output_parameter(&request.intent)).flatten();
    ensure!(!names_text_output(&request.intent)||output_parameter.is_some(),
        "name exactly one new workspace .txt output");
    if request.checkpoint.is_none()&&(request.use_skills||request.learn){
        let template=output_parameter.as_ref().map_or_else(||request.intent.clone(),|name|
            request.intent.replace(name,"{output}"));
        let destination=request.desktop.as_ref().map(|d|(&d.label,&d.window.class));
        let workspace=Workspace::open(workspace)?;
        let template=crate::workflow_checkpoint::workflow_digest(&serde_json::to_vec(&(
            "research-support-v3",template,urls.as_slice(),destination,&application))?);
        let scope=SkillSession::public_research_scope(&workspace,&template)?;
        if (request.learn||SkillSession::has_public_research(cache,&scope)?)&&
            consent("Open the trusted skill cache for this exact public research template?",cancel)?{
            session=Some(SkillSession::open_public_research(cache,&workspace,scope)?);
        }
    }
    let learned_excerpts=if request.use_skills{
        session.as_ref().map(SkillSession::reuse_public_research).transpose()?.flatten()
    }else{None};
    let mut pause=None;
    let mut receipt=None;
    if let Some(control)=request.checkpoint{
        ensure!(quote_only(&request.intent),"research checkpoint requires quotation-only output");
        let name=match &control{ResearchCheckpoint::Pause{name}|ResearchCheckpoint::Resume{name}=>name};
        crate::workspace::validate_path(name)?;
        ensure!(name.len()>5&&name.ends_with(".json")&&!name.contains(['/', '\\']),
            "research checkpoint must be a cache-root JSON filename");
        let path=Workspace::open(workspace)?.root().join(name);
        let mut payload:Value=serde_json::from_slice(raw)?;
        payload.as_object_mut().context("invalid research checkpoint request")?.remove("checkpoint");
        let digest=crate::workflow_checkpoint::workflow_digest(&serde_json::to_vec(&payload)?);
        let expected=crate::workflow_checkpoint::Checkpoint::for_scope(&digest,workspace,cache)?;
        match control{
            ResearchCheckpoint::Pause{..}=>pause=Some((path,expected)),
            ResearchCheckpoint::Resume{..}=>{
                let checkpoint=crate::workflow_checkpoint::Checkpoint::read(&path,&expected)?;
                let saved:ResearchReceipt=serde_json::from_str(checkpoint.boundary())
                    .context("invalid research checkpoint receipt")?;
                ensure!(saved.before_write&&saved.support_version==3,"checkpoint predates complete-outcome verification");
                receipt=Some(saved);
                task.approve(&format!("Consume this checkpoint and reobserve the public sources before any write? {}",
                    crate::approval::display_json(&path)?))?;
                crate::workflow_checkpoint::claim(&path,cancel)?;
            }
        }
    }
    let terms=research_terms(&request.intent);
    let mut report=None;
    let mut supported_answer=None;
    let mut first_useful=None;
    let mut drive=|observe:&mut dyn FnMut(usize)->Result<ResearchPage>|{
        let pages=(0..urls.len()).map(&mut *observe).collect::<Result<Vec<_>>>()?;
        if let Some(state)=objective{state.observe();}
        let intent=objective.map_or(request.intent.as_str(),Coordinator::intent);
        let mut query=ObjectiveQuery{observation:BrowserQuery{intent:intent.to_owned(),origin:origin.clone(),
            controls:vec![]},verified_requirements:vec![],research:pages,
            research_destination:request.desktop.is_some()||discover_destination,repair:false,rejected_answer:None};
        query.validate()?;
        let resuming=receipt.is_some();
        let cached=if let Some(saved)=receipt.take(){
            Some(saved.resolve(&query.research)?)
        }else{
            let cached=learned_excerpts.as_ref().and_then(|excerpts|ResearchReceipt{
                before_write:true,support_version:3,excerpts:excerpts.clone(),output:output_parameter.clone(),
            }.resolve(&query.research).ok());
            if cached.is_some(){
                reused=true;
                println!("{}",json!({"event":"public_research_skill_resolved","current_sources_verified":true}));
            }
            cached
        };
        ensure!(cached.is_some()||plan_budget>=research_calls+destination_calls+2,
            "research requires selection and independent support checks within the model budget");
        let output=output_parameter.clone();
        let mut cached=cached;
        let mut retried=false;
        let mut repair=false;
        let mut selection_failures=0u8;
        let mut review_failures=0u8;
        let (citations,approved,answer,verified)=loop{
            let proposal=if let Some(saved)=cached.take(){saved}else{
                query.repair=repair;
                task.approve(&format!("Send the instruction and these observed public passages to {} for selection? {}",
                    crate::planner::planning_destination()?,crate::approval::display_json(&query.research_selection_view())?))?;
                research_calls+=1;
                println!("{}",json!({"event":"model_call_attempt","phase":"public_research","call":research_calls}));
                match worker::browser_objective_cloud(&query,cancel,None){
                    Ok(candidate) if !matches!(candidate,BrowserObjective::Abstain{})=>candidate,
                    failed=>{
                        let eligible=matches!(&failed,Ok(BrowserObjective::Abstain{}))||
                            failed.as_ref().is_err_and(|error|error.is::<crate::planner::InvalidPlanningReply>()
                                ||error.is::<worker::BrowserObjectiveRejected>());
                        if eligible{selection_failures+=1;}
                        let delay=match &failed{Ok(_)=>Some(Duration::ZERO),Err(error)=>research_retry_delay(error)};
                        if let Some(delay)=delay.filter(|_|!retried&&!repair&&
                            research_calls+destination_calls+2<=plan_budget+recovery_budget){
                            task.approve("Selection stopped before any write. Refresh the same approved pages and try again once?")?;
                            wait_for_research_retry(&task,delay)?;
                            for (index,page) in query.research.iter_mut().enumerate(){*page=observe(index)?;}
                            query.validate()?;
                            retried=true;
                            println!("{}",json!({"event":"public_research_reobserved","pages":query.research.len()}));
                            continue;
                        }
                        if eligible{
                            if let Some(profile)=approve_escalation(&task,&mut escalation,selection_failures,
                                "public_research_selection",&query.research_selection_view())?{
                                worker::browser_objective_cloud(&query,cancel,Some(profile))?
                            }else{failed?}
                        }else{failed?}
                    }
                }
            };
            let BrowserObjective::Research{citations,answer,..}=proposal else{
                anyhow::bail!("planner abstained from the public research objective");
            };
            let answer=answer.filter(|_|!quote_only(&request.intent));
            let citations=citations.iter().map(|proposal|proposal.resolve(&query.research)).collect::<Result<Vec<_>>>()?;
            ensure!(citations.iter().collect::<BTreeSet<_>>().len()==citations.len(),"repeated public excerpt");
            let approved=query.research.iter().map(|page|{
                let mut chosen=citations.iter().filter(|citation|citation.page==page.number).peekable();
                ensure!(chosen.peek().is_some(),"research proposal omitted an approved page");
                let extracts=chosen.map(|c|page.passages.get(c.passage as usize-1).context("unobserved passage"))
                    .collect::<Result<Vec<_>>>()?;
                Ok(ResearchPage{number:page.number,url:page.url.clone(),title:page.title.clone(),
                    passages:extracts.into_iter().cloned().collect()})
            }).collect::<Result<Vec<_>>>()?;
            task.approve(&format!("Verify these selected public excerpts for the objective? {}",
                crate::approval::display_json(&approved)?))?;
            let verified=verify_research_selection(observe,&query.research,&citations,answer.as_deref())?;
            if !reused&&!resuming{
                let destination=if request.desktop.is_some()||discover_destination{ResearchDestination::Native}
                    else if output.is_some(){ResearchDestination::Workspace}else{ResearchDestination::Display};
                let support=ResearchSupportQuery{intent:request.intent.clone(),sources:approved.clone(),answer:answer.clone(),destination};
                task.approve(&format!("Send the rechecked excerpts to {} for an independent support decision? {}",
                    crate::planner::planning_destination()?,crate::approval::display_json(&support.review_view())?))?;
                research_calls+=1;
                println!("{}",json!({"event":"model_call_attempt","phase":"public_research_support","call":research_calls}));
                let first=match worker::research_support(&support,cancel,None){
                    Err(error) if !retried&&research_calls+destination_calls<plan_budget+recovery_budget
                        &&(answer.is_none()||!error.is::<crate::planner::InvalidPlanningReply>())=>{
                        if let Some(delay)=research_retry_delay(&error){
                            if error.is::<crate::planner::InvalidPlanningReply>(){review_failures+=1;}
                            task.approve("The reviewer did not return a usable decision. Retry the same independent review once?")?;
                            wait_for_research_retry(&task,delay)?;
                            retried=true;
                            research_calls+=1;
                            println!("{}",json!({"event":"model_call_attempt","phase":"public_research_support","call":research_calls}));
                            worker::research_support(&support,cancel,None)
                        }else{Err(error)}
                    }
                    decision=>decision,
                };
                if matches!(&first,Ok(ResearchDecision::Insufficient))||
                    first.as_ref().is_err_and(|error|error.is::<crate::planner::InvalidPlanningReply>()){
                    review_failures+=1;
                }
                let decision=if matches!(&first,Ok(ResearchDecision::Insufficient))||
                    first.as_ref().is_err_and(|error|error.is::<crate::planner::InvalidPlanningReply>()){
                    if let Some(profile)=approve_escalation(&task,&mut escalation,review_failures,
                        "public_research_support",&support.review_view())?{
                        worker::research_support(&support,cancel,Some(profile))
                    }else{first}
                }else{first};
                let decision=match decision{
                    Err(error) if answer.is_some()&&error.is::<crate::planner::InvalidPlanningReply>()
                        &&!repair&&research_calls+destination_calls+2<=plan_budget+recovery_budget=>{
                        println!("{}",json!({"event":"public_research_coverage_rejected",
                            "reason":"unbound_review_proof","effect_dispatched":false}));
                        ResearchDecision::Insufficient
                    }
                    result=>result?,
                };
                println!("{}",json!({"event":"public_research_review","decision":decision,"effect_dispatched":false}));
                if decision==ResearchDecision::Insufficient&&!repair&&
                    research_calls+destination_calls+2<=plan_budget+recovery_budget{
                    task.approve("The evidence review found a gap. Refresh the approved pages and try one revised selection?")?;
                    for (index,page) in query.research.iter_mut().enumerate(){*page=observe(index)?;}
                    query.validate()?;
                    query.rejected_answer=answer.clone();
                    repair=true;
                    continue;
                }
                ensure!(decision==ResearchDecision::Supported,"verified source text does not establish the requested research outcome");
            }
            break (citations,approved,answer,verified);
        };
        if let Some((state,(criterion,_)))=objective.zip(requirements){
            state.verify(criterion);
            state.read(json!({"answer":answer,"sources":approved}));
        }
        println!("{}",json!({"event":"public_research_support_verified","cached":reused||resuming}));
        first_useful=Some(start.elapsed().as_micros());
        if let Some((path,checkpoint))=pause.take(){
            ensure!(output.is_some()||request.desktop.is_some(),"research checkpoint requires a pending write");
            ensure!(answer.is_none(),"generated comparisons cannot be checkpointed");
            task.approve(&format!("Save a checkpoint before the research output? No destination has been written. {}",
                crate::approval::display_json(&path)?))?;
            let boundary=serde_json::to_string(&ResearchReceipt::from_observations(&query.research,&citations,output)?)?;
            ensure!(boundary.len()<=730,"research checkpoint receipt exceeds the durable record budget");
            checkpoint.write(&path,&boundary,cancel)?;
            if let Some(state)=objective{state.checkpointed();}
            return Ok(());
        }
        if let Some(path)=output{
            save_verified_output(workspace,task,&request.intent,&path,&verified,objective,||
                verify_research_selection(observe,&query.research,&citations,answer.as_deref()))?;
        }
        #[cfg(windows)]
        if request.desktop.is_some()||discover_destination{
            let compact=|text:&str|text.split_whitespace().collect::<Vec<_>>().join(" ");
            let expected=compact(&verified);
            let mut reread=||verify_research_selection(observe,&query.research,&citations,answer.as_deref())
                .map(|fresh|compact(&fresh));
            let activated=application.as_ref().map(|name|native_objective::activate_application(name,&task,cancel)).transpose()?;
            let destination=match (&request.desktop,&activated){
                (Some(destination),None)=>destination.clone(),
                (None,Some(activated))=>native_objective::activated_offer(application.as_deref().unwrap(),&activated.window),
                _=>anyhow::bail!("native destination is unavailable"),
            };
            destination_used=native_objective::research_transfer(workspace,cache,request.intent.clone(),destination,
                activated.as_ref().map(|app|(&app.window,app.epoch)),
                native_objective::ResearchTransfer{expected:&expected,reread:&mut reread,exact_label:discover},cancel,objective)?;
        }
        if session.is_some()&&request.learn&&!reused&&answer.is_none(){
            recipe=Some(ResearchReceipt::from_observations(&query.research,&citations,None)?.excerpts);
        }
        report=Some(approved);
        supported_answer=answer;
        Ok(())
    };
    let result=crate::browser::public_research_session(&python,&urls,cancel,&mut |dispatch|{
            let mut opened=0;
            let mut active=0;
            drive(&mut |index|{
                if index==opened{
                    let action=if index==0{BrowserAction::Open{url:urls[0].clone()}}else{
                        BrowserAction::OpenPublicResearchTab{tab:research_tab(index),from:urls[active].clone(),url:urls[index].clone()}
                    };
                    dispatch(&action)?;
                    opened+=1;
                }else if index!=active{
                    dispatch(&BrowserAction::SwitchTab{tab:research_tab(index),from:urls[active].clone(),
                        expected_url:urls[index].clone()})?;
                }
                active=index;
                observe_research_page(dispatch,index,&urls[index],&terms)
            })
        });
    if let Err(error)=result{
        println!("{}",json!({"event":"public_research_stopped","task_completed":false,"approval_us":task.approval_us()}));
        return Err(error.context("public research objective stopped"));
    }
    if report.is_none(){
        println!("{}",json!({"event":"public_research_paused","task_completed":false,
            "model_calls":research_calls+escalation.calls(),"escalation_calls":escalation.calls(),
            "approval_us":task.approval_us(),"effects_pending":true}));
        return Ok(());
    }
    if let (Some(session),Some(recipe))=(&mut session,recipe){
        if consent("Store the verified research recipe with public excerpt fingerprints and output parameter only?",cancel)?{
            cancel.check()?;
            match session.learn_verified_public_research(recipe){
                Ok(stored)=>learned=stored,
                Err(error)=>println!("{}",json!({"event":"objective_skill_storage_failed","reason":error.to_string()})),
            }
        }
    }
    if let Some((state,(_,delivery)))=objective.zip(requirements){
        if let Some(slot)=delivery{state.verify(slot);}
        state.accept_original();
    }
    println!("{}",json!({"event":"public_research_verified","verified":true,"reads":report,"answer":supported_answer,
        "verified_pages":urls.len(),"model_calls":research_calls+destination_used+escalation.calls(),
        "escalation_calls":escalation.calls(),"learned":learned,"reused":reused,
        "approval_us":task.approval_us(),
        "first_useful_verified_us":first_useful,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

#[cfg(any(windows,target_os="linux"))]
pub(super) fn run(workspace:&Path,request:RoutedRequest,cancel:&Cancel,objective:Option<&Coordinator<'_>>)->Result<()>{
    let budget=limiter()?;
    if budget==0{
        println!("{}",json!({"event":"browser_objective_stopped","reason":"planning_budget_zero",
            "verified_actions":0,"task_completed":false,"model_calls":0}));
        anyhow::bail!("objective planning requires one model call and the configured budget is zero");
    }
    let browser=request.browser.context("objective planning requires one selected local browser page")?;
    let start=Instant::now();
    let standalone;
    let task=if let Some(state)=objective{state.session()}else{
        standalone=ObjectiveSession::start(cancel)?;
        &standalone
    };
    let mut escalation=crate::planner::escalation::Budget::load()?;
    let mut failed_contracts=0u8;
    let mut model_calls=0u8;
    let mut verified_actions=0usize;
    let mut first_useful=None;
    let mut reads=Vec::new();
    let within_budget=||task.check();
    let approve=|prompt:&str|task.approve(prompt);
    let attempt=crate::browser::workflow_session(&browser.python,&browser.origin,cancel,&mut |dispatch|{
        let navigate=BrowserAction::Navigate{url:browser.url.clone(),expected_title:browser.expected_title.clone()};
        approve(&format!("Open this exact isolated page for the objective? {}",crate::approval::display_json(&navigate)?))?;
        dispatch(&navigate)?;
        approve(&format!("Inspect live controls locally for this browser objective? {}",
            crate::approval::display_json(&json!({"origin":browser.origin,"maximum_observations":16}))?))?;
        let query_from=|value:&Value|->Result<BrowserQuery>{
            let query=BrowserQuery{intent:request.intent.clone(),origin:browser.origin.clone(),
                controls:serde_json::from_value(value["controls"].clone())?};
            query.validate()?;
            Ok(query)
        };
        let mut query=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
        if let Some(state)=objective{state.observe();}
        let mut verified=Vec::new();
        let mut observed_requirements=Vec::new();
        let mut witness_values=Vec::new();
        let mut output=None;
        loop{
            ensure!(model_calls<budget,"browser objective planning budget exhausted before the remaining goal could be verified");
            let planning=ObjectiveQuery{observation:query.clone(),verified_requirements:verified.clone(),
                research:vec![],research_destination:false,repair:false,rejected_answer:None};
            approve(&format!("Send the instruction, verified requirements and current control metadata to {}? {}",
                crate::planner::planning_destination()?,crate::approval::display_json(&planning)?))?;
            model_calls+=1;
            println!("{}",json!({"event":"model_call_attempt","phase":"browser_objective","call":model_calls}));
            let primary=worker::browser_objective_cloud(&planning,cancel,None);
            let proposal=if matches!(&primary,Ok(BrowserObjective::Abstain{}))||
                primary.as_ref().is_err_and(|error|error.is::<crate::planner::InvalidPlanningReply>()
                    ||error.is::<worker::BrowserObjectiveRejected>()){
                failed_contracts+=1;
                if let Some(profile)=approve_escalation(&task,&mut escalation,failed_contracts,"browser_objective",&planning)?{
                    worker::browser_objective_cloud(&planning,cancel,Some(profile))?
                }else{primary?}
            }else{primary?};
            within_budget()?;
            let (goals,follow_up)=match proposal{
                BrowserObjective::Form{goals,follow_up}=>(goals,follow_up),
                BrowserObjective::Satisfied{} if !verified.is_empty()=>{
                    approve("The planner found no remaining supported requirements. Check the already-approved outcomes and finish?")?;
                    break;
                }
                _=>anyhow::bail!("planner abstained; objective unsupported or ambiguous"),
            };
            ensure!(verified.len()+goals.len()<=4,"total browser objective field budget");
            goals[0].resolve(&query.controls)?;
            for (index,goal) in goals.iter().enumerate(){
                if let FieldGoal::Read{output:Some(path),..}=goal{
                    ensure!(output.is_none()&&names_output(&request.intent,path),"invalid or repeated objective output");
                    output=Some((goal.clone(),path.clone(),verified.len()+index));
                }
                ensure!(!verified.iter().any(|prior|prior.label()==goal.label()),"planner repeated a verified target");
                if query.controls.iter().any(|control|control.label==goal.label()){
                    goal.resolve(&query.controls)?;
                }
            }
            approve(&format!("Approve these exact outcome requirements for the original instruction? Each mutation and source file still needs approval. {}",
                crate::approval::display_json(&json!({"instruction":request.intent,"requirements":goals,"follow_up":follow_up}))?))?;
            for goal in &goals{
                let slot=objective.map(|state|state.require(Criterion::ObservedOutcome));
                within_budget()?;
                let current=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
                let control=goal.resolve(&current.controls)?;
                let id=control.selector.clone();
                let mut source=None;
                let (value,action)=match goal{
                    FieldGoal::Fill{value,..}=>(Some(value.clone()),Some(BrowserAction::Fill{id:id.clone(),value:value.clone()})),
                    FieldGoal::FillFromFile{path,..}=>{
                        let scope=Workspace::open(workspace)?;
                        let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
                        let read=Action::Read{path:path.clone()};
                        approve(&format!("Read this exact workspace file for the approved browser field? {}",
                            crate::approval::display_json(&json!({"workspace":scope.root(),"action":read,"field":goal.label()}))?))?;
                        let observed=worker::action(&scope,policy,&read,cancel)?;
                        let value=observed["text"].as_str().context("missing approved source text")?.to_owned();
                        transfer_value(&value)?;
                        source=Some((scope,policy,read));
                        (Some(value.clone()),Some(BrowserAction::Fill{id:id.clone(),value}))
                    }
                    FieldGoal::Select{value,..}=>(Some(value.clone()),Some(BrowserAction::Select{id:id.clone(),value:value.clone()})),
                    FieldGoal::Checkbox{checked,..}=>(None,Some(if *checked{BrowserAction::Check{id:id.clone()}}
                        else{BrowserAction::Uncheck{id:id.clone()}})),
                    FieldGoal::Read{..}=>(Some(control.text.clone()),None),
                };
                let matched=match goal{
                    FieldGoal::Checkbox{checked,..}=>control.checked==Some(*checked),
                    FieldGoal::Read{..}=>false,
                    _=>dispatch(&BrowserAction::ProbeValue{id:id.clone(),expected:value.clone().context("missing value witness")?})?["matched"]==true,
                };
                if !matched{
                    if let Some(action)=action{
                        approve(&format!("Approve exact browser action in this document? {}",crate::approval::display_json(&action)?))?;
                        let fresh=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
                        let fresh_control=goal.resolve(&fresh.controls)?;
                        ensure!(fresh_control.selector==id,"approved browser target changed before dispatch");
                        if let Some((scope,policy,read))=&source{
                            let latest=worker::action(scope,*policy,read,cancel)?;
                            ensure!(latest["text"].as_str()==value.as_deref(),"approved source changed before dispatch");
                        }
                        within_budget()?;
                        let now_matched=match goal{
                            FieldGoal::Checkbox{checked,..}=>fresh_control.checked==Some(*checked),
                            _=>dispatch(&BrowserAction::ProbeValue{id:id.clone(),expected:value.clone()
                                .context("missing pre-dispatch value witness")?})?["matched"]==true,
                        };
                        if !now_matched{
                            if let Some(state)=objective{state.dispatch_mutation()?;}
                            dispatch(&action)?;
                            if let Some(state)=objective{state.verify_mutation();}
                            verified_actions+=1;
                        }
                    }else{
                        dispatch(&BrowserAction::Read{id:id.clone(),expected:value.clone().context("missing read witness")?})?;
                        reads.push(json!({"label":goal.label(),"text":value}));
                    }
                    first_useful.get_or_insert_with(||start.elapsed().as_micros());
                }
                witness_values.push(value);
                observed_requirements.push(slot);
                verified.push(goal.clone());
                println!("{}",json!({"event":"browser_objective_step_checked","requirements_checked":witness_values.len(),
                    "verified_actions":verified_actions}));
            }
            let fresh=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
            let revealed=fresh.controls.iter().any(|control|{
                !matches!(control.kind,ControlKind::Text)
                    &&!control.label.is_empty()
                    &&!query.controls.iter().any(|prior|prior.label==control.label)
                    &&!verified.iter().any(|goal|goal.label()==control.label)
            });
            query=fresh;
            if !revealed&&!follow_up{break;}
            println!("{}",json!({"event":"browser_objective_replan","newly_visible_controls":revealed,
                "verified_requirements":verified.len()}));
        }
        let final_state=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
        for ((goal,value),slot) in verified.iter().zip(&witness_values).zip(&observed_requirements){
            within_budget()?;
            let field=goal.resolve(&final_state.controls)?;
            match goal{
                FieldGoal::Checkbox{checked,..}=>ensure!(field.checked==Some(*checked),"final checkbox outcome changed"),
                FieldGoal::Read{..}=>ensure!(Some(field.text.as_str())==value.as_deref(),"final text outcome changed"),
                _=>{
                    let result=dispatch(&BrowserAction::ProbeValue{id:field.selector.clone(),expected:value.as_ref().context("missing outcome witness")?.clone()})?;
                    ensure!(result["matched"]==true,"final field outcome changed");
                }
            }
            if let Some((state,slot))=objective.zip(*slot){state.verify(slot);}
        }
        if let Some((goal,path,index))=output{
            let expected=witness_values[index].as_deref().context("output read missing")?;
            let selector=&goal.resolve(&final_state.controls)?.selector;
            let delivery=objective.map(|state|state.require(Criterion::Delivery));
            save_verified_output(workspace,task,&request.intent,&path,expected,objective,||{
                let fresh=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
                let field=goal.resolve(&fresh.controls)?;
                ensure!(&field.selector==selector,"output source control changed");
                let current=field.text.clone();
                dispatch(&BrowserAction::Read{id:field.selector.clone(),expected:current.clone()})?;
                Ok(current)
            })?;
        }
        Ok(())
    });
    if let Err(error)=attempt{
        println!("{}",json!({"event":"browser_objective_stopped","verified_actions":verified_actions,
            "task_completed":false,"model_calls":usize::from(model_calls)+escalation.calls(),
            "escalation_calls":escalation.calls(),"approval_us":task.approval_us(),
            "elapsed_us":start.elapsed().as_micros()}));
        return Err(error.context("browser objective stopped; previously approved effects may persist"));
    }
    within_budget()?;
    println!("{}",json!({"event":"browser_objective_verified","verified":true,"scope":"approved document outcome",
        "verified_actions":verified_actions,"reads":reads,"model_calls":usize::from(model_calls)+escalation.calls(),
        "escalation_calls":escalation.calls(),"approval_us":task.approval_us(),
        "first_useful_verified_us":first_useful,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn independent_review_requires_bound_evidence_and_every_source(){
        let query=ResearchSupportQuery{intent:"State the delivery date and name the carrier. Export the answer.".into(),
            sources:vec![ResearchPage{number:1,url:"https://example.org/report".into(),title:"Report".into(),
                passages:vec!["The carrier is Parcel Delivery and delivery is on 12 May.".into()]},
                ResearchPage{number:2,url:"https://example.org/order".into(),title:"Order".into(),
                passages:vec!["Delivery is on 12 May.".into()]}],
            answer:Some("Delivery is on 12 May. The carrier is Parcel Delivery.".into()),
            destination:ResearchDestination::Workspace};
        let coverage=json!([
            {"request_excerpt":"delivery date","answer_excerpt":"Delivery is on 12 May",
              "source_excerpt":"delivery is on 12 May","evidence_id":[1,1]},
            {"request_excerpt":"name the carrier","answer_excerpt":"The carrier is Parcel Delivery",
              "source_excerpt":"The carrier is Parcel Delivery","evidence_id":[1,1]}
        ]);
        let verify=|decision:&str,evidence:Value|query.verify(serde_json::from_value(
            json!({"decision":decision,"evidence":evidence,
                "coverage":if decision=="supported"{coverage.clone()}else{json!([])}})).unwrap());
        assert_eq!(verify("supported",json!([[1,1],[2,1]])).unwrap(),ResearchDecision::Supported);
        assert_eq!(verify("insufficient",json!([])).unwrap(),ResearchDecision::Insufficient);
        for evidence in [json!([[1,1]]),json!([[1,1],[1,1],[2,1]]),json!([[1,1],[2,2]])]{
            assert!(verify("supported",evidence).is_err());
        }
        assert!(verify("insufficient",json!([[1,1]])).is_err());
        let mut raw=json!({"decision":"supported","evidence":[[1,1],[2,1]],"coverage":coverage});
        raw["coverage"][0]["answer_excerpt"]=json!("Delivery is on 15 May");
        assert!(query.verify(serde_json::from_value(raw).unwrap()).is_err());
    }

    #[test]
    fn quotation_review_withholds_delivery_on_a_bare_heading(){
        let mut query=ResearchSupportQuery{intent:"Quote only the details of the transport mechanism.".into(),
            sources:vec![ResearchPage{number:1,url:"https://example.org/transport".into(),title:"Report".into(),
                passages:vec!["Specifications for the transport mechanism".into()]}],
            answer:None,destination:ResearchDestination::Workspace};
        let supported=||ResearchCoverage{decision:ResearchDecision::Supported,evidence:vec![(1,1)],coverage:vec![]};
        assert_eq!(query.verify(supported()).unwrap(),ResearchDecision::Insufficient);
        query.sources[0].passages[0]="The transport uses three separate channels.".into();
        assert_eq!(query.verify(supported()).unwrap(),ResearchDecision::Supported);
        query.sources[0].passages[0]="The transport uses three channels. The channel assignments follow:".into();
        assert_eq!(query.verify(supported()).unwrap(),ResearchDecision::Supported);
        query.sources[0].passages[0]="(The transport uses three separate channels.)".into();
        assert_eq!(query.verify(supported()).unwrap(),ResearchDecision::Supported);
        query.sources[0].passages[0]="| Property | Transport channels | Value | 3 |".into();
        assert_eq!(query.verify(supported()).unwrap(),ResearchDecision::Supported);
    }

    #[test]
    fn cooldown_does_not_retry_rate_limits_or_long_provider_delays(){
        let status=|code,retry_after_secs|crate::planner::PlanningHttp{code,retry_after_secs}.into();
        assert_eq!(recovery_delay(&status(503,None)),Some(Duration::from_millis(500)));
        assert_eq!(recovery_delay(&status(503,Some(2))),Some(Duration::from_secs(2)));
        assert!(recovery_delay(&status(503,Some(5))).is_none());
        assert!(recovery_delay(&status(429,Some(1))).is_none());
    }

    #[cfg(any(windows,target_os="linux"))]
    #[test]
    fn semantic_research_receipt_requires_support_and_exact_source(){
        let mut pages=[ResearchPage{number:1,url:"https://example.org/one".into(),title:"Title".into(),
            passages:vec!["Substantive public evidence.".into()]}];
        let receipt=||ResearchReceipt::from_observations(&pages,&[Citation{page:1,passage:1}],None).unwrap();
        let mut unchecked=receipt();
        unchecked.support_version=1;
        assert!(unchecked.resolve(&pages).is_err());
        let checked=receipt();
        pages[0].url="https://example.org/two".into();
        assert!(checked.resolve(&pages).is_err());
    }

    #[cfg(any(windows,target_os="linux"))]
    #[test]
    fn public_search_term_is_one_query_value(){
        assert_eq!(query_value("a&other=é+#"),"a%26other%3D%C3%A9%2B%23");
    }

    #[test]
    fn public_citation_literals_must_match_one_observed_passage(){
        let pages=[ResearchPage{number:1,url:"https://example.org/".into(),title:"Source".into(),
            passages:vec!["Exact public excerpt".into(),"Repeated".into(),"Repeated".into()]}];
        let exact=CitationProposal::ExactText("Exact public excerpt".into());
        assert_eq!(exact.resolve(&pages).unwrap(),Citation{page:1,passage:1});
        assert!(CitationProposal::ExactText("Repeated".into()).resolve(&pages).is_err());
        assert!(CitationProposal::ExactText("Invented".into()).resolve(&pages).is_err());
    }

    #[test]
    fn research_citations_are_distinct_and_output_is_workspace_scoped(){
        let sample=json!({"kind":"research","citations":[{"page":1,"passage":2}],"output":"evidence.txt"});
        let plan:BrowserObjective=serde_json::from_value(sample.clone()).unwrap();
        assert!(plan.validate().is_ok());
        for bad in [
            json!({"kind":"research","citations":[{"page":1,"passage":2},{"page":1,"passage":2}]}),
            json!({"kind":"research","citations":[{"page":1,"passage":2}],"output":"../evidence.txt"}),
        ]{
            let plan:BrowserObjective=serde_json::from_value(bad).unwrap();
            assert!(plan.validate().is_err());
        }
    }


    #[test]
    fn objective_requires_bounded_distinct_labels_and_literal_root_sources(){
        let valid:BrowserObjective=serde_json::from_value(json!({"kind":"form","follow_up":false,"goals":[
            {"kind":"fill_from_file","label":"Description","path":"note.txt"},
            {"kind":"checkbox","label":"Ready","checked":true}
        ]})).unwrap();
        assert!(valid.validate().is_ok());
        for goals in [
            json!([{"kind":"fill_from_file","label":"Description","path":"nested/note.txt"}]),
            json!([{"kind":"fill","label":"Description","value":"ok"},{"kind":"read","label":"Description"}]),
            json!([]),
        ]{
            let objective:BrowserObjective=serde_json::from_value(json!({"kind":"form","follow_up":false,"goals":goals})).unwrap();
            assert!(objective.validate().is_err());
        }
        assert!(serde_json::from_value::<BrowserObjective>(json!({"kind":"form","follow_up":false,"goals":[
            {"kind":"read","label":"Description","selector":"invented"}
        ]})).is_err());
    }

    #[test]
    fn output_requires_an_exact_named_workspace_text_file(){
        for (intent,path) in [
            ("Save the display to result.txt.","result.txt"),
            ("Export the result to \"written result.txt\".","written result.txt"),
        ]{
            assert!(names_text_output(intent));
            assert!(names_output(intent,path));
            assert!(validate_output_name(path).is_ok());
        }
        for intent in ["Save to sub/result.txt","Save to my-result.txt","Save to result.txt.exe"]{
            assert!(!names_output(intent,"result.txt"));
        }
        for path in ["../result.txt","sub/result.txt","C:\\result.txt","result.txt.exe"]{
            assert!(validate_output_name(path).is_err());
        }
        assert!(!names_text_output("Fill the subject from source.txt"));
    }

    #[test]
    fn goal_uses_new_selector_only_for_a_unique_compatible_label(){
        let goal=FieldGoal::Select{label:"Priority".into(),value:"High".into()};
        let control=BrowserControl{selector:"dom_id:new".into(),kind:ControlKind::Select,label:"Priority".into(),
            text:String::new(),options:vec!["High".into()],checked:None};
        assert_eq!(goal.resolve(std::slice::from_ref(&control)).unwrap().selector,"dom_id:new");
        assert!(goal.resolve(&[control.clone(),control.clone()]).is_err());
        let mut changed=control;
        changed.options.clear();
        assert!(goal.resolve(&[changed]).is_err());
    }
}
