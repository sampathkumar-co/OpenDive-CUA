//! Observation-only exact visual text grounding. No input dispatch, model
//! assertions of success, or permission escalation. Coordinates are proposals.
use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};
use crate::visual_delta::Region;

#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word{pub text:String,pub bounds:RegionInput}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionInput{pub x:u32,pub y:u32,pub width:u32,pub height:u32}
impl RegionInput{
    pub fn validate(&self,w:u32,h:u32)->Result<()>{
        ensure!(self.width>0&&self.height>0&&self.x.checked_add(self.width).is_some_and(|r|r<=w)&&self.y.checked_add(self.height).is_some_and(|b|b<=h),"visual box outside frame");Ok(())
    }
}
#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line{pub words:Vec<Word>}
#[derive(Debug,Serialize)]
pub struct Grounding{
    pub status:&'static str,
    pub candidates:Vec<Region>,
    pub authorization:&'static str,
    pub input_dispatched:bool,
    pub observation_only:bool,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualGroundRequest{
    pub window:crate::semantic::Window,pub process_created:u64,pub query:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub region:Option<RegionInput>,
}
impl VisualGroundRequest{
    pub fn validate(&self)->Result<()>{
        crate::semantic::Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&valid_text(&self.query)&&(1..=8).contains(&self.query.split_whitespace().count()),"invalid visual grounding request");
        if let Some(region)=&self.region{region.validate(4096,4096)?;}
        Ok(())
    }
}
/// A visual-backed native invocation. No raw coordinate input is accepted.
/// The witness must be a separate, observed control in the same process.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualInvokeRequest{
    pub target:crate::semantic::UiaTarget,
    pub witness:crate::semantic::UiaTarget,
    pub query:String,
    pub expected:String,
    pub value:String,
}
impl VisualInvokeRequest{
    pub fn ground(&self)->VisualGroundRequest{
        VisualGroundRequest{window:self.target.root.clone(),process_created:self.target.process_created,query:self.query.clone(),region:None}
    }
    pub fn validate(&self)->Result<()>{
        self.target.validate()?;self.witness.validate()?;self.ground().validate()?;
        ensure!(matches!(self.target.role,50000|50011),"visual invoke requires native invoke role");
        ensure!(matches!(self.witness.role,50004|50020),"visual invoke requires readable witness");
        ensure!(self.target.root==self.witness.root&&self.target.process_created==self.witness.process_created&&self.target.runtime!=self.witness.runtime,"invalid visual witness scope");
        crate::semantic::validate_uia_change(&self.expected,&self.value)
    }
}
fn valid_text(s:&str)->bool{!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)}
// No fuzzy execution, case folding or cross-line concatenation. Exact word
// sequences produce boxes; duplicate labels remain ambiguous. Large gaps
// between words are not silently joined into a target phrase.
pub fn ground_text(w:u32,h:u32,lines:&[Line],query:&str)->Result<Grounding>{
    ensure!(w>0&&h>0&&w<=4096&&h<=4096&&u64::from(w)*u64::from(h)<=crate::visual_delta::MAX_PIXELS as u64,"invalid visual frame");
    ensure!(valid_text(query)&&lines.len()<=128,"invalid visual query or line budget");
    let q:Vec<_>=query.split_whitespace().collect();
    ensure!(!q.is_empty()&&q.len()<=8,"invalid phrase length");
    let mut candidates=Vec::new();let mut total=0usize;
    for line in lines{
        total=total.checked_add(line.words.len()).ok_or_else(||anyhow::anyhow!("word budget overflow"))?;
        ensure!(total<=2048,"word budget exceeded");
        for word in &line.words{ensure!(valid_text(&word.text)&&word.text.split_whitespace().count()==1,"invalid recognized word");word.bounds.validate(w,h)?;}
        for span in line.words.windows(q.len()){
            if !span.iter().zip(&q).all(|(a,b)|a.text==*b){continue;}
            if !span.windows(2).all(|p|{
                let a=p[0].bounds;let b=p[1].bounds;
                let overlap=(a.y+a.height).min(b.y+b.height).saturating_sub(a.y.max(b.y));
                b.x>=a.x&&b.x.saturating_sub(a.x+a.width)<=a.height.max(b.height)&&overlap*2>=a.height.min(b.height)
            }){continue;}
            let x=span.iter().map(|p|p.bounds.x).min().unwrap();
            let y=span.iter().map(|p|p.bounds.y).min().unwrap();
            let right=span.iter().map(|p|p.bounds.x+p.bounds.width).max().unwrap();
            let bottom=span.iter().map(|p|p.bounds.y+p.bounds.height).max().unwrap();
            ensure!(candidates.len()<64,"visual candidate budget exceeded");
            candidates.push(Region{x,y,width:right-x,height:bottom-y});
        }
    }
    Ok(Grounding{status:match candidates.len(){0=>"not_found_in_observed_text",1=>"unique_proposal_requires_review",_=>"ambiguous"},candidates,authorization:"proposal_only",input_dispatched:false,observation_only:true})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn word(text:&str,x:u32,y:u32)->Word{Word{text:text.into(),bounds:RegionInput{x,y,width:40,height:20}}}
    #[test]fn exact_phrase_ambiguity_missing_and_gap(){
        let mut lines=vec![Line{words:vec![word("Export",20,30),word("PDF",65,30)]}];
        let v=ground_text(640,360,&lines,"Export PDF").unwrap();
        assert_eq!(v.status,"unique_proposal_requires_review");assert_eq!(v.candidates,vec![Region{x:20,y:30,width:85,height:20}]);
        assert!(!v.input_dispatched);
        lines.push(lines[0].clone());assert_eq!(ground_text(640,360,&lines,"Export PDF").unwrap().status,"ambiguous");
        assert!(ground_text(640,360,&lines,"export PDF").unwrap().candidates.is_empty());
        lines.truncate(1);lines[0].words[1].bounds.x=200;
        assert!(ground_text(640,360,&lines,"Export PDF").unwrap().candidates.is_empty());
        lines[0].words[1].bounds.x=u32::MAX;assert!(ground_text(640,360,&lines,"PDF").is_err());
    }
    #[test]fn visual_invoke_scope_and_witness_contract(){
        let window=crate::semantic::Window{handle:1,pid:2,class:"fixture".into(),name:"window".into()};
        let target=crate::semantic::UiaTarget{root:window,process_created:3,runtime:vec![1],role:50000,name:"Apply".into(),automation_id:"a".into()};
        let mut witness=target.clone();witness.runtime=vec![2];witness.role=50020;
        let mut r=VisualInvokeRequest{target,witness,query:"Apply".into(),expected:"Ready".into(),value:"Done".into()};
        assert!(r.validate().is_ok());assert!(r.ground().region.is_none());
        r.witness.process_created+=1;assert!(r.validate().is_err());r.witness.process_created-=1;
        r.witness.runtime=r.target.runtime.clone();assert!(r.validate().is_err());
        r.witness.runtime=vec![2];r.value=r.expected.clone();assert!(r.validate().is_err());
    }
    #[test]fn generated_geometry_transfer(){
        // Tests only geometry of recognized word inputs, not OCR accuracy.
        for i in 0..200u32{
            let x=(i*71)%1400;let y=(i*97)%900;
            let l=Line{words:vec![word("Open",x,y),word("Document",x+45,y)]};
            let v=ground_text(1920,1080,&[l],"Open Document").unwrap();
            assert_eq!(v.candidates,vec![Region{x,y,width:85,height:20}]);
        }
        println!("G4_GROUNDING_GEOMETRY cases=200 qualification=false ocr_measured=false");
    }
}
