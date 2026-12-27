//! Candidate proposals only. No desktop calls, permission, or dispatch.
//! A page is incomplete relative to the whole tree. Never infer global
//! uniqueness from one page, even when its local best candidate is unique.
use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::collections::BTreeSet;
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Capability{SetValue,Toggle,Invoke,Select,ExpandCollapse,RangeValue,HorizontalScroll,VerticalScroll,Read,ReadText,ReadGrid,ReadTable}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query{
    pub capability:Capability,
    #[serde(default,skip_serializing_if="Option::is_none")]pub name:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub automation_id:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub role_hint:Option<i32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub parent_name:Option<String>,
}
fn normalized(s:&str)->String{
    s.split(|c:char|!c.is_alphanumeric()).filter(|x|!x.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}
fn tokens(s:&str)->BTreeSet<&str>{s.split_whitespace().collect()}
impl Query{
    pub fn validate(&self)->Result<()>{
        // A requested capability plus an explicit semantic role is useful for
        // unlabeled document controls. The structured compiler still requires
        // a complete inventory and exactly one matching target, never rank.
        ensure!(self.name.is_some()||self.automation_id.is_some()||matches!(self.capability,Capability::ReadText|Capability::ReadGrid|Capability::ReadTable)||
            (self.role_hint.is_some()&&matches!(self.capability,Capability::SetValue|Capability::Toggle|Capability::Select|Capability::ExpandCollapse)),
            "query requires a label, automation ID, explicit role and operation, or structured read capability");
        for s in [&self.name,&self.automation_id,&self.parent_name].into_iter().flatten(){
            ensure!(!s.trim().is_empty()&&s.encode_utf16().count()<=256&&!s.contains('\0'),"invalid query label");
        }
        ensure!(self.role_hint.is_none_or(|r|(50000..=50040).contains(&r)),"invalid role hint");Ok(())
    }
}
fn supports(n:&Value,c:Capability)->bool{
    let yes=|k:&str|n.get(k).and_then(Value::as_bool)==Some(true);
    let pattern=|k:&str|n.get("patterns").and_then(|p|p.get(k)).is_some_and(|p|!p.is_null());
    let available=|k:&str|n.get("patterns").and_then(|p|p.get(k)).and_then(Value::as_bool)==Some(true);
    match c{
        Capability::ReadText=>available("text_available")||available("native_text_available"),
        Capability::ReadGrid=>available("grid_available")||available("native_report_available"),
        Capability::ReadTable=>available("table_available")||available("native_report_available"),
        Capability::SetValue=>yes("set_value"),Capability::Toggle=>pattern("toggle"),Capability::Invoke=>yes("invoke"),Capability::Select=>pattern("select_item"),
        Capability::ExpandCollapse=>pattern("expand_collapse"),Capability::RangeValue=>pattern("range_value"),
        Capability::HorizontalScroll=>pattern("horizontal_scroll"),Capability::VerticalScroll=>pattern("vertical_scroll"),
        Capability::Read=>n.get("value").is_some_and(|v|!v.is_null()),
    }
}
pub fn propose(page:&Value,q:&Query)->Result<Value>{
    q.validate()?;
    let nodes=page.get("nodes").and_then(Value::as_array).ok_or_else(||anyhow::anyhow!("missing page nodes"))?;
    ensure!(nodes.len()<=16,"proposal page budget");
    let parent=page.get("parent_name").and_then(Value::as_str).unwrap_or("");
    let parent_match=q.parent_name.as_ref().is_none_or(|s|{
        if page["parent_name_omitted"]==true{return false}
        let norm=normalized(s);
        if norm.is_empty(){s==parent}else{norm==normalized(parent)}
    });
    let sought=q.name.as_deref().map(normalized);
    let mut ranked=Vec::new();
    if parent_match{
        for n in nodes{
            if n.get("target").is_none_or(Value::is_null)||!supports(n,q.capability){continue}
            let name=n.get("name").and_then(Value::as_str).unwrap_or("");
            let id=n.get("automation_id").and_then(Value::as_str).unwrap_or("");
            if q.automation_id.as_ref().is_some_and(|s|s!=id){continue}
            let norm=normalized(name);
            let (exact,overlap,coverage)=if let Some(ref sought)=sought{
                if sought.is_empty(){
                    // Literal symbol labels have no alphanumeric tokens.
                    // Never match a different label with an empty norm.
                    if q.name.as_deref()!=Some(name){continue}
                    (true,0,1000)
                }else{
                    let want=tokens(sought);let have=tokens(&norm);
                    let overlap=want.intersection(&have).count();
                    if overlap==0&&q.automation_id.is_none(){continue}
                    (norm==*sought,overlap,1000*overlap/want.len().max(1))
                }
            }else{(false,0,0)};
            let role_match=q.role_hint.is_some_and(|r|n.get("role").and_then(Value::as_i64)==Some(r as i64));
            if q.name.is_none()&&q.automation_id.is_none()&&q.role_hint.is_some()&&!role_match{continue}
            // Deterministic lexicographic evidence. No learned application
            // weights; ties retain ambiguity rather than selecting first.
            let key=(q.automation_id.is_some(),exact,coverage,role_match,overlap);
            ranked.push((key,json!({"target":n["target"],"path":n["path"],"name":name,"automation_id":id,"role":n["role"],"exact_name":exact,"token_coverage_permille":coverage,"role_hint_match":role_match,"exact_id":q.automation_id.is_some(),"observed_value":n["value"],"value_omitted":n["value_omitted"],"observed_patterns":n["patterns"],"observed_parent_name":parent,"observed_parent_runtime":page["parent_runtime"]})));
        }
    }
    ranked.sort_by(|a,b|b.0.cmp(&a.0));
    let top_count=ranked.first().map(|a|ranked.iter().take_while(|b|b.0==a.0).count()).unwrap_or(0);
    Ok(json!({"verified":true,"authorization":"proposal_only","whole_tree_complete":false,"page_local_top_tie_count":top_count,"status":if top_count==0{"no_candidate"}else if top_count>1{"ambiguous"}else{"candidate_requires_review"},"candidates":ranked.into_iter().map(|(_,x)|x).collect::<Vec<_>>(),"next_offset":page["next_offset"],"parent_runtime":page["parent_runtime"],"parent_name":parent,"siblings_complete":page["siblings_complete"],"budget_exhausted":page["budget_exhausted"],"skipped":page["skipped"],"identity_skipped":page["identity_skipped"]}))
}
#[cfg(test)]
mod tests{
    use super::*;
    fn n(name:&str,id:&str,role:i32,invoke:bool)->Value{json!({"target":{"id":id},"path":[1],"name":name,"automation_id":id,"role":role,"invoke":invoke})}
    fn q()->Query{Query{capability:Capability::Invoke,name:Some("Apply selection".into()),automation_id:None,role_hint:Some(50000),parent_name:None}}
    #[test]fn random_order_does_not_break_ties(){
        // 10k deterministic permutations/noise cases, pure resolver tests,
        // not 10k native environments or generalization measurements.
        for seed in 0usize..10000{
            let mut nodes=vec![n("Apply selection","a",50000,true),n("Apply selection","b",50000,true),n("Apply selection","c",50000,false),n("Cancel","d",50000,true),n("Apply","e",50000,true)];
            let len=nodes.len();nodes.rotate_left(seed%len);if seed&1!=0{nodes.reverse()}
            let out=propose(&json!({"nodes":nodes}),&q()).unwrap();assert_eq!(out["status"],"ambiguous");assert_eq!(out["page_local_top_tie_count"],2);assert_eq!(out["authorization"],"proposal_only");
        }
    }
    #[test]fn exact_id_and_capability_are_filters(){let mut q=q();q.automation_id=Some("b".into());let page=json!({"nodes":[n("Apply selection","a",50000,true),n("Apply selection","b",50000,true)]});let r=propose(&page,&q).unwrap();assert_eq!(r["candidates"].as_array().unwrap().len(),1);assert_eq!(r["candidates"][0]["automation_id"],"b");assert_eq!(r["whole_tree_complete"],false);}
    #[test]fn context_mismatch_denies_proposal(){let mut q=q();q.parent_name=Some("Different pane".into());let r=propose(&json!({"parent_name":"Current pane","nodes":[n("Apply selection","a",50000,true)]}),&q).unwrap();assert_eq!(r["status"],"no_candidate");}

    #[test]fn symbol_only_labels_use_literal_equality(){
        let mut q=q();q.name=Some("+".into());
        let r=propose(&json!({"nodes":[n("+","a",50000,true),n("-","b",50000,true),n("","c",50000,true),n("++","d",50000,true)]}),&q).unwrap();
        assert_eq!(r["candidates"].as_array().unwrap().len(),1);
        assert_eq!(r["candidates"][0]["automation_id"],"a");
        q.automation_id=Some("b".into());
        assert_eq!(propose(&json!({"nodes":[n("-","b",50000,true)]}),&q).unwrap()["status"],"no_candidate");
    }
    #[test]fn symbol_only_parent_is_exact_and_omitted_parent_denied(){
        let mut q=q();q.parent_name=Some("≠".into());
        let nodes=vec![n("Apply selection","a",50000,true)];
        for parent in ["=",""," ≠"]{
            assert_eq!(propose(&json!({"parent_name":parent,"nodes":nodes}),&q).unwrap()["status"],"no_candidate");
        }
        assert_eq!(propose(&json!({"parent_name":"≠","parent_name_omitted":true,"nodes":nodes}),&q).unwrap()["status"],"no_candidate");
        let r=propose(&json!({"parent_name":"≠","nodes":nodes}),&q).unwrap();
        assert_eq!(r["candidates"][0]["observed_parent_name"],"≠");
    }
    #[test]fn no_candidate_is_not_success(){let r=propose(&json!({"nodes":[n("Apply selection","a",50000,false)]}),&q()).unwrap();assert_eq!(r["status"],"no_candidate");}
}


#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest{
    pub root:crate::semantic::UiaPageRequest,
    pub query:Query,
    pub max_pages:u8,
    pub max_depth:u8,
    pub cached:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]pub exact_prefilter:Option<bool>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub exact_name:Option<bool>,
}
impl SearchRequest{
    pub fn validate_indexed(&self)->Result<()>{
        self.validate()?;
        ensure!(self.root.path.is_empty()&&self.query.automation_id.is_some()&&self.exact_prefilter==Some(true),"indexed discovery requires pinned root and exact ID filter");
        Ok(())
    }
    // Redistribute the same 384 node slots over sparse exact-label pages.
    fn narrow_named(&self)->bool{
        self.exact_name==Some(true)&&self.query.name.is_some()&&self.query.role_hint.is_some()
            && matches!(self.query.capability,Capability::Select|Capability::ExpandCollapse)
    }
    pub(crate) fn page_ceiling(&self)->u8{
        let indexed_read=matches!(self.query.capability,Capability::ReadGrid|Capability::ReadTable|Capability::ReadText)
            &&self.exact_prefilter==Some(true)&&self.query.automation_id.is_some();
        if indexed_read||self.narrow_named(){64}else{24}
    }
    pub fn validate(&self)->Result<()>{
        self.root.validate()?;self.query.validate()?;
        ensure!(!self.exact_prefilter.unwrap_or(false)||self.query.automation_id.is_some(),"exact prefilter requires automation ID");
        ensure!(!self.exact_name.unwrap_or(false)||self.query.name.is_some(),"exact label search requires a name");
        ensure!(self.root.offset==0&&self.root.limit==16,"search requires first full page");
        let max_pages=self.page_ceiling();
        ensure!((1..=max_pages).contains(&self.max_pages)&&(1..=12).contains(&self.max_depth),"invalid search budget");
        ensure!(self.root.path.len()+self.max_depth as usize<=crate::semantic::UIA_MAX_PATH,"search path budget");Ok(())
    }
}
fn rank(n:&Value)->(bool,bool,u64,bool){
    (n["exact_id"].as_bool().unwrap_or(false),n["exact_name"].as_bool().unwrap_or(false),n["token_coverage_permille"].as_u64().unwrap_or(0),n["role_hint_match"].as_bool().unwrap_or(false))
}
pub fn search_with(req:&SearchRequest,read:impl FnMut(&crate::semantic::UiaPageRequest)->Result<Value>)->Result<Value>{
    Ok(search_multi_with(std::slice::from_ref(req),read)?.remove(0))
}
pub fn search_multi_with(requests:&[SearchRequest],mut read:impl FnMut(&crate::semantic::UiaPageRequest)->Result<Value>)->Result<Vec<Value>>{
    use std::{collections::VecDeque,time::{Instant,Duration}};
    ensure!((1..=4).contains(&requests.len()),"search batch budget");let req=&requests[0];
    for r in requests{r.validate()?;ensure!(r.root==req.root&&r.max_pages==req.max_pages&&r.max_depth==req.max_depth&&r.cached==req.cached,"search batch scope or budget mismatch");}
    let start=Instant::now();let mut pending=VecDeque::from([req.root.clone()]);
    let mut seen=BTreeSet::new();let mut all_candidates:Vec<Vec<Value>>=vec![Vec::new();requests.len()];let mut pages=0u8;let mut skipped=0u64;let mut identity_skipped=0u64;let mut metadata_only=0usize;let mut depth_cut=false;let mut sibling_cut=false;
    let base=req.root.path.len();
    let bounded=requests.iter().any(|r|r.narrow_named()&&r.max_pages>24);
    while let Some(page)=pending.pop_front(){
        let full=bounded&&seen.len() as u64+skipped+u64::from(page.limit)>24*16;
        if full||pages>=req.max_pages||start.elapsed()>=Duration::from_secs(8){pending.push_front(page);break;}
        let v=read(&page)?;pages+=1;
        skipped+=v["skipped"].as_u64().ok_or_else(||anyhow::anyhow!("search missing skipped count"))?;
        identity_skipped+=v["identity_skipped"].as_u64().ok_or_else(||anyhow::anyhow!("search missing identity skip count"))?;
        sibling_cut|=v["budget_exhausted"].as_bool().unwrap_or(true);
        for (r,candidates) in requests.iter().zip(all_candidates.iter_mut()){
            let result=propose(&v,&r.query)?;
            candidates.extend(result["candidates"].as_array().ok_or_else(||anyhow::anyhow!("search candidate response"))?.iter().filter(|n|!r.exact_name.unwrap_or(false)||n["name"].as_str()==r.query.name.as_deref()).cloned());
        }
        if let Some(next)=v["next_offset"].as_u64(){
            ensure!(next>page.offset as u64&&next<crate::semantic::UIA_MAX_SIBLINGS as u64,"invalid search continuation");
            let mut continuation=page.clone();continuation.offset=next as u32;
            continuation.parent_runtime=serde_json::from_value(v["parent_runtime"].clone())?;
            pending.push_front(continuation);
        }
        for n in v["nodes"].as_array().ok_or_else(||anyhow::anyhow!("search node response"))?{
            let path:Vec<u32>=serde_json::from_value(n["path"].clone())?;
            ensure!(path.starts_with(&page.path)&&path.len()==page.path.len()+1&&seen.insert(path.clone()),"search duplicate or invalid path");
            if n["metadata_only"].as_bool()==Some(true){metadata_only+=1;}
            let has_children=n["has_children"].as_bool().ok_or_else(||anyhow::anyhow!("search missing child presence"))?;
            if !has_children{continue}
            if path.len()-base>=req.max_depth as usize{depth_cut=true;continue}
            let mut child=page.clone();child.path=path;child.parent_runtime=serde_json::from_value(n["runtime"].clone())?;child.offset=0;
            child.validate()?;pending.push_back(child);
        }
    }
    let elapsed=start.elapsed().as_micros();let mut results=Vec::new();
    for (req,mut candidates) in requests.iter().zip(all_candidates){
    candidates.sort_by(|a,b|rank(b).cmp(&rank(a)));
    let count=candidates.len();let tied=candidates.first().map(|x|candidates.iter().take_while(|y|rank(y)==rank(x)).count()).unwrap_or(0);
    candidates.truncate(16);
    // No global uniqueness assertion even when this bounded traversal ends.
    let exhausted=pending.is_empty()&&!depth_cut&&!sibling_cut&&identity_skipped==0;
    results.push(json!({"verified":true,"authorization":"proposal_only","whole_tree_complete":false,"visible_traversal_exhausted":exhausted,"pages":pages,"visited_nodes":seen.len(),"metadata_only_nodes":metadata_only,"exact_prefilter":req.exact_prefilter.unwrap_or(false),"exact_name":req.exact_name.unwrap_or(false),"skipped":skipped,"identity_skipped":identity_skipped,"pending_pages":pending.len(),"depth_limited":depth_cut,"sibling_limited":sibling_cut,"candidate_count":count,"returned_candidates":candidates.len(),"top_tie_count":tied,"status":if tied==0{"no_candidate_in_observed_scope"}else if tied>1{"ambiguous"}else{"candidate_requires_review"},"candidates":candidates,"observation_us":elapsed}));
    }
    Ok(results)
}

#[cfg(test)]
mod identity_tests{
    use super::*;
    #[test]fn incomplete_provider_branch_never_claims_complete_search(){
        let req:SearchRequest=serde_json::from_value(json!({"root":{"window":{"handle":1,"pid":2,"class":"test","name":"test"},"process_created":3,"path":[],"parent_runtime":[],"offset":0,"limit":16},"query":{"capability":"read_text"},"max_pages":2,"max_depth":2,"cached":false})).unwrap();
        let result=search_with(&req,|_|Ok(json!({"nodes":[],"skipped":1,"identity_skipped":1,"budget_exhausted":false,"next_offset":null,"parent_runtime":[42,1],"parent_name":"test"}))).unwrap();
        assert_eq!(result["identity_skipped"],1);assert_eq!(result["visible_traversal_exhausted"],false);assert_eq!(result["whole_tree_complete"],false);
        assert_eq!(result["authorization"],"proposal_only");
    }
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRequest{
    pub root:crate::semantic::UiaPageRequest,pub queries:Vec<Query>,pub max_pages:u8,pub max_depth:u8
}
impl BatchRequest{
    pub fn requests(&self)->Result<Vec<SearchRequest>>{
        ensure!((2..=4).contains(&self.queries.len()),"batch requires two to four exact-ID queries");
        let mut out=Vec::new();
        for q in &self.queries{
            ensure!(q.automation_id.is_some(),"batch requires exact automation IDs");
            let r=SearchRequest{root:self.root.clone(),query:q.clone(),max_pages:self.max_pages,max_depth:self.max_depth,cached:false,exact_prefilter:Some(true),exact_name:q.name.as_ref().map(|_|true)};
            r.validate()?;out.push(r);
        }Ok(out)
    }
}

#[cfg(test)]
mod wider_read_search_tests{
    use super::*;
    #[test]fn exact_read_budget_is_bounded_and_not_available_to_mutations(){
        let mut req:SearchRequest=serde_json::from_value(json!({"root":{"window":{"handle":1,"pid":2,"class":"test","name":"test"},"process_created":3,"path":[],"parent_runtime":[],"offset":0,"limit":16},"query":{"capability":"read_grid","automation_id":"grid"},"max_pages":64,"max_depth":12,"cached":false,"exact_prefilter":true})).unwrap();
        assert!(req.validate().is_ok());
        let mut named=req.clone();
        named.query=Query{capability:Capability::Select,name:Some("Destination".into()),role_hint:Some(50007),automation_id:None,parent_name:None};
        named.exact_prefilter=None;assert!(named.validate().is_err());
        named.exact_name=Some(true);assert!(named.validate().is_ok());
        let mut reads=0;
        let result=search_with(&named,|p|{
            reads+=1;
            Ok(json!({"nodes":[],"skipped":16,"identity_skipped":0,"budget_exhausted":false,"next_offset":p.offset+16,"parent_runtime":[1]}))
        }).unwrap();
        assert_eq!(reads,24);assert_eq!(result["visible_traversal_exhausted"],false);
        named.query.role_hint=None;assert!(named.validate().is_err());
        req.max_pages=65;assert!(req.validate().is_err());
        req.max_pages=64;req.query.capability=Capability::SetValue;assert!(req.validate().is_err());
        req.query.capability=Capability::ReadGrid;req.exact_prefilter=None;assert!(req.validate().is_err());
    }
}
