//! Bounded observation-only RGB change detector. No I/O or action authority.
use anyhow::{ensure,Result};
use serde::Serialize;
pub const TILE:usize=32;
pub const MAX_PIXELS:usize=1920*1080;
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize)]
pub struct Region{pub x:u32,pub y:u32,pub width:u32,pub height:u32}
fn frame_len(w:usize,h:usize,channels:usize)->Result<usize>{
    ensure!(w>0&&h>0&&w<=4096&&h<=4096,"invalid visual frame dimensions");
    let n=w.checked_mul(h).ok_or_else(||anyhow::anyhow!("visual frame overflow"))?;
    ensure!(n<=MAX_PIXELS,"visual frame exceeds pixel budget");Ok(n*channels)
}
// Exact byte comparisons, not hashes or thresholds. Report every changed
// tile, including one-pixel changes and partial tiles at the frame edges.
pub fn changed_tiles(w:usize,h:usize,before:&[u8],after:&[u8])->Result<Vec<Region>>{
    changed_packed(w,h,3,before,after)
}
/// Native WGC BGRA bytes, including alpha, compared exactly.
pub fn changed_bgra(w:usize,h:usize,before:&[u8],after:&[u8])->Result<Vec<Region>>{
    changed_packed(w,h,4,before,after)
}
fn changed_packed(w:usize,h:usize,channels:usize,before:&[u8],after:&[u8])->Result<Vec<Region>>{
    let n=frame_len(w,h,channels)?;
    ensure!(before.len()==n&&after.len()==n,"invalid packed frame length");
    let mut regions=Vec::new();
    let stride=w*channels;
    for y in (0..h).step_by(TILE){
        let end_y=(y+TILE).min(h);
        // Skip identical contiguous stripes before visiting individual tiles.
        // Equality is exact, including alpha and single-pixel changes.
        if before[y*stride..end_y*stride]==after[y*stride..end_y*stride]{continue;}
        for x in (0..w).step_by(TILE){
            let end_x=(x+TILE).min(w);
            let changed=(y..end_y).any(|row|{
                let start=row*stride+x*channels;let end=row*stride+end_x*channels;
                before[start..end]!=after[start..end]
            });
            if changed{regions.push(Region{x:x as u32,y:y as u32,width:(end_x-x) as u32,height:(end_y-y) as u32});}
        }
    }
    Ok(regions)
}
#[derive(Debug,Clone,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualWatchRequest{
    pub window:crate::semantic::Window,pub process_created:u64,pub duration_ms:u32,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub state_events:bool,
}
impl VisualWatchRequest{
    pub fn validate(&self)->Result<()>{
        crate::semantic::Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&(250..=10_000).contains(&self.duration_ms),"invalid visual watch duration or identity");Ok(())
    }
}
/// Conservative rectangular union of all changed tiles, with context padding.
//// An empty union schedules no work; a large union falls back to full frame.
//// This describes where to look, not proof of semantic uniqueness.
pub fn perception_region(w:u32,h:u32,regions:&[Region])->Result<Option<crate::visual_grounding::RegionInput>>{
    frame_len(w as usize,h as usize,4)?;
    if regions.is_empty(){return Ok(None);}
    let(mut x,mut y,mut right,mut bottom)=(w,h,0,0);
    for r in regions{
        let b=crate::visual_grounding::RegionInput{x:r.x,y:r.y,width:r.width,height:r.height};b.validate(w,h)?;
        x=x.min(r.x);y=y.min(r.y);right=right.max(r.x+r.width);bottom=bottom.max(r.y+r.height);
    }
    // Padding reduces clipped words, but does not guarantee their completeness.
    x=x.saturating_sub(48);y=y.saturating_sub(48);
    right=right.saturating_add(48).min(w);bottom=bottom.saturating_add(48).min(h);
    if u64::from(right-x)*u64::from(bottom-y)*2>=u64::from(w)*u64::from(h){
        return Ok(Some(crate::visual_grounding::RegionInput{x:0,y:0,width:w,height:h}));
    }
    Ok(Some(crate::visual_grounding::RegionInput{x,y,width:right-x,height:bottom-y}))
}
/// State is confined to a single approved observation. Never persist it or
/// reuse it for another window. The union describes only sampled transitions.
pub struct WatchAccumulator{
    width:usize,height:usize,previous:Vec<u8>,
    union:std::collections::BTreeMap<(u32,u32),u32>,
    pub sample_stamps:Vec<u64>,
    // Ordered zero-based sample indices keyed by tile. Bound the trace
    // independently of the exact totals to avoid unbounded IPC on video.
    edges:Vec<[u32;3]>,
    pub edges_truncated:bool,
    pub frames:u32,pub transitions:u32,pub delta_us:Vec<u128>,
}
impl WatchAccumulator{
    pub fn new()->Self{Self{sample_stamps:Vec::new(),edges:Vec::new(),edges_truncated:false,width:0,height:0,previous:Vec::new(),union:Default::default(),frames:0,transitions:0,delta_us:Vec::new()}}
    pub fn push(&mut self,w:usize,h:usize,pixels:&[u8])->Result<()>{
        ensure!(self.frames<2560&&pixels.len()==frame_len(w,h,4)?,"visual frame budget");
        if self.frames==0{
            self.width=w;self.height=h;self.previous=pixels.to_vec();
        }else{
            ensure!(w==self.width&&h==self.height,"visual watch geometry changed");
            let start=std::time::Instant::now();
            let changed=changed_bgra(w,h,&self.previous,pixels)?;
            if !changed.is_empty(){
                self.transitions+=1;
                // For sparse updates retain all unchanged bytes in place. Bypass
                // many strided copies when a large fraction of tiles changed.
                let dense=changed.len()*TILE*TILE*8>=w*h;
                for region in changed{
                    *self.union.entry((region.y,region.x)).or_default()+=1;
                    if self.edges.len()<2048{self.edges.push([self.frames,region.x,region.y]);}
                    else{self.edges_truncated=true;}
                    if !dense{
                        for row in region.y..region.y+region.height{
                            let start=4*(row as usize*w+region.x as usize);
                            let end=start+4*region.width as usize;
                            self.previous[start..end].copy_from_slice(&pixels[start..end]);
                        }
                    }
                }
                if dense{self.previous.copy_from_slice(pixels);}
            }
            // Measure the complete delta consumer, including union and copy.
            self.delta_us.push(start.elapsed().as_micros());
        }
        self.frames+=1;Ok(())
    }
    #[cfg(any(test,all(windows,feature="visual-ocr")))]
    pub(crate) fn region_changed(&self,w:usize,h:usize,pixels:&[u8],
        region:crate::visual_grounding::RegionInput)->Result<bool>{
        ensure!(pixels.len()==frame_len(w,h,4)?,"invalid wake frame");
        region.validate(w as u32,h as u32)?;
        if self.frames==0{return Ok(false);}
        ensure!(self.width==w&&self.height==h,"wake frame geometry changed");
        Ok((region.y..region.y+region.height).any(|y|{
            let start=4*(y as usize*w+region.x as usize);
            let end=start+4*region.width as usize;
            self.previous[start..end]!=pixels[start..end]
        }))
    }

    #[cfg(all(windows,feature="visual-ocr"))]
    pub(crate) fn last_frame_digest(&self)->Option<String>{
        use sha2::{Digest,Sha256};
        let image=crate::visual_model::encode(self.width as u32,self.height as u32,&self.previous).ok()?;
        Some(format!("{:x}",Sha256::digest(image.png_base64.as_bytes())))
    }
    /// Parallel to regions() in row-major order, including reversions.
    pub fn edges(&self)->&[[u32;3]]{&self.edges}
    pub fn counts(&self)->Vec<u32>{self.union.values().copied().collect()}
    pub fn regions(&self)->Vec<Region>{
        self.union.keys().map(|&(y,x)|Region{x,y,width:(self.width-x as usize).min(TILE) as u32,height:(self.height-y as usize).min(TILE) as u32}).collect()
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn sparse_updates_preserve_exact_history(){
        let (w,h)=(643,355);
        let mut image=vec![0;w*h*4];
        let mut watch=WatchAccumulator::new();
        for n in 0..50{
            image[(n*2293)%(w*h)*4+n%4]^=255;
            image[w*h*4-1]^=1;
            watch.push(w,h,&image).unwrap();
            assert_eq!(watch.previous,image);
        }
        image.fill(17);
        watch.push(w,h,&image).unwrap();
        assert_eq!(watch.previous,image);
    }
    #[test]
    fn selective_region_conservative_bounds(){
        assert!(perception_region(1920,1080,&[]).unwrap().is_none());
        let r=Region{x:32,y:32,width:32,height:32};
        let b=perception_region(1920,1080,&[r]).unwrap().unwrap();
        assert_eq!((b.x,b.y,b.width,b.height),(0,0,112,112));
        let full=perception_region(1920,1080,&[r,Region{x:1900,y:1050,width:20,height:30}]).unwrap().unwrap();
        assert_eq!((full.x,full.y,full.width,full.height),(0,0,1920,1080));
        assert!(perception_region(1920,1080,&[Region{x:1920,y:0,width:1,height:1}]).is_err());
    }
    #[test]
    fn native_bgra_watch_union_and_reversion(){
        let(w,h)=(65,33);let a=vec![0;w*h*4];let mut b=a.clone();
        let mut watch=WatchAccumulator::new();
        watch.push(w,h,&a).unwrap();
        b[(32*w+64)*4+3]=1;watch.push(w,h,&b).unwrap();
        watch.push(w,h,&a).unwrap();watch.push(w,h,&a).unwrap();
        assert_eq!(watch.frames,4);assert_eq!(watch.transitions,2);
        assert_eq!(watch.regions(),vec![Region{x:64,y:32,width:1,height:1}]);
        assert_eq!(watch.delta_us.len(),3);
        assert_eq!(watch.counts(),vec![2]);
        let mut c=a.clone();c[0]=255;watch.push(w,h,&c).unwrap();
        assert_eq!(watch.counts(),vec![1,2]);
        assert!(watch.push(1,1,&[0;4]).is_err());
    }
    #[test]
    fn same_stamp_reversions_are_recorded_in_delivery_order(){
        let mut w=WatchAccumulator::new();
        for x in [0,1,0,0]{
            w.push(1,1,&[x,0,0,255]).unwrap();
            w.sample_stamps.push(100);
        }
        assert_eq!(w.edges(),&[[1,0,0],[2,0,0]]);
        assert_eq!(w.counts(),vec![2]);
        assert!(!w.edges_truncated);
    }
    #[test]
    fn sustained_watch_keeps_bounded_transition_counts(){
        let mut watch=WatchAccumulator::new();
        for i in 0..2560{watch.push(1,1,&[(i%2) as u8;4]).unwrap();}
        assert_eq!(watch.counts(),vec![2559]);
        assert!(watch.edges_truncated);
        assert_eq!(watch.edges().len(),2048);
        assert_eq!(watch.edges()[2047],[2048,0,0]);
        assert!(watch.push(1,1,&[0;4]).is_err());
    }
    #[test]
    fn exact_edge_and_single_channel_changes(){
        let(w,h)=(65,33);let a=vec![0;w*h*3];let mut b=a.clone();
        assert!(changed_tiles(w,h,&a,&b).unwrap().is_empty());
        b[(32*w+64)*3+2]=1;
        assert_eq!(changed_tiles(w,h,&a,&b).unwrap(),vec![Region{x:64,y:32,width:1,height:1}]);
        b[0]=1;assert_eq!(changed_tiles(w,h,&a,&b).unwrap().len(),2);
        assert!(changed_tiles(w,h,&a[..1],&b).is_err());
        assert!(changed_tiles(0,h,&a,&b).is_err());
        assert!(changed_tiles(4096,4096,&a,&b).is_err());
    }
    #[test]
    fn generated_1080p_changes_match_independent_oracle(){
        let(w,h)=(1920usize,1080usize);
        let mut a=vec![0u8;w*h*3];let mut b=a.clone();
        let mut timings=Vec::new();
        let mut seed=0x9e3779b97f4a7c15u64;
        for trial in 0..200{
            let mut expected=std::collections::BTreeSet::new();
            for _ in 0..(trial%17){
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let x=(seed>>32) as usize%w;
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let y=(seed>>32) as usize%h;
                let k=(y*w+x)*3;
                b[k]=a[k].wrapping_add(1);
                expected.insert((y/TILE,x/TILE));
            }
            let begin=std::time::Instant::now();let actual=changed_tiles(w,h,&a,&b).unwrap();timings.push(begin.elapsed().as_micros());
            let got:std::collections::BTreeSet<_>=actual.iter().map(|r|(r.y as usize/TILE,r.x as usize/TILE)).collect();
            assert_eq!(got,expected,"trial {trial}");
            std::mem::swap(&mut a,&mut b);b.copy_from_slice(&a);
        }
        timings.sort_unstable();
        println!("G4_DELTA_COMPONENT trials=200 p95_us={} max_us={} missed_tiles=0 qualification=false capture_measured=false",timings[189],timings[199]);
        let b=vec![255u8;w*h*3];let a=vec![0u8;w*h*3];
        assert_eq!(changed_tiles(w,h,&a,&b).unwrap().len(),w.div_ceil(TILE)*h.div_ceil(TILE));
    }
}

#[cfg(test)]
#[test]
fn wake_region_requires_an_actual_changed_pixel_inside_its_bounds(){
    let mut watch=WatchAccumulator::new();
    let region=crate::visual_grounding::RegionInput{x:5,y:5,width:2,height:2};
    let initial=vec![0;16*16*4];
    assert!(!watch.region_changed(16,16,&initial,region).unwrap());
    watch.push(16,16,&initial).unwrap();
    let mut next=initial.clone();
    next[(5*16+4)*4]=1;
    assert!(!watch.region_changed(16,16,&next,region).unwrap());
    next[(6*16+6)*4]=1;
    assert!(watch.region_changed(16,16,&next,region).unwrap());
    watch.push(16,16,&next).unwrap();
    assert!(!watch.region_changed(16,16,&next,region).unwrap());
}
