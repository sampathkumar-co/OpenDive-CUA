//! Bounded observation-only RGB change detector. No I/O or action authority.
use anyhow::{ensure,Result};
use serde::Serialize;
pub const TILE:usize=32;
pub const MAX_PIXELS:usize=1920*1080;
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize)]
pub struct Region{pub x:u32,pub y:u32,pub width:u32,pub height:u32}
fn frame_len(w:usize,h:usize)->Result<usize>{
    ensure!(w>0&&h>0&&w<=4096&&h<=4096,"invalid visual frame dimensions");
    let n=w.checked_mul(h).ok_or_else(||anyhow::anyhow!("visual frame overflow"))?;
    ensure!(n<=MAX_PIXELS,"visual frame exceeds pixel budget");Ok(n*3)
}
// Exact byte comparisons, not hashes or thresholds. Report every changed
// tile, including one-pixel changes and partial tiles at the frame edges.
pub fn changed_tiles(w:usize,h:usize,before:&[u8],after:&[u8])->Result<Vec<Region>>{
    let n=frame_len(w,h)?;
    ensure!(before.len()==n&&after.len()==n,"invalid RGB frame length");
    let mut regions=Vec::new();
    let stride=w*3;
    for y in (0..h).step_by(TILE){
        let end_y=(y+TILE).min(h);
        for x in (0..w).step_by(TILE){
            let end_x=(x+TILE).min(w);
            let changed=(y..end_y).any(|row|{
                let start=row*stride+x*3;let end=row*stride+end_x*3;
                before[start..end]!=after[start..end]
            });
            if changed{regions.push(Region{x:x as u32,y:y as u32,width:(end_x-x) as u32,height:(end_y-y) as u32});}
        }
    }
    Ok(regions)
}
#[cfg(test)]
mod tests{
    use super::*;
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
