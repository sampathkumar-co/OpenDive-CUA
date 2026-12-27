//! Irreversible, process-local Linux filesystem confinement.
//! Invoke before creating threads or opening untrusted workspace files.
use anyhow::{bail, Result};
use std::path::Path;

#[cfg(target_os="linux")]
pub fn restrict_workspace(root: &Path) -> Result<()> {
    restrict_workspace_access(root,true)
}
#[cfg(target_os="linux")]
pub fn restrict_workspace_access(root:&Path,write:bool)->Result<()> {
    use anyhow::Context;
    use std::{ffi::CString, os::{fd::{FromRawFd, OwnedFd}, unix::ffi::OsStrExt}};
    let path = CString::new(root.as_os_str().as_bytes())?;
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if fd < 0 { return Err(std::io::Error::last_os_error()).context("open workspace root"); }
    let root_fd = unsafe { OwnedFd::from_raw_fd(fd) };
    restrict_fd_access(&root_fd,write)
}
#[cfg(target_os="linux")]
pub(crate) fn restrict_fd(root_fd: &std::os::fd::OwnedFd) -> Result<()> {
    restrict_fd_access(root_fd,true)
}
#[cfg(target_os="linux")]
pub(crate) fn restrict_fd_access(root_fd:&std::os::fd::OwnedFd,write:bool)->Result<()> {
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
    let read = (1u64<<2)|(1<<3);
    let allow = if write {read|(1<<1)|(1<<7)|(1<<8)} else {read};
    let rule = PathBeneath { allowed_access: allow, parent_fd: root_fd.as_raw_fd() };
    let rc = unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules_fd.as_raw_fd(), PATH_BENEATH, &rule, 0u32) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("add workspace rule"); }
    let rc = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("no_new_privs"); }
    let rc = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules_fd.as_raw_fd(), 0u32) };
    if rc < 0 { return Err(std::io::Error::last_os_error()).context("apply Landlock"); }
    restrict_syscalls()?;
    Ok(())
}
#[cfg(not(target_os="linux"))]
pub fn restrict_workspace(_: &Path) -> Result<()> {
    bail!("hostile-workspace isolation is not implemented for this OS")
}

// Defense in depth for the single-threaded filesystem worker. Landlock controls
// filesystem and TCP permissions; this filter denies other socket families too.
// It is a denylist, NOT a general arbitrary-code sandbox.
#[cfg(target_os="linux")]
fn restrict_syscalls()->Result<()>{
    use anyhow::ensure;
    #[cfg(target_arch="x86_64")]
    const ARCH:u32=0xc000003e;
    #[cfg(target_arch="aarch64")]
    const ARCH:u32=0xc00000b7;
    #[cfg(not(any(target_arch="x86_64",target_arch="aarch64")))]
    const ARCH:u32=0;
    ensure!(ARCH!=0,"unsupported seccomp architecture");
    const LD:u16=0x20;const JEQ:u16=0x15;const JGE:u16=0x35;const RET:u16=0x06;
    const ALLOW:u32=0x7fff0000;const DENY:u32=0x00050000|libc::EPERM as u32;
    const KILL:u32=0x80000000;
    let stmt=|code,k|libc::sock_filter{code,jt:0,jf:0,k};
    let jump=|code,k,jt,jf|libc::sock_filter{code,jt,jf,k};
    let mut code=vec![stmt(LD,4),jump(JEQ,ARCH,1,0),stmt(RET,KILL),stmt(LD,0),
        jump(JGE,0x40000000,0,1),stmt(RET,DENY)];
    for nr in [libc::SYS_socket,libc::SYS_socketpair,libc::SYS_connect,libc::SYS_bind,
        libc::SYS_listen,libc::SYS_accept,libc::SYS_accept4,libc::SYS_sendto,
        libc::SYS_sendmsg,libc::SYS_sendmmsg,libc::SYS_execve,libc::SYS_execveat,
        libc::SYS_io_uring_setup,libc::SYS_ptrace,libc::SYS_bpf,libc::SYS_mount,
        libc::SYS_umount2,libc::SYS_unshare,libc::SYS_setns,libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev]{
        code.push(jump(JEQ,nr as u32,0,1));code.push(stmt(RET,DENY));
    }
    code.push(stmt(RET,ALLOW));
    let prog=libc::sock_fprog{len:code.len() as u16,filter:code.as_mut_ptr()};
    ensure!(unsafe{libc::prctl(libc::PR_SET_SECCOMP,2,&prog as *const libc::sock_fprog,0,0)}==0,
        "install seccomp filter: {}",std::io::Error::last_os_error());
    Ok(())
}
