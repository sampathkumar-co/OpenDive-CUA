//! Cross-platform semantic window identity and fail-closed selector checks.
//! Read-only G2 foundation. These checks do not authorize an OS mutation.
use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};
use std::collections::HashSet;
pub const MAX_WINDOWS:usize=128;
pub const MAX_LABEL_BYTES:usize=2048;
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub handle:u64,
    pub pid:u32,
    pub class:String,
    pub name:String,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot{
    pub windows:Vec<Window>,
    pub truncated:bool,
}
impl Snapshot{
    pub fn validate(&self)->Result<()>{
        ensure!(self.windows.len()<=MAX_WINDOWS,"snapshot exceeds window budget");
        let mut handles=HashSet::new();
        for w in &self.windows{
            ensure!(w.handle!=0&&w.pid!=0,"invalid native window identity");
            ensure!(w.class.len()<=MAX_LABEL_BYTES&&w.name.len()<=MAX_LABEL_BYTES,"window label exceeds budget");
            ensure!(handles.insert(w.handle),"duplicate native window handle");
        }
        Ok(())
    }
    /// No fuzzy matching, no fallback to coordinates, no selecting the first
    /// of several matches. A truncated snapshot is unsuitable for selection.
    pub fn exact(&self,expected:&Window)->Result<&Window>{
        self.validate()?;
        ensure!(!self.truncated,"incomplete snapshot");
        let mut found=self.windows.iter().filter(|w|*w==expected);
        let w=found.next().ok_or_else(||anyhow::anyhow!("stale or absent window"))?;
        ensure!(found.next().is_none(),"ambiguous window");
        Ok(w)
    }
    /// Compare a fresh read to the approved identity; handles may be reused,
    /// therefore this is only a preliminary check, not dispatch authorization.
    pub fn revalidate(&self,expected:&Window,fresh:&Snapshot)->Result<()>{
        self.exact(expected)?;
        fresh.exact(expected)?;
        Ok(())
    }
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditTarget {
    pub root:Window,pub handle:u64,pub parent:u64,pub thread:u32,
    pub control_id:i32,pub process_created:u64,pub multiline:bool,
}
/// Semantic selection operations on bounded Unicode text. Positions use UTF-16.
/// Logical edit chords. These have no global keyboard or clipboard effects.
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum EditKey { A, Left, Right, Home, End }
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum EditModifier { Ctrl, Shift }
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub enum EditSelection {
    Shortcut{key:EditKey,modifiers:Vec<EditModifier>},
    SelectAll, Home, End, Range{start:u16,end:u16}, ExtendToStart, ExtendToEnd, SelectWord, MoveLeft, MoveRight, ExtendLeft, ExtendRight,
    MoveWordLeft, MoveWordRight, ExtendWordLeft, ExtendWordRight,
    LineStart, LineEnd, ExtendLineStart, ExtendLineEnd }
impl EditSelection {
    pub fn from_selection(&self,text:&str,before:[u16;2])->Result<(u16,u16)> {
        if let Self::Shortcut{key,modifiers}=self {
            let ctrl=modifiers.contains(&EditModifier::Ctrl);
            let shift=modifiers.contains(&EditModifier::Shift);
            ensure!(modifiers.len()==ctrl as usize+shift as usize,"duplicate edit modifier");
            let operation=match (key,ctrl,shift) {
                (EditKey::A,true,false)=>Self::SelectAll,
                (EditKey::A,_,_)=>anyhow::bail!("unsupported edit chord"),
                (EditKey::Left,false,false)=>Self::MoveLeft,
                (EditKey::Left,false,true)=>Self::ExtendLeft,
                (EditKey::Left,true,false)=>Self::MoveWordLeft,
                (EditKey::Left,true,true)=>Self::ExtendWordLeft,
                (EditKey::Right,false,false)=>Self::MoveRight,
                (EditKey::Right,false,true)=>Self::ExtendRight,
                (EditKey::Right,true,false)=>Self::MoveWordRight,
                (EditKey::Right,true,true)=>Self::ExtendWordRight,
                (EditKey::Home,false,false)=>Self::LineStart,
                (EditKey::Home,false,true)=>Self::ExtendLineStart,
                (EditKey::Home,true,false)=>Self::Home,
                (EditKey::Home,true,true)=>Self::ExtendToStart,
                (EditKey::End,false,false)=>Self::LineEnd,
                (EditKey::End,false,true)=>Self::ExtendLineEnd,
                (EditKey::End,true,false)=>Self::End,
                (EditKey::End,true,true)=>Self::ExtendToEnd,
            };
            return operation.from_selection(text,before);
        }
        let [a,b]=before;
        let len=text.encode_utf16().count();
        ensure!(len<=2048 && a<=b && b as usize<=len,"invalid selection");
        let n=len as u16;
        let units:Vec<_>=text.encode_utf16().collect();
        let boundary=|i:u16| {
            let i=i as usize;
            i==0||i==units.len()||(!(0xdc00..=0xdfff).contains(&units[i])&&!(units[i-1]==13&&units[i]==10))
        };
        ensure!(boundary(a)&&boundary(b),"selection splits character or line ending");
        ensure!((1..=2048).contains(&len)&&!text.contains('\0'),"selection text budget");
        // Logical UTF-16 movement, not simulated physical shortcuts.
        // A visual caret's direction in bidi text cannot be inferred here.
        if matches!(self,Self::MoveLeft|Self::MoveRight|Self::ExtendLeft|Self::ExtendRight){
            let left=matches!(self,Self::MoveLeft|Self::ExtendLeft);
            let extend=matches!(self,Self::ExtendLeft|Self::ExtendRight);
            if a!=b{
                ensure!(!extend,"ambiguous selection anchor");
                let caret=if left{a}else{b};
                return Ok((caret,caret));
            }
            let next=if left{(0..a).rev().find(|&i|boundary(i))}
                else{(a+1..=n).find(|&i|boundary(i))}.ok_or_else(||anyhow::anyhow!("caret already at document boundary"))?;
            return Ok(if extend{(a.min(next),a.max(next))}else{(next,next)});
        }
        // Logical word and hard-line movement. No visual line wrapping or
        // locale-specific keyboard behavior is inferred. Require a real caret.
        if matches!(self,Self::MoveWordLeft|Self::MoveWordRight|Self::ExtendWordLeft|Self::ExtendWordRight|
            Self::LineStart|Self::LineEnd|Self::ExtendLineStart|Self::ExtendLineEnd){
            ensure!(a==b,"ambiguous selection anchor");
            let mut offsets=vec![0u16];
            let chars:Vec<char>=text.chars().collect();
            for c in &chars{offsets.push(offsets.last().copied().unwrap()+c.len_utf16() as u16);}
            let i=offsets.binary_search(&a).map_err(|_|anyhow::anyhow!("invalid caret"))?;
            let word=|c:char|c.is_alphanumeric()||c=='_';
            let newline=|c:char|c=='\r'||c=='\n';
            let mut j=i;
            match self{
                Self::MoveWordLeft|Self::ExtendWordLeft=>{
                    while j>0&&!word(chars[j-1]){j-=1;}
                    while j>0&&word(chars[j-1]){j-=1;}
                },
                Self::MoveWordRight|Self::ExtendWordRight=>{
                    while j<chars.len()&&word(chars[j]){j+=1;}
                    while j<chars.len()&&!word(chars[j]){j+=1;}
                },
                Self::LineStart|Self::ExtendLineStart=>while j>0&&!newline(chars[j-1]){j-=1;},
                Self::LineEnd|Self::ExtendLineEnd=>while j<chars.len()&&!newline(chars[j]){j+=1;},
                _=>unreachable!()
            }
            let next=offsets[j];
            ensure!(boundary(next)&&next!=a,"caret already at requested boundary");
            let extend=matches!(self,Self::ExtendWordLeft|Self::ExtendWordRight|Self::ExtendLineStart|Self::ExtendLineEnd);
            return Ok(if extend{(a.min(next),a.max(next))}else{(next,next)});
        }
        let range=match self {
            Self::ExtendToStart|Self::ExtendToEnd|Self::SelectWord=>{
                ensure!(a==b,"ambiguous selection anchor");
                match self {
                    Self::ExtendToStart=>Self::Range{start:0,end:a},
                    Self::ExtendToEnd=>Self::Range{start:a,end:n},
                    _=>{
                        // A word is an alphanumeric/underscore run at the caret.
                        // Never round an offset into a surrogate pair.
                        let mut offset=0u16;
                        let mut start=0u16;
                        let mut end=n;
                        for c in text.chars(){
                            let next=offset+c.len_utf16() as u16;
                            ensure!(!(offset<a && a<next),"invalid caret");
                            if !(c.is_alphanumeric()||c=='_'){
                                if offset>=a {end=offset;break;}
                                start=next;
                            }
                            offset=next;
                        }
                        ensure!(start<=a && a<end,"no word at caret");
                        Self::Range{start,end}
                    }
                }
            }
            _=>return self.bounds(text),
        };
        range.bounds(text)
    }
    pub fn bounds(&self,text:&str)->Result<(u16,u16)> {
        let n=text.encode_utf16().count();
        ensure!((1..=2048).contains(&n)&&!text.contains('\0'),"selection text budget");
        let n=n as u16;
        let (a,b)=match *self {
            Self::Shortcut{..}=>anyhow::bail!("shortcut requires a selection snapshot"),
            Self::ExtendToStart|Self::ExtendToEnd|Self::SelectWord|Self::MoveLeft|Self::MoveRight|Self::ExtendLeft|Self::ExtendRight|
            Self::MoveWordLeft|Self::MoveWordRight|Self::ExtendWordLeft|Self::ExtendWordRight|Self::LineStart|Self::LineEnd|Self::ExtendLineStart|Self::ExtendLineEnd=>anyhow::bail!("caret required"),
            Self::SelectAll=>(0,n), Self::Home=>(0,0), Self::End=>(n,n),
            Self::Range{start,end}=>{
                ensure!(start<end&&end<=n,"selection outside document");
                let units:Vec<_>=text.encode_utf16().collect();
                for i in [start as usize,end as usize] {
                    if i>0 && i<units.len() {
                        ensure!(!(0xdc00..=0xdfff).contains(&units[i]) && !(units[i-1]==13&&units[i]==10),"split character or line ending");
                    }
                }
                (start,end)
            }
        };
        Ok((a,b))
    }
}
#[test]
fn logical_shortcuts_are_bounded_and_order_independent(){
    use EditKey::*;
    use EditModifier::*;
    let run=|key,modifiers|EditSelection::Shortcut{key,modifiers}.from_selection("ab cd\r\n😀",[3,3]);
    assert_eq!(run(A,vec![Ctrl]).unwrap(),(0,9));
    assert_eq!(run(Right,vec![Shift,Ctrl]).unwrap(),(3,9));
    assert_eq!(run(Right,vec![Ctrl,Shift]).unwrap(),(3,9));
    assert_eq!(run(End,vec![Shift]).unwrap(),(3,5));
    assert_eq!(run(Home,vec![Ctrl]).unwrap(),(0,0));
    assert!(run(A,vec![]).is_err());
    assert!(run(Left,vec![Ctrl,Ctrl]).is_err());
    assert!(serde_json::from_str::<EditSelection>(r#"{"kind":"shortcut","key":"left","modifiers":["alt"]}"#).is_err());
    let op=serde_json::from_str::<EditSelection>(r#"{"kind":"shortcut","key":"right","modifiers":["shift"]}"#).unwrap();
    assert_eq!(op.from_selection("😀",[0,0]).unwrap(),(0,2));
    assert!(op.from_selection("😀",[1,1]).is_err());
}
#[test]
fn logical_word_and_hard_line_operations(){
    let t="ab 😀 cd_2\r\nxyz";
    // UTF-16: ab=0..2, emoji=3..5, cd_2=6..10, CRLF=10..12.
    assert_eq!(EditSelection::MoveWordRight.from_selection(t,[0,0]).unwrap(),(6,6));
    assert_eq!(EditSelection::MoveWordLeft.from_selection(t,[12,12]).unwrap(),(6,6));
    assert_eq!(EditSelection::ExtendWordRight.from_selection(t,[6,6]).unwrap(),(6,12));
    assert_eq!(EditSelection::ExtendWordLeft.from_selection(t,[9,9]).unwrap(),(6,9));
    assert_eq!(EditSelection::LineStart.from_selection(t,[8,8]).unwrap(),(0,0));
    assert_eq!(EditSelection::ExtendLineEnd.from_selection(t,[8,8]).unwrap(),(8,10));
    assert_eq!(EditSelection::ExtendLineStart.from_selection(t,[14,14]).unwrap(),(12,14));
    assert!(EditSelection::LineEnd.from_selection(t,[10,10]).is_err());
    assert!(EditSelection::MoveWordRight.from_selection(t,[4,4]).is_err());
    assert!(EditSelection::ExtendWordRight.from_selection(t,[1,2]).is_err());
    assert!(EditSelection::MoveWordLeft.bounds(t).is_err());
}
#[test]
fn selection_boundaries(){
    assert_eq!(EditSelection::SelectAll.bounds("a😀b").unwrap(),(0,4));
    assert!(EditSelection::Range{start:0,end:2}.bounds("a😀b").is_err());
    assert!(EditSelection::Range{start:0,end:2}.bounds("a\r\nb").is_err());
    assert!(EditSelection::Range{start:0,end:3}.bounds("ab").is_err());
}
#[test]
fn selection_shortcuts_require_a_real_caret(){
    assert_eq!(EditSelection::SelectWord.from_selection("a b_2!",[3,3]).unwrap(),(2,5));
    assert!(EditSelection::SelectWord.from_selection("a b",[1,1]).is_err());
    assert!(EditSelection::ExtendToStart.from_selection("a b",[1,2]).is_err());
    assert!(EditSelection::ExtendToEnd.from_selection("a\r\nb",[2,2]).is_err());
    assert_eq!(EditSelection::ExtendToStart.from_selection("abc",[2,2]).unwrap(),(0,2));
}
#[test]
fn logical_keyboard_selection_preserves_utf16_and_crlf(){
    let t="a😀\r\nb";
    assert_eq!(EditSelection::MoveRight.from_selection(t,[1,1]).unwrap(),(3,3));
    assert_eq!(EditSelection::MoveRight.from_selection(t,[3,3]).unwrap(),(5,5));
    assert_eq!(EditSelection::MoveLeft.from_selection(t,[5,5]).unwrap(),(3,3));
    assert_eq!(EditSelection::ExtendLeft.from_selection(t,[3,3]).unwrap(),(1,3));
    assert_eq!(EditSelection::ExtendRight.from_selection(t,[3,3]).unwrap(),(3,5));
    assert_eq!(EditSelection::MoveLeft.from_selection(t,[1,3]).unwrap(),(1,1));
    assert!(EditSelection::MoveLeft.from_selection(t,[2,2]).is_err());
    assert!(EditSelection::Home.from_selection(t,[4,4]).is_err());
    assert!(EditSelection::ExtendRight.from_selection(t,[1,3]).is_err());
    assert!(EditSelection::MoveLeft.from_selection(t,[0,0]).is_err());
}
impl EditTarget{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.root.clone()],truncated:false}.validate()?;
        ensure!(self.handle>0&&self.parent>0&&self.thread>0&&self.process_created>0&&self.handle!=self.root.handle,"invalid edit identity");
        Ok(())
    }
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiaTarget{
    #[serde(default,skip_serializing_if="Option::is_none")] pub tree_path:Option<Vec<u32>>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub hosted:Option<HostedScope>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub native_handle:Option<u64>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub selection_container_handle:Option<u64>,
    pub root:Window,pub process_created:u64,pub runtime:Vec<i32>,pub role:i32,
    pub name:String,pub automation_id:String,
}
impl UiaTarget{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.root.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&(1..=32).contains(&self.runtime.len()),"invalid UIA identity");
        if let Some(path)=&self.tree_path{validate_tree_path(path)?;ensure!(!path.is_empty(),"root is not an action target");}
        if let Some(scope)=&self.hosted{scope.validate()?;ensure!(scope.child==self.root&&scope.child_created==self.process_created,"hosted identity mismatch");}
        ensure!(self.native_handle.is_none_or(|h|h>0&&h!=self.root.handle&&h<=usize::MAX as u64),"invalid native UIA handle");
        ensure!(self.selection_container_handle.is_none_or(|h|self.native_handle.is_none()&&matches!(self.role,50007|50013|50019|50024|50029)&&h>0&&h!=self.root.handle&&h<=usize::MAX as u64),"invalid selection container handle");
        ensure!(matches!(self.role,50000|50002|50003|50004|50007|50011|50013|50019|50020|50024|50029)||self.role==50030&&self.native_handle.is_some()||self.tree_path.is_some()&&(50000..=50040).contains(&self.role),"unsupported UIA control role");
        ensure!([&self.name,&self.automation_id].iter().all(|s|s.encode_utf16().count()<=256&&!s.contains('\0')),"invalid UIA label");
        Ok(())
    }
}
pub fn validate_uia_change(expected:&str,value:&str)->Result<()>{
    ensure!(expected!=value&&[expected,value].iter().all(|s|s.encode_utf16().count()<=2048&&!s.contains('\0')),"invalid or unchanged UIA state");Ok(())
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedScope{pub host:Window,pub host_created:u64,pub child:Window,pub child_created:u64}
impl HostedScope{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.host.clone(),self.child.clone()],truncated:false}.validate()?;
        ensure!(self.host.class=="ApplicationFrameWindow"&&self.child.class=="Windows.UI.Core.CoreWindow"&&self.host.pid!=self.child.pid&&self.host_created>0&&self.child_created>0,"invalid hosted application scope");
        Ok(())
    }
}

pub fn validate_appearance(t:&UiaTarget,id:&str,name:&str)->Result<()>{
    ensure!(t.role==50000&&(t.hosted.is_some()||t.tree_path.is_some()),"appearance witness requires a hosted or exact path-pinned button");
    ensure!(!id.is_empty()&&id.len()<=64&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')&&id!=t.automation_id,"invalid appearance witness ID");
    ensure!(!name.is_empty()&&name.encode_utf16().count()<=256&&!name.contains('\0'),"invalid appearance witness label");Ok(())
}

/// An explicit state transition in which a native trigger is destroyed
/// and a separately named witness becomes visible. Not a generic waiver
/// of post-dispatch identity checks.
pub fn validate_disappearance(t:&UiaTarget,id:&str,name:&str)->Result<()>{
    validate_appearance(t,id,name)?;
    ensure!(t.hosted.is_none()&&t.tree_path.is_some()&&t.native_handle.is_some_and(|h|h>0&&h!=t.root.handle),"disappearance requires a path-pinned native child window");
    Ok(())
}
pub const UIA_MAX_PATH:usize=24;
pub const UIA_MAX_SIBLINGS:u32=512;
pub const UIA_MAX_PAGE:u8=16;
/// Longest document Live reads and changes as a whole.
pub const LONG_TEXT:usize=30_000;
pub fn validate_long_text(expected:&str,value:&str)->Result<()>{
    ensure!(expected!=value&&[expected,value].iter().all(|text|text.encode_utf16().count()<=LONG_TEXT&&!text.contains('\0')),"invalid, unchanged or too long text");Ok(())
}
/// How one exact control is activated. The caller observes what it did.
#[derive(Debug,Clone,Copy,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum UiaPress{#[default]Invoke,Open,PageDown,PageUp,Toggle,Select,Close,Enter}
impl UiaPress{
    pub fn validate(self,target:&UiaTarget)->Result<()>{
        target.validate()?;
        // Everything beyond a plain button needs the exact place it was seen at.
        ensure!(self==Self::Invoke&&target.role==50000||target.tree_path.is_some(),"not a button");
        ensure!(if self==Self::Enter{matches!(target.role,50004|50030)}else{!matches!(target.role,50004|50020|50030)},"text is not pressed");Ok(())
    }
}
pub fn validate_tree_path(path:&[u32])->Result<()>{
    ensure!(path.len()<=UIA_MAX_PATH&&path.iter().all(|i|*i<UIA_MAX_SIBLINGS),"invalid bounded UIA tree path");Ok(())
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiaPageRequest{
    pub window:Window,
    #[serde(default,skip_serializing_if="Option::is_none")] pub hosted:Option<HostedScope>,
    pub process_created:u64,pub path:Vec<u32>,pub parent_runtime:Vec<i32>,pub offset:u32,pub limit:u8,
}
impl UiaPageRequest{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        if let Some(s)=&self.hosted{s.validate()?;ensure!(s.child==self.window&&s.child_created==self.process_created,"hosted page scope mismatch");}
        validate_tree_path(&self.path)?;
        ensure!(self.path.len()<UIA_MAX_PATH&&self.process_created>0&&self.offset<UIA_MAX_SIBLINGS&&(1..=UIA_MAX_PAGE).contains(&self.limit),"invalid UIA page budget");
        ensure!(self.parent_runtime.len()<=32&&(self.path.is_empty()||!self.parent_runtime.is_empty()),"nonroot page requires parent runtime ID");
        Ok(())
    }
}

// Finite values have lawful equality; reject NaN and infinity at decoding.
// The private field prevents construction of an invalid numeric action.
#[derive(Debug,Clone,Copy,PartialEq,Serialize,Deserialize)]
#[serde(try_from="f64",into="f64")]
pub struct UiaNumber(f64);
impl Eq for UiaNumber{}
impl TryFrom<f64> for UiaNumber{
    type Error=&'static str;
    fn try_from(v:f64)->std::result::Result<Self,Self::Error>{
        if v.is_finite(){Ok(Self(if v==0.0{0.0}else{v}))}else{Err("nonfinite UIA value")}
    }
}
impl From<UiaNumber> for f64{fn from(v:UiaNumber)->f64{v.0}}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case",tag="pattern",deny_unknown_fields)]
pub enum UiaTransition{
    RangeValue{expected:UiaNumber,value:UiaNumber},
    HorizontalScroll{expected:UiaNumber,value:UiaNumber},
    VerticalScroll{expected:UiaNumber,value:UiaNumber},
    ExpandCollapse{expected:bool,value:bool},
    Toggle{expected:bool,value:bool},
    SelectItem{expected:bool,value:bool},
}
impl UiaTransition{
    pub fn validate(&self,target:&UiaTarget)->Result<()>{
        target.validate()?;ensure!(target.tree_path.is_some(),"generic transition requires exact discovered tree path");
        match self{
            Self::RangeValue{expected,value}=>ensure!(expected!=value,"invalid range transition"),
            Self::HorizontalScroll{expected,value}|Self::VerticalScroll{expected,value}=>ensure!((0.0..=100.0).contains(&expected.0)&&(0.0..=100.0).contains(&value.0)&&expected!=value,"invalid scroll transition"),
            Self::ExpandCollapse{expected,value}|Self::Toggle{expected,value}=>ensure!(expected!=value,"unchanged boolean state"),
            Self::SelectItem{expected,value}=>ensure!(!expected&&*value,"only explicit single-item selection supported"),
        }Ok(())
    }
    /// An explicit window-state predicate contract, not an identity waiver.
    /// Restrict to boolean state changes which do not replace a selection
    /// set, move unrelated scroll axes, or write document contents.
    pub fn validate_observed(&self,target:&UiaTarget)->Result<()>{
        self.validate(target)?;
        ensure!(target.hosted.is_none()&&!target.name.trim().is_empty()&&!target.name.chars().any(char::is_control)&&!target.automation_id.trim().is_empty()&&!target.automation_id.chars().any(char::is_control),"observed transition requires unhosted exact name and nonempty automation ID");
        ensure!(matches!(self,Self::ExpandCollapse{..}|Self::Toggle{..}),"unsupported observed state predicate");
        Ok(())
    }
    pub fn native(&self)->(i32,f64,f64){match *self{
        Self::RangeValue{expected,value}=>(1,expected.0,value.0),
        Self::HorizontalScroll{expected,value}=>(2,expected.0,value.0),
        Self::VerticalScroll{expected,value}=>(3,expected.0,value.0),
        Self::ExpandCollapse{expected,value}=>(4,expected as u8 as f64,value as u8 as f64),
        Self::Toggle{expected,value}=>(5,expected as u8 as f64,value as u8 as f64),
        Self::SelectItem{expected,value}=>(6,expected as u8 as f64,value as u8 as f64),
    }}
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiaWatchRequest{
    pub window:Window,
    #[serde(default,skip_serializing_if="Option::is_none")]pub hosted:Option<HostedScope>,
    pub process_created:u64,pub duration_ms:u16,
}
impl UiaWatchRequest{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&(100..=1500).contains(&self.duration_ms),"invalid event watch budget");
        if let Some(s)=&self.hosted{s.validate()?;ensure!(s.child==self.window&&s.child_created==self.process_created,"event watch scope mismatch");}
        Ok(())
    }
}

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum UiaReadPattern{Text,Grid,GridItem,Table}
impl UiaReadPattern{pub fn native(self)->i32{match self{Self::Text=>1,Self::Grid=>2,Self::GridItem=>3,Self::Table=>4}}}

pub fn validate_grid_query(target:&UiaTarget,row:u32,column:u32)->Result<()>{
    target.validate()?;
    ensure!(target.tree_path.is_some(),"grid query requires discovered path");
    ensure!(row<=i32::MAX as u32&&column<=i32::MAX as u32,"grid coordinate overflow");Ok(())
}

pub fn validate_hit(t:&UiaTarget,x:i32,y:i32)->Result<()>{
    t.validate()?;ensure!(t.tree_path.is_some()&&t.hosted.is_none(),"hit requires ordinary discovered foreground root");
    ensure!((-131072..=131072).contains(&x)&&(-131072..=131072).contains(&y),"hit coordinate budget");Ok(())
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPreviewRequest{pub window:Window,pub process_created:u64,pub max_edge:u16}
impl WindowPreviewRequest{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&(64..=256).contains(&self.max_edge),"invalid window preview budget");Ok(())
    }
}

pub fn native_document_class(s:&str)->bool{
    ["Edit","RichEdit20W","RICHEDIT50W"].iter().any(|c|s.eq_ignore_ascii_case(c))
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeDocumentTarget{
    pub root:Window,pub process_created:u64,pub handle:u64,pub parent:u64,
    pub thread:u32,pub control_id:i32,pub class:String,pub multiline:bool,pub read_only:bool,
}
impl NativeDocumentTarget{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.root.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&self.handle>0&&self.parent>0&&self.thread>0&&self.handle!=self.root.handle&&native_document_class(&self.class),"invalid native document identity");Ok(())
    }
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentCandidatesRequest{
    pub window:Window,pub process_created:u64,
    pub multiline:bool,
}
impl DocumentCandidatesRequest{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0,"invalid document candidate scope");Ok(())
    }
}

pub fn validate_native_document_replace(t:&NativeDocumentTarget,expected:&str,value:&str,allow_format_loss:bool)->Result<()>{
    t.validate()?;
    ensure!(!t.read_only,"read-only document denied");
    ensure!(t.class.eq_ignore_ascii_case("Edit")||allow_format_loss,"RichEdit full replacement requires explicit formatting-loss consent");
    ensure!(expected!=value&&[expected,value].iter().all(|s|s.encode_utf16().count()<=2048&&!s.contains('\0')),"invalid or unchanged document text");
    ensure!(t.multiline||!value.contains(['\r','\n']),"single-line document cannot contain newline");
    Ok(())
}


// Legacy selection uses a separate identity domain. A child ID is meaningful
// only inside the pinned native parent and complete role-specific inventory.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyChild{pub id:i32,pub flags:u32,pub name:String}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacySelectionTarget{
    pub root:Window,pub process_created:u64,pub parent:u64,pub parent_runtime:Vec<i32>,
    pub role:i32,pub name:String,pub child_id:i32,pub inventory:Vec<LegacyChild>,
}
impl LegacySelectionTarget{
    pub fn query(root:&Window,role:i32,name:&str)->Result<()>{
        Snapshot{windows:vec![root.clone()],truncated:false}.validate()?;
        ensure!(matches!(role,50007|50019)&&!name.trim().is_empty()&&name.encode_utf16().count()<=256&&!name.chars().any(char::is_control),"invalid legacy selection query");Ok(())
    }
    pub fn validate(&self)->Result<()>{
        Self::query(&self.root,self.role,&self.name)?;
        ensure!(self.process_created>0&&self.parent>0&&self.parent!=self.root.handle&&self.parent<=usize::MAX as u64&&(1..=32).contains(&self.parent_runtime.len()),"invalid legacy parent identity");
        ensure!((1..=64).contains(&self.inventory.len()),"invalid legacy inventory size");
        let mut ids=HashSet::new();let mut matches=0;let mut selected=0;
        for item in &self.inventory{
            ensure!(item.id>0&&ids.insert(item.id)&&item.name.encode_utf16().count()<=256&&!item.name.contains('\0'),"invalid legacy child inventory");
            ensure!(item.flags & !0x20218003==0,"invalid legacy state flags");
            if item.flags&2!=0{selected+=1;}
            if item.name==self.name{
                matches+=1;
                ensure!(item.id==self.child_id&&item.flags&0x200000!=0&&item.flags&(1|2|0x8000|0x10000|0x20000000)==0,"legacy item not selectable");
            }
        }
        ensure!(matches==1&&selected<=1,"ambiguous or multi-selected legacy target");Ok(())
    }
}
#[cfg(test)]
mod legacy_identity_tests{
    use super::*;
    fn target()->LegacySelectionTarget{
        LegacySelectionTarget{root:Window{handle:1,pid:2,class:"Window".into(),name:"Root".into()},process_created:3,parent:4,parent_runtime:vec![42,4],role:50007,name:"Second".into(),child_id:2,inventory:vec![LegacyChild{id:1,flags:0x200002,name:"First".into()},LegacyChild{id:2,flags:0x200000,name:"Second".into()}]}
    }
    #[test] fn legacy_identity_is_distinct_and_bounded(){
        let t=target();assert!(t.validate().is_ok());
        let mut x=t.clone();x.parent_runtime.clear();assert!(x.validate().is_err());
        let mut x=t.clone();x.inventory[0].name=x.name.clone();assert!(x.validate().is_err());
        let mut x=t.clone();x.inventory[1].flags|=2;assert!(x.validate().is_err());
        let mut x=t.clone();x.child_id=1;assert!(x.validate().is_err());
        let mut x=t.clone();x.inventory[1].id=1;assert!(x.validate().is_err());
        let mut x=t.clone();x.inventory[1].flags|=0x20000000;assert!(x.validate().is_err());
    }
}
