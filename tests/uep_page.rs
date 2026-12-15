use opendive::semantic::{UiaPageRequest,Window,validate_tree_path};
fn req()->UiaPageRequest{
    UiaPageRequest{window:Window{handle:1,pid:2,class:"test".into(),name:"test".into()},hosted:None,process_created:3,path:vec![],parent_runtime:vec![],offset:0,limit:16}
}
#[test]fn page_budget(){let mut q=req();assert!(q.validate().is_ok());q.limit=17;assert!(q.validate().is_err());q.limit=1;q.offset=512;assert!(q.validate().is_err());}
#[test]fn parent_identity(){let mut q=req();q.path=vec![1];assert!(q.validate().is_err());q.parent_runtime=vec![42,9];assert!(q.validate().is_ok());q.process_created=0;assert!(q.validate().is_err());}
#[test]fn path_budget(){assert!(validate_tree_path(&[511;24]).is_ok());assert!(validate_tree_path(&[0;25]).is_err());assert!(validate_tree_path(&[512]).is_err());}
#[test]fn page_rejects_unknown_fields(){let mut x=serde_json::to_value(req()).unwrap();x["allow_foreign"]=serde_json::json!(true);assert!(serde_json::from_value::<UiaPageRequest>(x).is_err());}
