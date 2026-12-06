use anyhow::Result;
use std::io;
use std::net::Shutdown;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

pub(super) type Pipe = UnixStream;
pub(super) struct Child(std::process::Child);

impl Child {
    pub(super) fn pid(&self) -> u32 {
        self.0.id()
    }
    pub(super) fn try_exit(&mut self) -> Result<Option<i32>> {
        Ok(self.0.try_wait()?.map(|s| s.code().unwrap_or(1)))
    }
}

pub(super) struct Interrupt(Pipe, Pipe);
impl Interrupt {
    pub(super) fn new(reader: &Pipe, writer: &Pipe) -> io::Result<Self> {
        Ok(Self(reader.try_clone()?, writer.try_clone()?))
    }
    pub(super) fn finish(&self, _: &[JoinHandle<()>]) {
        let _ = self.0.shutdown(Shutdown::Both);
        let _ = self.1.shutdown(Shutdown::Both);
    }
}

// 先把两端复制到 4 以上，防止管道原始句柄恰好占用对方需要的目标 fd。
fn child_fd(pipe: &Pipe) -> io::Result<OwnedFd> {
    // SAFETY: pipe.as_raw_fd() 为有效已打开的套接字描述符，F_DUPFD_CLOEXEC 仅需整数最小 fd 参数。
    let fd = unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 5) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd 由 fcntl(F_DUPFD_CLOEXEC) 刚刚成功复制且尚未被其他对象接管。
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

pub(super) fn launch(executable: &Path) -> Result<(Child, Pipe, Pipe)> {
    let (reader, child_writes) = UnixStream::pair()?;
    let (writer, child_reads) = UnixStream::pair()?;
    let child_reads = child_fd(&child_reads)?;
    let child_writes = child_fd(&child_writes)?;
    let mut command = Command::new(executable);
    command
        .arg("--remote-debugging-pipe")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    // SAFETY: 在 fork 和 exec 之间只调用 async-signal-safe 的 dup2。
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(child_reads.as_raw_fd(), 3) < 0
                || libc::dup2(child_writes.as_raw_fd(), 4) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok((Child(command.spawn()?), reader, writer))
}
