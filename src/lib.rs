pub mod engine;
pub mod memory;
pub mod workspace;
pub mod planner;
pub mod desktop;
pub mod isolation;
pub mod policy;
pub mod approval;
mod permissions;
pub mod worker;
#[cfg(windows)] mod windows_job;
#[cfg(windows)] mod windows_fs;
#[cfg(windows)] mod windows_token;

#[cfg(windows)] pub mod windows_appcontainer;

pub mod semantic;
#[cfg(windows)] mod windows_discovery;
pub mod controls;
#[cfg(target_os="linux")] mod linux_atspi;

pub mod browser;

#[cfg(windows)] mod windows_edit;

#[cfg(windows)] mod windows_uia;

#[cfg(windows)] mod windows_launch;

#[cfg(windows)] pub mod desktop_session;

#[cfg(windows)] mod windows_hosted;

pub mod uep_resolver;

pub mod desktop_goal;

#[cfg(windows)]
pub mod voice;

pub mod visual_delta;
pub mod visual_features;

pub mod visual_grounding;

pub mod visual_reference;

pub mod visual_model;
#[cfg(any(windows,test))]
mod visual_tracking;
#[cfg(any(windows,test))]
mod visual_semantics;
pub mod perception_provider;
pub mod visual_local;
mod visual_controls;
mod visual_inventory;

pub mod app_identity;
#[cfg(windows)] mod windows_apps;

#[cfg(windows)] mod windows_classic;

pub mod skills;
pub mod adaptive;

mod workflow_checkpoint;
