use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::Value;

const SETTING: &str = "OPENDIVE_OBJECTIVE_INFERENCE_BUDGET";

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequestLimit {
    pub input_tokens: u64,
    pub output_tokens: u64,
    input_microusd_per_million: u64,
    output_microusd_per_million: u64,
}

impl RequestLimit {
    fn validate(self) -> Result<()> {
        ensure!((1..=1_048_576).contains(&self.input_tokens)
            && (1..=8192).contains(&self.output_tokens), "invalid inference token ceiling");
        self.reserve()?;
        Ok(())
    }

    pub fn reserve(self) -> Result<(u64, u64)> {
        let input = self.input_tokens.checked_mul(self.input_microusd_per_million);
        let output = self.output_tokens.checked_mul(self.output_microusd_per_million);
        let cost = input.zip(output).and_then(|(a,b)|a.checked_add(b))
            .context("inference price overflow")?;
        Ok((self.input_tokens+self.output_tokens, cost.div_ceil(1_000_000)))
    }

    pub fn check_input(self, bytes:usize) -> Result<()> {
        // Conservative estimate for the compatible text envelope and for
        // image-bearing requests. Adapters also check reported consumption.
        ensure!(bytes.saturating_add(256) as u64<=self.input_tokens,
            "request exceeds its conservative input token reserve");
        Ok(())
    }

    pub fn check_usage(self, input:Option<u64>, output:Option<u64>, total:Option<u64>) -> Result<()> {
        ensure!(input.is_some_and(|n| n<=self.input_tokens)
            && output.is_some_and(|n| n<=self.output_tokens)
            && total.is_none_or(|n|n<=self.input_tokens+self.output_tokens),
            "provider usage is missing or exceeds the reserved token envelope");
        Ok(())
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Limits {
    max_tokens: u64,
    max_microusd: u64,
    pub text: RequestLimit,
    pub vision: Option<RequestLimit>,
}

impl Limits {
    pub fn configured() -> Result<Option<Self>> {
        let Some(raw)=std::env::var_os(SETTING) else{return Ok(None)};
        let raw=raw.to_str().context("invalid inference budget encoding")?;
        ensure!(raw.len()<=4096,"inference budget profile exceeds size limit");
        let limits:Self=serde_json::from_str(raw)?;
        ensure!(limits.max_tokens>0,"inference budget requires positive tokens");
        limits.text.validate()?;
        if let Some(vision)=limits.vision{vision.validate()?;}
        Ok(Some(limits))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Surface { Text, Vision, LocalVision, Escalation }

pub(crate) struct Ledger {
    limits: Limits,
    tokens: u64,
    microusd: u64,
}

impl Ledger {
    pub fn new(limits:Limits)->Self{
        Self{limits,tokens:0,microusd:0}
    }

    pub fn charge(&mut self, surface:Surface, escalation:Option<&super::escalation::Profile>)->Result<()>{
        let (tokens,cost)=match surface{
            Surface::Text=>self.limits.text.reserve()?,
            // Local image models report neither billable tokens nor charges.
            Surface::LocalVision=>(0,0),
            Surface::Vision=>self.limits.vision.context("vision requires a configured inference reserve")?.reserve()?,
            Surface::Escalation=>{
                let profile=escalation.context("missing escalation inference profile")?;
                (u64::from(profile.input_tokens)+u64::from(profile.output_tokens),
                    profile.quote(u64::from(profile.input_tokens),u64::from(profile.output_tokens))
                        .context("invalid escalation estimate")?)
            }
        };
        let tokens=self.tokens.checked_add(tokens).context("objective token budget overflow")?;
        let microusd=self.microusd.checked_add(cost).context("objective inference cost overflow")?;
        ensure!(tokens<=self.limits.max_tokens,"objective inference token budget exhausted");
        ensure!(microusd<=self.limits.max_microusd,"objective inference cost budget exhausted");
        // Retain the reservation even when transport fails or omits usage.
        self.tokens=tokens;
        self.microusd=microusd;
        Ok(())
    }

    pub fn summary(&self)->Value{
        serde_json::json!({"reserved_tokens":self.tokens,"reserved_microusd":self.microusd,
            "token_limit":self.limits.max_tokens,"cost_limit_microusd":self.limits.max_microusd})
    }
}
