//! Irreversible, process-local Linux filesystem confinement.
//! Invoke before creating threads or opening untrusted workspace files.
use anyhow::{bail, Result};
use std::path::Path;

#[cfg(target_os="linux")]
pub fn restrict_workspace(root: &Path) -> Result<()> {
    use anyhow::Context;
    use std::{ffi::CString, os::{fd::{FromRawFd, OwnedFd}, unix::ffi::OsStrExt}};
    let path = CString::new(root.as_os_str().as_bytes())?;
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if fd < 0 { return Err(std::io::Error::last_os_error()).context("open workspace root"); }
    let root_fd = unsafe { OwnedFd::from_raw_fd(fd) };
    restrict_fd(&root_fd)
}
#[cfg(target_os="linux")]
pub(crate) fn restrict_fd(root_fd: &std::os::fd::OwnedFd) -> Result<()> {
    use anyhow::{ensure, Context};
    use std::os::fd::{FromRawFd, OwnedFd, AsRawFd};
    // Linux UAPI: landlock_create_ruleset, add_rule, restrict_self.
    const VERSION: libc::c_uint = 1;
    const PATH_BENEATH: libc::c_int = 1;
    // ABI 3 supports file truncation; ABI 4 adds TCP bind/connect.
    const FS: u64 = (1 << 15) - 1;
    const NET: u64 = 3;
    #[repr(C)]
    struct Ruleset { handled_access_fs: u64, handled_access_net: u64 }
    #[repr(C, packed)]
    struct PathBeneath { allowed_access: u64, parent_fd: i32 }
    let abi = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<u8>(), 0usize, VERSION) };
    ensure!(abi >= 4, "Landlock ABI 4+ required; isolation unavailable (ABI {abi})");
    let rules = Ruleset { handled_access_fs: FS, handled_access_net: NET };
    let fd = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &rules, std::mem::size_of::<Ruleset>(), 0u32) };
    if fd < 0 { return Err(std::io::Error::last_os_error()).context("create Landlock ruleset"); }
    let rules_fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    // Read/write ordinary files and create directories only. No execution,
    // delete, link, special-file creation, rename, or network allow rules.
    let allow = (1u64<<1)|(1<<2)|(1<<3)|(1<<7)|(1<<8);
    let rule = PathBeneath { allowed_access: allow, parent_fd: root_fd.as_raw_fd() };
    let rc = unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules_fd.as_raw_fd(), PATH_BENEATH, &rule, 0u32) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("add workspace rule"); }
    let rc = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("no_new_privs"); }
    let rc = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules_fd.as_raw_fd(), 0u32) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("apply Landlock"); }
    Ok(())
}
#[cfg(not(target_os="linux"))]
pub fn restrict_workspace(_: &Path) -> Result<()> {
    bail!("hostile-workspace isolation is not implemented for this OS")
}
