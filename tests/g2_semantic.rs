use opendive::semantic::{Snapshot,Window,MAX_WINDOWS};
fn w()->Window{Window{handle:101,pid:22,class:"Fixture".into(),name:"Document".into()}}
fn snap(windows:Vec<Window>)->Snapshot{Snapshot{windows,truncated:false}}
#[test]
fn exact_identity_only(){let a=w();assert_eq!(snap(vec![a.clone()]).exact(&a).unwrap(),&a);}
#[test]
fn stale_identities_are_rejected(){
    let a=w();
    for b in [Window{handle:102,..a.clone()},Window{pid:23,..a.clone()},Window{class:"Other".into(),..a.clone()},Window{name:"Changed".into(),..a.clone()}]{
        assert!(snap(vec![a.clone()]).revalidate(&a,&snap(vec![b])).is_err());
    }
}
#[test]
fn similar_title_cannot_substitute(){let a=w();let b=Window{name:"Document 2".into(),handle:202,..a.clone()};assert!(snap(vec![b]).exact(&a).is_err());}
#[test]
fn duplicate_handles_fail_closed(){let a=w();assert!(snap(vec![a.clone(),a.clone()]).exact(&a).is_err());}
#[test]
fn truncated_snapshot_refused(){let a=w();assert!(Snapshot{windows:vec![a.clone()],truncated:true}.exact(&a).is_err());}
#[test]
fn invalid_identity_and_budget(){
    let a=w();assert!(snap(vec![Window{pid:0,..a.clone()}]).validate().is_err());
    assert!(snap(vec![Window{handle:0,..a.clone()}]).validate().is_err());
    assert!(snap(vec![Window{name:"x".repeat(2049),..a.clone()}]).validate().is_err());
    assert!(snap((0..=MAX_WINDOWS).map(|i|Window{handle:i as u64+1,..a.clone()}).collect()).validate().is_err());
}
#[test]
fn selector_unknown_field_denied(){assert!(serde_json::from_value::<Window>(serde_json::json!({"handle":101,"pid":22,"class":"Fixture","name":"Document","approved":true})).is_err());}
#[test]
fn empty_snapshot_does_not_verify_target(){assert!(snap(vec![]).exact(&w()).is_err());}
