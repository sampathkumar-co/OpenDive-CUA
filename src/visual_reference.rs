//! Generic same-scale exact RGB reference matching. Not a semantic model.
//! All matches are review-only. No capture or action authority here.
#[path="icon.rs"]
pub mod icon;
use anyhow::{ensure,Result};
use serde::{Serialize,Deserialize};
use crate::visual_delta::{Region,MAX_PIXELS};
use crate::visual_grounding::RegionInput;
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceRequest{
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub scaled_glyph:bool,
    pub window:crate::semantic::Window,pub process_created:u64,
    pub width:u32,pub height:u32,pub rgb_hex:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub region:Option<RegionInput>,
}
impl ReferenceRequest{
    pub fn validate(&self)->Result<()>{
        crate::semantic::Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0,"invalid reference process");
        if let Some(r)=&self.region{r.validate(4096,4096)?;}
        self.decode()?;Ok(())
    }
    pub fn decode(&self)->Result<Vec<u8>>{
        ensure!((8..=64).contains(&self.width)&&(8..=64).contains(&self.height),"reference dimension budget");
        ensure!(self.rgb_hex.len()==self.width as usize*self.height as usize*6,"reference length mismatch");
        fn nibble(b:u8)->Result<u8>{match b{b'0'..=b'9'=>Ok(b-b'0'),b'a'..=b'f'=>Ok(b-b'a'+10),b'A'..=b'F'=>Ok(b-b'A'+10),_=>anyhow::bail!("invalid reference hex")}}
        let bytes=self.rgb_hex.as_bytes().chunks_exact(2).map(|p|Ok((nibble(p[0])?<<4)|nibble(p[1])?)).collect::<Result<Vec<_>>>()?;
        ensure!(bytes.chunks_exact(3).any(|p|p!=&bytes[..3]),"uniform reference denied");
        Ok(bytes)
    }
}
/// Scan all possible origins. Rare template colors are checked first, then
/// every RGB channel. Work/candidate overflow is an error, never a false
/// unique match. Alpha is ignored intentionally (reference is opaque RGB).
pub fn match_reference(w:u32,h:u32,bgra:&[u8],tw:u32,th:u32,rgb:&[u8])->Result<Vec<Region>>{
    match_packed(w,h,bgra,tw,th,rgb,4)
}

pub(crate) fn match_rgb(w:u32,h:u32,pixels:&[u8],tw:u32,th:u32,rgb:&[u8])->Result<Vec<Region>>{
    match_packed(w,h,pixels,tw,th,rgb,3)
}

fn match_packed(w:u32,h:u32,pixels:&[u8],tw:u32,th:u32,rgb:&[u8],stride:usize)->Result<Vec<Region>>{
    ensure!(w>0&&h>0&&w<=4096&&h<=4096&&u64::from(w)*u64::from(h)<=MAX_PIXELS as u64,"frame budget");
    ensure!(pixels.len()==w as usize*h as usize*stride,"invalid frame byte length");
    ensure!((8..=64).contains(&tw)&&(8..=64).contains(&th)&&rgb.len()==tw as usize*th as usize*3,"invalid reference");
    ensure!(rgb.chunks_exact(3).any(|p|p!=&rgb[..3]),"uniform reference denied");
    if tw>w||th>h{return Ok(vec![]);}
    let mut counts=std::collections::BTreeMap::new();
    for p in rgb.chunks_exact(3){*counts.entry([p[0],p[1],p[2]]).or_insert(0usize)+=1;}
    let mut order:Vec<usize>=(0..tw as usize*th as usize).collect();
    order.sort_unstable_by_key(|&i|(counts[&[rgb[3*i],rgb[3*i+1],rgb[3*i+2]]],i));
    let checks:Vec<_>=order.into_iter().map(|i|{
        let offset=(i/tw as usize*w as usize+i%tw as usize)*stride;
        let mut color=[rgb[3*i],rgb[3*i+1],rgb[3*i+2]];
        if stride==4{color.swap(0,2);}
        (offset,color)
    }).collect();
    let mut matches=Vec::new();let mut budget=40_000_000u32;
    for y in 0..=h-th{for x in 0..=w-tw{
        let start=(y as usize*w as usize+x as usize)*stride;
        let mut equal=true;
        for &(off,color) in &checks{
            ensure!(budget>0,"reference search work budget exceeded");budget-=1;
            if pixels[start+off..start+off+3]!=color{equal=false;break;}
        }
        if equal{
            ensure!(matches.len()<64,"reference match budget exceeded");
            matches.push(Region{x,y,width:tw,height:th});
        }
    }}
    Ok(matches)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn reference_translation_duplicate_missing_and_near_match(){
        let (w,h,tw,th)=(160u32,120u32,8u32,9u32);
        for seed in 0..100u32{
            let rgb:Vec<u8>=(0..tw*th*3).map(|i|((i*31+seed*13)%251) as u8).collect();
            let mut bgra=vec![255u8;(w*h*4) as usize];
            let positions=[(seed%50,seed%30),(100+seed%30,70+seed%20)];
            for &(x,y) in &positions{for dy in 0..th{for dx in 0..tw{
                let i=((dy*tw+dx)*3) as usize;let j=(((y+dy)*w+x+dx)*4) as usize;
                bgra[j..j+3].copy_from_slice(&[rgb[i+2],rgb[i+1],rgb[i]]);
            }}}
            let found=match_reference(w,h,&bgra,tw,th,&rgb).unwrap();
            assert_eq!(found,positions.map(|(x,y)|Region{x,y,width:tw,height:th}));
            let(x,y)=positions[1];bgra[((y*w+x)*4) as usize]^=1;
            assert_eq!(match_reference(w,h,&bgra,tw,th,&rgb).unwrap().len(),1);
            let(x,y)=positions[0];bgra[((y*w+x)*4) as usize]^=1;
            assert!(match_reference(w,h,&bgra,tw,th,&rgb).unwrap().is_empty());
        }
        assert!(match_reference(8,8,&[0;256],8,8,&[0;192]).is_err());
        println!("G4_REFERENCE_COMPONENT cases=300 semantic_model=false qualification=false");
    }
}
