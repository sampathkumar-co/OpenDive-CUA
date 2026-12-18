use super::ReferenceRequest;
use crate::visual_delta::{MAX_PIXELS,Region};
use crate::visual_grounding::{VisualClickRequest,VisualGroundRequest};
use crate::engine::Action;
use anyhow::{ensure,Context,Result};
use serde::Deserialize;
use serde_json::{json,Value};

/// Locate isolated, single-component glyphs. The contrasting ink is
/// normalized from a user-supplied template with background at (0,0).
/// Candidate components are measured at their actual pixel sizes.
pub fn detect(w:u32,h:u32,pixels:&[u8],tw:u32,th:u32,rgb:&[u8])->Result<(Vec<Region>,usize)>{
    ensure!(w>0 && h>0 && w<=4096 && h<=4096 && w as usize*h as usize<=MAX_PIXELS
        && pixels.len()==w as usize*h as usize*4,"invalid screen");
    ensure!((8..=64).contains(&tw)&&(8..=64).contains(&th)&&rgb.len()==(tw*th*3) as usize,"invalid glyph");
    let delta=|r:u8,g:u8,b:u8|r.abs_diff(rgb[0]).max(g.abs_diff(rgb[1])).max(b.abs_diff(rgb[2]));
    let ink=rgb.chunks_exact(3).max_by_key(|p|delta(p[0],p[1],p[2])).unwrap();
    let contrast=delta(ink[0],ink[1],ink[2]);
    ensure!(contrast>=96,"glyph lacks contrast");
    let near=|r:u8,g:u8,b:u8|r.abs_diff(ink[0]).max(g.abs_diff(ink[1])).max(b.abs_diff(ink[2]))<=contrast/3;
    let mask:Vec<bool>=rgb.chunks_exact(3).map(|p|near(p[0],p[1],p[2])).collect();
    let mut l=tw;let mut t=th;let mut r=0;let mut b=0;
    let mut count=0;
    for i in 0..tw*th {
        if mask[i as usize]{l=l.min(i%tw);r=r.max(i%tw);t=t.min(i/tw);b=b.max(i/tw);count+=1;}
    }
    let (a,c)=(r-l+1,b-t+1);
    ensure!(a>=5 && c>=5 && count>=12 && count*10<a*c*9,"insufficient glyph detail");
    let mut active:Vec<u8>=pixels.chunks_exact(4).map(|p|near(p[2],p[1],p[0]) as u8).collect();
    let mut queue=Vec::new();
    let mut matches=vec![];
    let mut uncertain=0;
    let mut budget=MAX_PIXELS*4;
    for start in 0..w*h{
        if active[start as usize]!=1 {continue}
        queue.clear();queue.push(start);active[start as usize]=2;
        let(mut x,mut y,mut end_x,mut end_y)=(w,h,0,0);
        let mut i=0;
        while i<queue.len(){
            let j=queue[i];i+=1;
            let(u,v)=(j%w,j/w);
            x=x.min(u);y=y.min(v);end_x=end_x.max(u);end_y=end_y.max(v);
            for yy in v.saturating_sub(1)..=(v+1).min(h-1){
                for xx in u.saturating_sub(1)..=(u+1).min(w-1){
                    let n=yy*w+xx;
                    if active[n as usize]==1{active[n as usize]=2;queue.push(n);}
                }
            }
        }
        let(width,height)=(end_x-x+1,end_y-y+1);
        if width*2>=a && height*2>=c && width<=a*4 && height<=c*4 &&
            (width*c).abs_diff(height*a)<=a+c{
            budget=budget.checked_sub((width*height) as usize).context("glyph comparison budget exhausted")?;
            let(mut union,mut both)=(0,0);
            for dy in 0..height{for dx in 0..width{
                let observed=active[((y+dy)*w+x+dx)as usize]==2;
                let col=l+(dx*2+1)*a/(width*2);
                let row=t+(dy*2+1)*c/(height*2);
                let expected=mask[(row*tw+col) as usize];
                union+=u32::from(expected||observed);both+=u32::from(expected&&observed);
            }}
            if both*100>=union*98{
                ensure!(matches.len()<64,"glyph match budget exceeded");
                matches.push(Region{x,y,width,height});
            }else if both*100>=union*80{uncertain+=1;}
        }
        for &n in &queue{active[n as usize]=0;}
    }
    Ok((matches,uncertain))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal{pub reference:ReferenceRequest,pub witness:String}
impl Goal{
    pub fn run(&self,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
        let r=&self.reference;
        r.validate()?;
        ensure!(r.region.is_none(),"icon mutation requires full-window search");
        VisualGroundRequest{window:r.window.clone(),process_created:r.process_created,query:self.witness.clone(),native_target:None,region:None}.validate()?;
        let v=execute(&Action::DesktopVisualReference{request:r.clone()})?;
        ensure!(v["verified"]==true && v["input_dispatched"]==false && v["authorization"]=="proposal_only"
            && v["whole_frame_examined"]==true && v["status"]=="unique_reference_requires_review"
            && v["uncertain_candidates"]==0 && v["candidates"].as_array().is_some_and(|c|c.len()==1),
            "no unique graphical reference, input refused");
        let request=VisualClickRequest{window:r.window.clone(),process_created:r.process_created,
            source:serde_json::from_value(v["source"].clone())?,target:serde_json::from_value(v["candidates"][0].clone())?,
            frame_sha256_base64:v["frame_sha256_base64"].as_str().context("unbound icon")?.into(),
            foreground_pointer:false,witness:self.witness.clone()};
        request.validate()?;
        let result=execute(&Action::DesktopVisualClick{request})?;
        ensure!(result["verified"]==true && result["visible_witness_verified"]==true
            && result["input_dispatched"]==true,"unverified icon outcome, no replay");
        Ok(json!({"route":"G4","result":result,"model_calls":0,"verified":true,"task_outcome_verified":false}))
    }
}

#[test]
fn scaled_glyph_duplicate_and_missing(){
    let mut rgb=vec![255;12*12*3];
    for y in 1..11{for x in 1..11{
        if (4..8).contains(&x)||(4..8).contains(&y){rgb[(y*12+x)*3..(y*12+x)*3+3].fill(0)}
    }}
    let mut f=vec![255;160*90*4];
    for (k,n) in [1,2,3].into_iter().enumerate(){
        let boxes=detect(160,90,&f,12,12,&rgb).unwrap();
        assert_eq!(boxes.0.len(),k);assert_eq!(boxes.1,0);
        for y in 0..12*n{for x in 0..12*n{
            let j=((y+9)*160+x+k*50+10)*4;
            f[j..j+3].fill(rgb[(y/n*12+x/n)*3]);
        }}
    }
    let (boxes,uncertain)=detect(160,90,&f,12,12,&rgb).unwrap();
    assert_eq!(boxes[2],Region{x:113,y:12,width:30,height:30});assert_eq!(uncertain,0);
    f[((12*160+124)*4)..((12*160+124)*4+3)].fill(0);
    assert!(detect(160,90,&f[..128],12,12,&rgb).is_err());
}
