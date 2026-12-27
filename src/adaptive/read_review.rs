//! Independent check that observed text answers the reviewed requirements,
//! shared by every surface whose labels do not already name the answer.
use super::{coordinator::AcceptanceRequirement,Deserialize,Serialize};
use anyhow::{ensure,Context,Result};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation{
    pub(super) id:u8,
    pub(super) label:String,
    pub(super) text:String,
    /// Local accessibility metadata, where a surface has any.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) role:Option<i32>,
    #[serde(default,skip_serializing_if="String::is_empty")]
    pub(super) accessible_name:String,
    #[serde(default,skip_serializing_if="String::is_empty")]
    pub(super) automation_id:String,
}

impl Observation{
    pub(super) fn text(id:usize,label:&str,text:&str)->Self{
        Self{id:id as u8,label:label.to_owned(),text:text.to_owned(),role:None,accessible_name:String::new(),automation_id:String::new()}
    }
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadReview{
    pub(super) intent:String,
    pub(super) source:String,
    pub(super) proposed_labels:Vec<String>,
    pub(super) observations:Vec<Observation>,
    pub(super) requirements:Vec<(u8,AcceptanceRequirement)>,
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Proof{requirement_id:u8,observation_id:u8,excerpt:String}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadProofs{
    observation_ids:Vec<u8>,
    #[serde(default)]
    proofs:Vec<Proof>,
}

/// Words of a clause that the performed acts do not explain. An independent
/// reply may call them background; it can never add an act or waive a refusal.
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CoverageReview{
    pub(super) instruction:String,
    pub(super) performed:Vec<String>,
    pub(super) unexplained:Vec<(u8,String)>,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="snake_case")]
enum Meaning{Background,Request,Limit}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Phrase{id:u8,meaning:Meaning}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CoverageDecision{phrases:Vec<Phrase>}
impl CoverageReview{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.instruction.trim().is_empty()&&self.instruction.len()<=4096&&(1..=16).contains(&self.performed.len())
            &&(1..=12).contains(&self.unexplained.len())&&self.unexplained.iter().enumerate().all(|(index,(id,_))|usize::from(*id)==index+1)
            &&serde_json::to_vec(self)?.len()<=16384,"invalid coverage review");
        Ok(())
    }
    /// The first phrase that is not background, if any. Silence is not consent.
    pub(super) fn unmet(&self,reply:&CoverageDecision)->Option<&str>{
        self.unexplained.iter().find(|(id,_)|{
            let mut found=reply.phrases.iter().filter(|phrase|phrase.id==*id);
            !matches!((found.next(),found.next()),(Some(Phrase{meaning:Meaning::Background,..}),None))
        }).map(|(_,text)|text.as_str())
    }
}

pub(super) fn presentable(text:&str,limit:usize)->bool{
    !text.is_empty()&&text.trim()==text&&text.len()<=limit&&!text.chars().any(char::is_control)
}

impl ReadReview{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control)
            &&presentable(&self.source,512)&&self.proposed_labels.len()<=4
            &&(1..=32).contains(&self.observations.len())&&(1..=6).contains(&self.requirements.len())
            &&self.observations.iter().enumerate().all(|(index,row)|usize::from(row.id)==index+1
                &&presentable(&row.label,160)&&presentable(&row.text,160)
                &&[&row.accessible_name,&row.automation_id].iter().all(|text|text.len()<=160&&!text.chars().any(char::is_control)))
            &&serde_json::to_vec(self)?.len()<=32768,"invalid bounded read evidence");
        Ok(())
    }

    /// The observed label proving each requirement. Empty when none does.
    pub(crate) fn resolve(&self,reply:&ReadProofs)->Result<BTreeMap<u8,&str>>{
        if reply.observation_ids.is_empty(){return Ok(BTreeMap::new());}
        let selected=reply.observation_ids.iter().collect::<BTreeSet<_>>();
        ensure!(reply.observation_ids.len()<=4&&selected.len()==reply.observation_ids.len(),
            "read review repeated or exceeded the offered evidence");
        let mut answers=BTreeMap::new();
        let mut used=BTreeSet::new();
        for proof in &reply.proofs{
            let row=self.observations.iter().find(|row|row.id==proof.observation_id).context("read proof referenced an unknown observation")?;
            ensure!(self.requirements.iter().any(|(id,_)|*id==proof.requirement_id)&&selected.contains(&proof.observation_id)
                &&!proof.excerpt.trim().is_empty()&&row.text.contains(&proof.excerpt)
                &&answers.insert(proof.requirement_id,row.label.as_str()).is_none(),
                "read proof does not bind one approved requirement to observed text");
            used.insert(&proof.observation_id);
        }
        ensure!(answers.len()==self.requirements.len()&&used==selected,"read evidence does not cover every approved fact");
        Ok(answers)
    }
}

/// Proven labels in the order the instruction asked, each once.
pub(super) fn in_request_order<'l>(answers:&BTreeMap<u8,&'l str>)->Vec<&'l str>{
    let mut labels=Vec::new();
    for label in answers.values(){if !labels.contains(label){labels.push(*label);}}
    labels
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::coordinator::AcceptanceKind;
    use serde_json::json;

    fn review()->ReadReview{
        let requirement=|excerpt:&str|AcceptanceRequirement{kind:AcceptanceKind::Answer,excerpt:excerpt.into(),destination:None};
        ReadReview{intent:"Is it ready, and which bay?".into(),source:"Desk".into(),proposed_labels:vec!["State".into()],
            observations:vec![Observation::text(1,"State","Ready for pickup"),Observation::text(2,"Bay","North 4"),Observation::text(3,"Help","Call us")],
            requirements:vec![(1,requirement("Is it ready,")),(2,requirement("and which bay?"))]}
    }
    fn proofs(value:serde_json::Value)->ReadProofs{serde_json::from_value(value).unwrap()}

    #[test]
    fn only_a_complete_background_decision_explains_open_words(){
        let review=CoverageReview{instruction:"Put a in b for the night shift".into(),performed:vec!["put a in b".into()],
            unexplained:vec![(1,"night shift".into()),(2,"urgent".into())]};
        review.validate().unwrap();
        let unmet=|value|review.unmet(&serde_json::from_value(value).unwrap()).map(str::to_owned);
        assert_eq!(unmet(json!({"phrases":[{"id":1,"meaning":"background"},{"id":2,"meaning":"background"}]})),None);
        assert_eq!(unmet(json!({"phrases":[{"id":1,"meaning":"background"}]})).as_deref(),Some("urgent"));
        assert_eq!(unmet(json!({"phrases":[{"id":1,"meaning":"limit"},{"id":2,"meaning":"background"}]})).as_deref(),Some("night shift"));
        assert_eq!(unmet(json!({"phrases":[{"id":1,"meaning":"background"},{"id":1,"meaning":"request"},{"id":2,"meaning":"background"}]})).as_deref(),Some("night shift"));
    }

    #[test]
    fn every_requirement_needs_its_own_exact_observed_text(){
        let review=review();
        review.validate().unwrap();
        let complete=json!({"observation_ids":[1,2],"proofs":[{"requirement_id":1,"observation_id":1,"excerpt":"Ready"},
            {"requirement_id":2,"observation_id":2,"excerpt":"North 4"}]});
        assert_eq!(review.resolve(&proofs(complete.clone())).unwrap(),BTreeMap::from([(1,"State"),(2,"Bay")]));
        // "State" sorts after "Bay", but it answers the first question.
        assert_eq!(in_request_order(&review.resolve(&proofs(complete.clone())).unwrap()),["State","Bay"]);
        assert_eq!(in_request_order(&BTreeMap::from([(1,"Z"),(2,"A"),(3,"Z")])),["Z","A"]);
        assert!(review.resolve(&proofs(json!({"observation_ids":[]}))).unwrap().is_empty());
        for (pointer,value) in [("/proofs/0/excerpt",json!("Closed")),("/proofs/1/requirement_id",json!(1)),("/proofs/1/observation_id",json!(9)),
            ("/observation_ids",json!([1,2,3])),("/observation_ids",json!([1,1])),("/proofs/1/requirement_id",json!(3))]{
            let mut altered=complete.clone();
            *altered.pointer_mut(pointer).unwrap()=value;
            assert!(review.resolve(&proofs(altered)).is_err(),"{pointer}");
        }
        assert!(review.resolve(&proofs(json!({"observation_ids":[1],"proofs":[{"requirement_id":1,"observation_id":1,"excerpt":"Ready"}]}))).is_err());
    }
}
