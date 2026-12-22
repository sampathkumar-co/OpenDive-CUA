use serde_json::{Value,json};

pub(super) enum Proposal{
    Browser{has_verified:bool},
    Research,
    ResearchReview,
    Discovery,
    DiscoveryContract,
    Native{semantic_only:bool,has_verified:bool},
    NativeRead,
    NativeReview,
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

fn native_controls()->Value{
    let sources=choices(vec![
        variant("literal",&[("value",text())],&[]),
        variant("workspace",&[("path",text())],&[]),
        variant("browser_text",&[("label",text())],&[]),
        variant("desktop_text",&[("label",text())],&[]),
    ]);
    let edit=choices(vec![
        variant("replace",&[("old",text()),("new",text())],&[]),
        variant("append",&[("text",text())],&[]),
    ]);
    controls("controls",vec![
        variant("fill",&[("label",text()),("source",sources)],&[]),
        variant("checkbox",&[("label",text()),("checked",flag())],&[]),
        variant("select",&[("label",text())],&[]),
        variant("read",&[("label",text())],&[("output",text())]),
        variant("edit_document",&[("label",text()),("edit",edit)],&[("output",text())]),
    ])
}

impl Proposal{
    pub(super) fn response_format(self)->Value{
        let abstain=||variant("abstain",&[],&[]);
        let satisfied=||variant("satisfied",&[],&[]);
        let (name,schema)=match self{
            Self::Browser{has_verified}=>{
                let mut variants=vec![controls("form",vec![
                    variant("fill",&[("label",text()),("value",text())],&[]),
                    variant("select",&[("label",text()),("value",text())],&[]),
                    variant("fill_from_file",&[("label",text()),("path",text())],&[]),
                    variant("checkbox",&[("label",text()),("checked",flag())],&[]),
                    variant("read",&[("label",text())],&[("output",text())]),
                ]),abstain()];
                if has_verified{variants.push(satisfied());}
                ("browser_objective",choices(variants))
            }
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
            Self::Native{semantic_only,has_verified}=>{
                let mut variants=vec![native_controls(),abstain()];
                if has_verified{variants.push(satisfied());}
                if !semantic_only{variants.push(visual());}
                ("native_objective",choices(variants))
            }
            Self::NativeRead=>("native_read",choices(vec![
                controls("controls",vec![variant("read",&[("label",text())],&[])]),abstain(),
            ])),
            Self::Visual=>("visual_objective",choices(vec![visual(),abstain()])),
            Self::NativeDestination=>("native_destination",object(
                &[("label",choices(vec![text(),json!({"type":"null"})]))],&[])),
            Self::NativeReview=>("native_read_review",object(&[("observation_ids",array(number()))],&[
                ("proofs",array(object(&[("requirement_id",number()),("observation_id",number()),
                    ("excerpt",text())],&[]))),
            ])),
        };
        json!({"type":"json_schema","json_schema":{
            "name":name,"schema":object(&[("proposal",schema)],&[])
        }})
    }
}


#[cfg(test)]
mod tests{
    use super::*;

    fn kinds(proposal:Proposal)->Vec<String>{
        proposal.response_format()["json_schema"]["schema"]["properties"]["proposal"]["anyOf"]
            .as_array().unwrap().iter().map(|branch|
                branch["properties"]["kind"]["enum"][0].as_str().unwrap().to_owned()).collect()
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
