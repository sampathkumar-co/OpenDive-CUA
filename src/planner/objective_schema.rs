use serde_json::{Value,json};

pub(super) enum Proposal{
    Browser{has_verified:bool},
    Research,
    ResearchReview,
    Discovery,
    DiscoveryContract,
    Native{semantic_only:bool,has_verified:bool},
    NativeRead,
    Live,
    ReadReview,
    Coverage,
    NativeDestination,
    Visual,
}

fn object(fields:&[(&str,Value)],optional:&[(&str,Value)])->Value{
    let required:Vec<_>=fields.iter().map(|(name,_)|*name).collect();
    let properties:serde_json::Map<_,_>=fields.iter().chain(optional)
        .map(|(name,value)|(name.to_string(),value.clone())).collect();
    json!({"type":"object","required":required,"properties":properties,"additionalProperties":false})
}

fn variant(kind:&str,fields:&[(&str,Value)],optional:&[(&str,Value)])->Value{
    let mut required=vec![("kind",json!({"type":"string","enum":[kind]}))];
    required.extend_from_slice(fields);
    object(&required,optional)
}

fn choices(types:Vec<Value>)->Value{json!({"anyOf":types})}
fn array(items:Value)->Value{json!({"type":"array","items":items})}
fn text()->Value{json!({"type":"string"})}
fn flag()->Value{json!({"type":"boolean"})}
fn number()->Value{json!({"type":"integer"})}
fn evidence_pair()->Value{json!({"type":"array","items":number(),"minItems":2,"maxItems":2})}

fn controls(kind:&str,goals:Vec<Value>)->Value{
    variant(kind,&[("goals",array(choices(goals))),("follow_up",flag())],&[])
}

fn visual()->Value{
    variant("visual",&[("query",text()),("witness",text()),("remote",flag())],&[("row_label",text())])
}

fn kinds(names:&[&str])->Value{json!({"type":"string","enum":names})}

fn semantic_plan(surface:Proposal)->Value{
    let (mut proposals,goal,has_verified,allow_visual)=match surface{
        Proposal::Browser{has_verified}=>{
            let goal=object(&[("kind",kinds(&["fill","select","fill_from_file","checkbox","press","read"])),
                ("label",text())],&[("value",text()),("path",text()),("checked",flag()),("expect",text()),("output",text())]);
            (vec!["form","abstain"],goal,has_verified,false)
        }
        Proposal::Native{semantic_only,has_verified}=>{
            let source=object(&[("kind",kinds(&["literal","workspace","browser_text","desktop_text"]))],
                &[("value",text()),("path",text()),("label",text())]);
            let edit=object(&[("kind",kinds(&["replace","append"]))],
                &[("old",text()),("new",text()),("text",text())]);
            let goal=object(&[("kind",kinds(&["fill","checkbox","select","press","read","edit_document"])),
                ("label",text())],&[("source",source),("checked",flag()),("expect",text()),("edit",edit),("output",text())]);
            (vec!["controls","abstain"],goal,has_verified,!semantic_only)
        }
        _=>unreachable!("semantic plan schema requires a native or browser proposal"),
    };
    if has_verified{proposals.push("satisfied");}
    if allow_visual{proposals.push("visual");}
    let mut optional=vec![("goals",array(goal)),("follow_up",flag())];
    if allow_visual{
        optional.extend([("query",text()),("witness",text()),("remote",flag()),("row_label",text())]);
    }
    object(&[("kind",kinds(&proposals))],&optional)
}

impl Proposal{
    pub(super) fn is_direct(&self)->bool{
        matches!(self,Self::Browser{..}|Self::Native{..}|Self::Live)
    }

    pub(super) fn response_format(self)->Value{
        let abstain=||variant("abstain",&[],&[]);
        let (name,schema)=match self{
            Self::Browser{..}=>return format("browser_objective",semantic_plan(self)),
            Self::Native{..}=>return format("native_objective",semantic_plan(self)),
            Self::Live=>return format("live_step",object(&[("acts",array(object(&[("n",number()),("do",kinds(&["set","append","replace","on","off","choose","press","find","enter"]))],&[("text",text()),("old",text()),("name",text()),("expect",text()),("risky",flag())]))),("done",flag())],
                &[("route",array(text())),("impossible",flag()),("say",text()),("open",text()),("from",array(number())),("keep",text()),("look",text())])),
            Self::Research=>("research_excerpts",choices(vec![
                variant("research",&[("per_page",array(array(number())))],&[("answer",text())]),abstain(),
            ])),
            Self::ResearchReview=>("research_review",object(&[
                ("decision",json!({"type":"string","enum":["supported","insufficient","unsupported"]})),
                ("evidence",array(evidence_pair())),
            ],&[("coverage",array(object(&[
                ("request_excerpt",text()),("answer_excerpt",text()),("source_excerpt",text()),
                ("evidence_id",evidence_pair()),
            ],&[("requirement_id",number())])))])),
            Self::Discovery=>("objective_discovery",object(&[("terms",array(text()))],&[("application",text())])),
            Self::DiscoveryContract=>("discovery_contract",choices(vec![
                variant("contract",&[("stages",array(choices(vec![
                    variant("workspace",&[("requirement",text())],&[]),
                    variant("installed_application",&[("requirement",text()),("application",text())],&[]),
                ])))],&[]),abstain(),
            ])),
            Self::NativeRead=>("native_read",choices(vec![
                controls("controls",vec![variant("read",&[("label",text())],&[])]),abstain(),
            ])),
            Self::Visual=>("visual_objective",choices(vec![visual(),abstain()])),
            Self::NativeDestination=>("native_destination",object(
                &[("label",choices(vec![text(),json!({"type":"null"})]))],&[])),
            Self::Coverage=>("coverage_review",object(&[("phrases",array(object(&[("id",number()),
                ("meaning",kinds(&["background","request","limit"]))],&[])))],&[])),
            Self::ReadReview=>("read_review",object(&[("observation_ids",array(number()))],&[
                ("proofs",array(object(&[("requirement_id",number()),("observation_id",number()),
                    ("excerpt",text())],&[]))),
            ])),
        };
        format(name,object(&[("proposal",schema)],&[]))
    }
}

fn format(name:&str,schema:Value)->Value{
    json!({"type":"json_schema","json_schema":{"name":name,"schema":schema}})
}


#[cfg(test)]
mod tests{
    use super::*;

    fn kinds(proposal:Proposal)->Vec<String>{
        proposal.response_format()["json_schema"]["schema"]["properties"]["kind"]["enum"]
            .as_array().unwrap().iter().map(|kind|kind.as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn completion_and_visual_variants_follow_the_current_evidence(){
        assert_eq!(kinds(Proposal::Native{semantic_only:true,has_verified:false}),["controls","abstain"]);
        assert_eq!(kinds(Proposal::Native{semantic_only:false,has_verified:true}),
            ["controls","abstain","satisfied","visual"]);
        assert_eq!(kinds(Proposal::Browser{has_verified:false}),["form","abstain"]);
        assert_eq!(kinds(Proposal::Browser{has_verified:true}),["form","abstain","satisfied"]);
    }
}
