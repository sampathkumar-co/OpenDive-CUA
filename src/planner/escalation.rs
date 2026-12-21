use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};

pub(crate) const KEY:&str="OPENDIVE_ESCALATION_API_KEY";

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile{
    pub(crate) endpoint:String,
    pub(crate) model:String,
    pub(crate) input_tokens:u32,
    pub(crate) output_tokens:u32,
    input_microusd_per_million:u64,
    output_microusd_per_million:u64,
    budget_microusd:u64,
    max_calls:u8,
    failure_threshold:u8,
}

impl Profile{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!((1..=2).contains(&self.max_calls)&&(1..=3).contains(&self.failure_threshold)
            &&(512..=65536).contains(&self.input_tokens)&&(32..=8192).contains(&self.output_tokens)
            &&!self.model.trim().is_empty()&&self.model.len()<=160&&!self.model.chars().any(char::is_control),
            "invalid reasoning escalation limits");
        #[cfg(feature="model")] super::planning_endpoint(&self.endpoint)?;
        ensure!(self.reserve().is_some(),"invalid reasoning escalation prices or budget");
        Ok(())
    }

    pub(crate) fn quote(&self,input:u64,output:u64)->Option<u64>{
        let cost=input.checked_mul(self.input_microusd_per_million)?
            .checked_add(output.checked_mul(self.output_microusd_per_million)?)?;
        Some(cost.div_ceil(1_000_000))
    }

    fn reserve(&self)->Option<u64>{
        self.quote(self.input_tokens.into(),self.output_tokens.into())
    }
}

#[derive(Default)]
pub(crate) struct Budget{
    profile:Option<Profile>,
    reserved:u64,
    calls:u8,
}

impl Budget{
    pub(crate) fn load()->Result<Self>{
        let Some(raw)=std::env::var_os("OPENDIVE_ESCALATION_CONFIG") else{return Ok(Self::default())};
        let raw=raw.to_str().ok_or_else(||anyhow::anyhow!("invalid reasoning escalation encoding"))?;
        ensure!(raw.len()<=4096,"reasoning escalation settings exceed budget");
        let profile:Profile=serde_json::from_str(raw)?;
        profile.validate()?;
        Ok(Self{profile:Some(profile),..Self::default()})
    }

    pub(crate) fn available(&self,failures:u8)->Option<(&Profile,u64)>{
        let p=self.profile.as_ref()?;
        if failures<p.failure_threshold||self.calls>=p.max_calls{return None;}
        let reserve=p.reserve()?;
        if self.reserved.checked_add(reserve)?>p.budget_microusd{return None;}
        // An alternate credential must be explicitly configured for remote use.
        if p.endpoint.starts_with("https://")&&std::env::var_os(KEY).is_none_or(|value|value.is_empty()){
            return None;
        }
        if std::env::var("OPENDIVE_MODEL").is_ok_and(|model|model==p.model)&&
            std::env::var("OPENDIVE_PLANNING_ENDPOINT").unwrap_or_else(|_|"https://api.openai.com/v1/chat/completions".into())==p.endpoint{
            return None;
        }
        Some((p,reserve))
    }

    pub(crate) fn reserve(&mut self,failures:u8)->Option<Profile>{
        let (p,cost)=self.available(failures)?;
        let p=p.clone();
        self.reserved+=cost;
        self.calls+=1;
        Some(p)
    }

    pub(crate) fn calls(&self)->usize{usize::from(self.calls)}
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn budget_checks_failures_and_reserves_each_request(){
        let profile=Profile{endpoint:"http://127.0.0.1:45678/v1/chat/completions".into(),model:"alternate".into(),
            input_tokens:4096,output_tokens:256,input_microusd_per_million:2_000_000,
            output_microusd_per_million:10_000_000,budget_microusd:11_000,max_calls:2,failure_threshold:2};
        profile.validate().unwrap();
        assert_eq!(profile.reserve(),Some(10_752));
        let mut budget=Budget{profile:Some(profile),..Budget::default()};
        assert!(budget.reserve(1).is_none());
        assert!(budget.reserve(2).is_some());
        assert!(budget.reserve(3).is_none());
        assert_eq!(budget.calls(),1);
    }
}
