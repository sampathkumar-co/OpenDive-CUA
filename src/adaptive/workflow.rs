//! A planner's split of one instruction into scoped stages, conditions and
//! declared data sources. Every rule here is checked against the user's own
//! words, so a proposal can never add, drop, reorder or reverse a clause.
use super::{goal_agent::names_output,workspace_targets,Deserialize,Route,RouteQuery,Serialize};
use anyhow::{ensure,Context,Result};

const MAX_STAGES:usize=6;

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkflowStage{
    pub(super) route:Route,
    pub(super) intent:String,
    /// Another offered scope whose observed value this stage carries across.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) source:Option<Route>,
    /// Makes this stage a condition: a fact to observe, not an operation.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) check:Option<StageCheck>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) when:Option<StageCondition>,
}

/// A root name that exists, or a labelled control that shows an exact text.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StageCheck{
    pub(super) target:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) expected:Option<String>,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StageCondition{pub(super) stage:usize,pub(super) equals:bool}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum WorkflowProposal{Stages{stages:Vec<WorkflowStage>},Abstain{}}

/// Data flows for which a scoped broker verifies both ends.
pub(super) fn carries(source:Route,destination:Route)->bool{
    matches!((source,destination),(Route::Filesystem,Route::Browser|Route::Desktop)
        |(Route::Browser,Route::Filesystem|Route::Desktop)|(Route::Desktop,Route::Filesystem))
}

pub(crate) fn validate_workflow(query:&RouteQuery,proposal:&WorkflowProposal)->Result<()>{
    query.validate()?;
    let WorkflowProposal::Stages{stages}=proposal else{return Ok(());};
    ensure!((1..=MAX_STAGES).contains(&stages.len()),"workflow stage budget");
    let offered=|route:Route|query.offers.iter().any(|offer|offer.route==route);
    for stage in stages{
        ensure!(offered(stage.route)&&stage.source.is_none_or(offered),"unoffered workflow scope");
        ensure!(stage.source.is_none_or(|source|carries(source,stage.route)),"unsupported transfer between workflow scopes");
        ensure!(!stage.intent.trim().is_empty()&&stage.intent.len()<=2048&&!stage.intent.chars().any(char::is_control),
            "invalid workflow stage intent");
    }
    ensure!(serde_json::to_vec(proposal)?.len()<=16384,"workflow proposal budget");
    bind(&query.intent,stages)
}

fn words(text:&str)->impl Iterator<Item=String>+'_{
    text.split_whitespace().map(|word|word.trim_matches(|c:char|!c.is_alphanumeric()&&c!='\u{0}').replace('’',"'").to_lowercase())
        .filter(|word|!word.is_empty())
}

/// The observed truth that satisfies a condition as the user worded it. Any
/// word outside this small grammar might compare, quantify or combine facts.
fn condition_polarity(route:Route,clause:&str,check:&StageCheck)->Result<bool>{
    const OPENERS:[&str;8]=["if","when","unless","only","provided","assuming","as","should"];
    const NEUTRAL:[&str;40]=["only","provided","assuming","as","long","should","that","if","when","unless","the","a","an","there","is","are","does","do","file","folder","document","named",
        "called","exists","exist","present","available","found","in","on","my","this","workspace","page","form","screen","browser",
        "currently","already","selected"];
    const TEXT:[&str;18]=["field","value","text","label","says","say","reads","read","shows","show","displays","display","equals","equal","to","set","marked","state"];
    const NEGATIVE:[&str;8]=["not","no","isn't","doesn't","don't","missing","absent","unless"];
    // Replace the first mention, so its words are not read as grammar.
    fn without(text:&str,mention:&str)->Option<String>{
        let (haystack,needle)=(text.to_lowercase(),mention.to_lowercase());
        // Lowercasing may change lengths outside ASCII. Such names stay exact.
        let start=if haystack.len()==text.len()&&needle.len()==mention.len(){haystack.find(&needle)}else{text.find(mention)}?;
        Some(format!("{} \u{0} {}",&text[..start],&text[start+mention.len()..]))
    }
    ensure!(!check.target.is_empty()&&check.target.len()<=256,"invalid workflow condition target");
    let text=match (route,&check.expected){
        (Route::Filesystem,None)=>{
            ensure!(!check.target.contains(['/','\\'])&&check.target!="."&&crate::workspace::validate_path(&check.target).is_ok()
                &&workspace_targets::binds(clause,&check.target,&[],true),"condition does not name its workspace file");
            without(clause,&check.target)
        }
        (Route::Browser|Route::Desktop,Some(expected))=>{
            ensure!(names_output(&clause.to_lowercase(),&check.target.to_lowercase()),"condition does not name its control");
            let rest=without(clause,&check.target).context("condition does not name its control")?;
            ensure!(!expected.is_empty()&&expected.len()<=512&&names_output(&rest,expected),"condition does not state its expected text");
            rest.find(expected.as_str()).map(|start|format!("{} \u{0} {}",&rest[..start],&rest[start+expected.len()..]))
        }
        _=>anyhow::bail!("a file condition checks existence and a control condition checks exact text"),
    }.context("condition does not name its target")?;
    let mut negative=false;
    let mut leading=true;
    for word in words(&text).filter(|word|!word.contains('\u{0}')){
        ensure!(!leading||OPENERS.contains(&word.as_str()),"a condition must begin with its own conditional word");
        leading=false;
        let negation=NEGATIVE.contains(&word.as_str());
        ensure!(negation||NEUTRAL.contains(&word.as_str())||route!=Route::Filesystem&&TEXT.contains(&word.as_str()),
            "unsupported condition wording: {word}");
        negative^=negation;
    }
    ensure!(!leading,"a condition must begin with its own conditional word");
    Ok(!negative)
}

/// An operation must not carry a condition that no declared edge enforces.
fn hides_condition(route:Route,intent:&str)->bool{
    !(route==Route::Filesystem&&super::exact_workspace_question(intent).is_some())&&super::wording::conditional(intent)
}

fn bind(intent:&str,stages:&[WorkflowStage])->Result<()>{
    // A leading condition governs its whole sentence, and "otherwise" the rest of it.
    let mut scope:Option<(usize,bool)>=None;
    let mut remaining=intent.trim();
    let mut conditions=vec![None;stages.len()];
    for (index,stage) in stages.iter().enumerate(){
        ensure!(stage.check.is_none()||stage.when.is_none()&&stage.source.is_none(),"a condition cannot depend on another stage");
        if let Some(check)=&stage.check{conditions[index]=Some(condition_polarity(stage.route,&stage.intent,check)?);}
        else{ensure!(!hides_condition(stage.route,&stage.intent),"stage {} hides a condition",index+1);}
    }
    let mut used=vec![false;stages.len()];
    for (index,stage) in stages.iter().enumerate(){
        if index>0{
            let trimmed=remaining.trim_start_matches([',',';','.','!','?',' ']);
            let separator=&remaining[..remaining.len()-trimmed.len()];
            if separator.contains([';','.','!','?'])||stages[index-1].intent.ends_with([';','.','!','?']){scope=None;}
            remaining=trimmed;
            for _ in 0..3{
                if remaining.starts_with(stage.intent.as_str()){break;}
                let Some((word,tail))=remaining.split_once(char::is_whitespace) else{break;};
                match word.trim_end_matches(',').to_lowercase().as_str(){
                    "and"|"then"=>{}
                    "otherwise"|"else"=>{
                        let (check,truth)=scope.context("an alternative needs the condition in its own sentence")?;
                        scope=Some((check,!truth));
                    }
                    _=>break,
                }
                remaining=tail.trim_start();
            }
        }
        remaining=remaining.strip_prefix(stage.intent.as_str()).context("workflow stages must copy every clause of the original instruction in order")?;
        ensure!(remaining.is_empty()||remaining.starts_with([',',';','.',' ','?','!'])||stage.intent.ends_with([',',';','.','?','!']),
            "workflow stage must end at an original clause boundary");
        let declared=stage.when.as_ref().map(|when|->Result<_>{
            let check=when.stage.checked_sub(1).filter(|check|conditions.get(*check).is_some_and(Option::is_some))
                .context("a stage may depend only on a condition stage")?;
            used[check]=true;
            Ok((check,when.equals))
        }).transpose()?;
        if let Some(truth)=conditions[index]{
            ensure!(scope.is_none(),"nested conditions need separate sentences");
            // "Do this if that": the condition belongs to the operation just before it.
            let trailing=index>0&&stages[index-1].when.as_ref().is_some_and(|when|when.stage==index+1);
            if trailing{ensure!(stages[index-1].when.as_ref().is_some_and(|when|when.equals==truth),"stage reverses its condition");}
            else{scope=Some((index,truth));}
        }else if let Some(governing)=scope{
            ensure!(declared==Some(governing),"stage {} does not follow the condition of its sentence",index+1);
        }else if let Some((check,truth))=declared{
            ensure!(check>index&&conditions[check]==Some(truth),"stage {} does not match its stated condition",index+1);
            ensure!(stages[index+1..check].iter().all(|between|between.when.as_ref().is_some_and(|when|when.stage==check+1)),
                "a later condition must directly follow the stages it governs");
        }
    }
    ensure!(remaining.trim_matches(['.','?','!',' ',';',',']).is_empty(),"workflow is missing part of the original instruction");
    ensure!(conditions.iter().zip(&used).all(|(condition,used)|condition.is_none()||*used),"a condition governs no stage");
    Ok(())
}

/// Execution order: a trailing condition is observed before what it governs.
pub(super) fn execution_order(stages:&[WorkflowStage])->Vec<usize>{
    let mut order=Vec::with_capacity(stages.len());
    for (index,stage) in stages.iter().enumerate(){
        if let Some(check)=stage.when.as_ref().map(|when|when.stage-1).filter(|check|!order.contains(check)){order.push(check);}
        if !order.contains(&index){order.push(index);}
    }
    order
}

#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::{json,Value};

    fn check(intent:&str,stages:Value)->Result<Vec<usize>>{
        let query:RouteQuery=serde_json::from_value(json!({"intent":intent,"offers":[
            {"route":"filesystem","label":"Files"},{"route":"browser","label":"Page"}]})).unwrap();
        let proposal:WorkflowProposal=serde_json::from_value(json!({"kind":"stages","stages":stages})).unwrap();
        validate_workflow(&query,&proposal)?;
        let WorkflowProposal::Stages{stages}=proposal else{unreachable!()};
        Ok(execution_order(&stages))
    }
    fn file(intent:&str,target:&str)->Value{json!({"route":"filesystem","intent":intent,"check":{"target":target}})}
    fn text(intent:&str,target:&str,expected:&str)->Value{json!({"route":"browser","intent":intent,"check":{"target":target,"expected":expected}})}
    fn act(route:&str,intent:&str)->Value{json!({"route":route,"intent":intent})}
    fn when(mut stage:Value,check:usize,equals:bool)->Value{stage["when"]=json!({"stage":check,"equals":equals});stage}

    #[test]
    fn one_scope_repeated_scopes_and_declared_sources_are_representable(){
        assert!(check("Read the status",json!([act("browser","Read the status")])).is_ok());
        assert!(check("Fill A with 1, then list files and read B",json!([act("browser","Fill A with 1"),act("filesystem","list files"),act("browser","read B")])).is_ok());
        let transfer=|source:&str|json!([{"route":"browser","source":source,"intent":"Copy a.txt into B"}]);
        assert!(check("Copy a.txt into B",transfer("filesystem")).is_ok());
        assert!(check("Copy a.txt into B",transfer("browser")).is_err());
        assert!(check("Copy a.txt into B",transfer("desktop")).is_err());
    }

    #[test]
    fn every_clause_is_kept_in_order(){
        for stages in [json!([act("filesystem","List files")]),json!([act("browser","read B"),act("filesystem","List files")]),
            json!([act("filesystem","List all files"),act("browser","read B")]),json!([act("filesystem","List files and re"),act("browser","ad B")])]{
            assert!(check("List files and read B",stages).is_err());
        }
    }

    #[test]
    fn condition_truth_comes_from_the_wording(){
        let intent=|clause:&str|format!("{clause}, fill A with 1");
        for (clause,truth) in [("If a.txt exists",true),("If a.txt does not exist",false),("If there is no file named a.txt",false),
            ("Unless a.txt is present",false),("Unless a.txt is missing",true),("When \"a.txt\" isn't in the workspace",false)]{
            for equals in [true,false]{
                let result=check(&intent(clause),json!([file(clause,"a.txt"),when(act("browser","fill A with 1"),1,equals)]));
                assert_eq!(result.is_ok(),equals==truth,"{clause} {equals}: {result:?}");
            }
        }
        for clause in ["If a.txt exists or b.txt exists","If a.txt says hello","If a.txt is older than b.txt","If a.txt no longer exists","If every a.txt exists"]{
            assert!(check(&intent(clause),json!([file(clause,"a.txt"),when(act("browser","fill A with 1"),1,true)])).is_err(),"{clause}");
        }
    }

    #[test]
    fn text_conditions_need_the_exact_label_and_value(){
        let run=|clause:&str,target:&str,expected:&str,equals:bool|check(&format!("{clause}, list files"),
            json!([text(clause,target,expected),when(act("filesystem","list files"),1,equals)]));
        assert!(run("If the Order status is Not ready","Order status","Not ready",true).is_ok());
        assert!(run("If the Order status is Not ready","Order status","Not ready",false).is_err());
        assert!(run("If the Order status is not Ready","Order status","Ready",false).is_ok());
        assert!(run("If the Order status is not Ready","Order status","Ready",true).is_err());
        assert!(run("If the Order status is Not ready","Order status","ready",true).is_err());
        for (clause,expected) in [("If the Order status contains Ready","Ready"),("If the Order status starts with Ready","Ready"),
            ("If the Order status is more than 5","5"),("If the Order status is Ready or Closed","Ready"),("If the Order status is Ready","Closed")]{
            assert!(run(clause,"Order status",expected,true).is_err(),"{clause}");
        }
        assert!(run("If the Order status is Ready","Bay","Ready",true).is_err());
    }

    #[test]
    fn a_leading_condition_governs_its_sentence_and_otherwise_reverses_it(){
        let condition=||file("If a.txt exists,","a.txt");
        let (fill,list)=(||act("browser","fill A with 1"),||act("filesystem","list files"));
        let joined="If a.txt exists, fill A with 1 and list files";
        assert!(check(joined,json!([condition(),when(fill(),1,true),when(list(),1,true)])).is_ok());
        assert!(check(joined,json!([condition(),when(fill(),1,true),list()])).is_err());
        let separate="If a.txt exists, fill A with 1. Then list files";
        assert!(check(separate,json!([condition(),when(fill(),1,true),list()])).is_ok());
        assert!(check(separate,json!([condition(),when(fill(),1,true),when(list(),1,true)])).is_err());
        let alternative="If a.txt exists, fill A with 1, otherwise list files";
        assert!(check(alternative,json!([condition(),when(fill(),1,true),when(list(),1,false)])).is_ok());
        assert!(check(alternative,json!([condition(),when(fill(),1,true),when(list(),1,true)])).is_err());
        assert!(check(alternative,json!([condition(),when(fill(),1,true),when(act("filesystem","otherwise list files"),1,false)])).is_err());
        assert!(check("Fill B with 2, otherwise list files",json!([act("browser","Fill B with 2"),list()])).is_err());
    }

    #[test]
    fn a_trailing_condition_runs_first_and_binds_only_its_operation(){
        let intent="Read B. Fill A with 1 if a.txt exists, then list files";
        let stages=|fill:Value,list:Value|json!([act("browser","Read B."),fill,file("if a.txt exists,","a.txt"),list]);
        let fill=||act("browser","Fill A with 1");
        assert_eq!(check(intent,stages(when(fill(),3,true),act("filesystem","list files"))).unwrap(),[0,2,1,3]);
        assert!(check(intent,stages(fill(),act("filesystem","list files"))).is_err());
        assert!(check(intent,stages(when(fill(),3,false),act("filesystem","list files"))).is_err());
        assert!(check(intent,stages(when(fill(),3,true),when(act("filesystem","list files"),3,true))).is_err());
    }

    #[test]
    fn hidden_and_unused_conditions_are_rejected(){
        assert!(check("If a.txt exists, fill A with 1",json!([act("browser","If a.txt exists, fill A with 1")])).is_err());
        assert!(check("Check if a.txt exists and read B",json!([act("filesystem","Check if a.txt exists"),act("browser","read B")])).is_ok());
        assert!(check("If a.txt exists",json!([file("If a.txt exists","a.txt")])).is_err());
    }
}
