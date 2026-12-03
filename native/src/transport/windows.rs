use anyhow::{bail, Context, Result};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::thread::JoinHandle;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    SetHandleInformation, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
    EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTUPINFOEXW,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;

pub(super) type Pipe = File;
pub(super) struct Child {
    process: OwnedHandle,
    pid: u32,
}

impl Child {
    pub(super) fn pid(&self) -> u32 {
        self.pid
    }
    pub(super) fn try_exit(&mut self) -> Result<Option<i32>> {
        let process = self.process.as_raw_handle();
        match unsafe { WaitForSingleObject(process, 0) } {
            WAIT_TIMEOUT => Ok(None),
            WAIT_OBJECT_0 => {
                let mut code = 0u32;
                check(unsafe { GetExitCodeProcess(process, &mut code) })?;
                Ok(Some(code as i32))
            }
            _ => Err(io::Error::last_os_error().into()),
        }
    }
}

pub(super) struct Interrupt;
impl Interrupt {
    pub(super) fn new(_: &Pipe, _: &Pipe) -> io::Result<Self> {
        Ok(Self)
    }
    pub(super) fn finish(&self, workers: &[JoinHandle<()>]) {
        // 处理停止标记设定与线程刚进入同步读写之间的竞态。
        while workers.iter().any(|worker| !worker.is_finished()) {
            for worker in workers.iter().filter(|worker| !worker.is_finished()) {
                unsafe {
                    CancelSynchronousIo(worker.as_raw_handle());
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn check(success: i32) -> io::Result<()> {
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn pipe() -> io::Result<(File, File)> {
    let (mut reader, mut writer) = (null_mut(), null_mut());
    check(unsafe { CreatePipe(&mut reader, &mut writer, null(), 0) })?;
    // 成功后两个句柄归 File 管理，后续任何错误都能自动关闭。
    Ok(unsafe { (File::from_raw_handle(reader), File::from_raw_handle(writer)) })
}

struct AttributeList {
    storage: Vec<usize>,
}
impl AttributeList {
    fn new() -> io::Result<Self> {
        let mut bytes = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
        }
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        check(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut bytes)
        })?;
        Ok(Self { storage })
    }
    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_mut_ptr().cast()
    }
}
impl Drop for AttributeList {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.ptr());
        }
    }
}

fn wide(value: &OsStr) -> Result<Vec<u16>> {
    let mut value: Vec<u16> = value.encode_wide().collect();
    if value.contains(&0) {
        bail!("路径含 NUL 字符");
    }
    value.push(0);
    Ok(value)
}

pub(super) fn launch(executable: &Path) -> Result<(Child, Pipe, Pipe)> {
    let (reader, child_write) = pipe()?;
    let (child_read, writer) = pipe()?;
    let handles = [child_read.as_raw_handle(), child_write.as_raw_handle()];
    for handle in handles {
        check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }
    let mut attributes = AttributeList::new()?;
    check(unsafe {
        UpdateProcThreadAttribute(
            attributes.ptr(),
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            handles.as_ptr().cast(),
            size_of_val(&handles),
            null_mut(),
            null(),
        )
    })?;
    let executable_w = wide(executable.as_os_str())?;
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push(format!(
        "\" --remote-debugging-pipe --remote-debugging-io-pipes={},{}",
        handles[0] as usize, handles[1] as usize
    ));
    let mut command = wide(&command)?;
    let cwd = std::env::var_os("USERPROFILE")
        .map(|dir| wide(&dir))
        .transpose()?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.lpAttributeList = attributes.ptr();
    let mut process = PROCESS_INFORMATION::default();
    // 只把此进程需要的两端放进继承清单，不创建窗口服务器或可连接端点。
    check(unsafe {
        CreateProcessW(
            executable_w.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT,
            null(),
            cwd.as_ref().map_or(null(), |v| v.as_ptr()),
            &startup.StartupInfo,
            &mut process,
        )
    })
    .context("无法启动已验证的桌面应用")?;
    let process_handle = unsafe { OwnedHandle::from_raw_handle(process.hProcess) };
    drop(unsafe { OwnedHandle::from_raw_handle(process.hThread) });
    Ok((
        Child {
            process: process_handle,
            pid: process.dwProcessId,
        },
        reader,
        writer,
    ))
}
