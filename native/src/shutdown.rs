//! 信号与控制台回调只设置退出标志。状态写入和任务回收都由主线程执行。
use anyhow::Result;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn requested() -> bool {
    REQUESTED.load(Ordering::Acquire)
}

#[cfg(unix)]
extern "C" fn signal_handler(_: libc::c_int) {
    REQUESTED.store(true, Ordering::Release);
}

#[cfg(unix)]
pub fn install() -> Result<()> {
    // SAFETY: libc::sigaction 为 C POD 结构体，零初始化后再设置合法字段。
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = signal_handler as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_RESTART;
    // SAFETY: &mut action.sa_mask 指向栈上有效的 sigset_t。
    if unsafe { libc::sigemptyset(&mut action.sa_mask) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: signal_handler 仅做异步信号安全的原子写，action 已完整初始化。
        if unsafe { libc::sigaction(sig, &action, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[cfg(windows)]
unsafe extern "system" fn console_handler(event: u32) -> i32 {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    };
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => {
            REQUESTED.store(true, Ordering::Release);
            1
        }
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            REQUESTED.store(true, Ordering::Release);
            // Windows 在窗口关闭回调返回时会结束进程。主线程在系统的宽限期内
            // 完成正常退出；这个独立的系统回调线程不持有任何工作台资源或锁。
            unsafe { windows_sys::Win32::System::Threading::Sleep(5000) };
            1
        }
        _ => 0,
    }
}

#[cfg(windows)]
pub fn install() -> Result<()> {
    use windows_sys::Win32::Foundation::ERROR_INVALID_HANDLE;
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    if unsafe { SetConsoleCtrlHandler(Some(console_handler), 1) } == 0 {
        let error = io::Error::last_os_error();
        // 无控制台的图形入口不会收到控制台事件。
        if error.raw_os_error() != Some(ERROR_INVALID_HANDLE as i32) {
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn termination_notification_is_handled_by_main_loop() -> Result<()> {
        const MARKER: &str = "TALOS_AGW_SIGNAL_FIXTURE";
        if let Some(event) = std::env::var_os(MARKER) {
            install()?;
            assert!(!requested());
            #[cfg(unix)]
            {
                let sig = event.to_string_lossy().parse::<i32>()?;
                // SAFETY: 本测试运行在独立子进程中，install() 已注册信号处理器。
                let rc = unsafe { libc::raise(sig) };
                assert_eq!(rc, 0);
            }
            #[cfg(windows)]
            {
                let event = event.to_string_lossy().parse::<u32>()?;
                assert_eq!(unsafe { console_handler(event) }, 1);
            }
            assert!(requested());
            return Ok(());
        }
        // 每个事件在独立测试进程内触发，不影响本机的其他控制台或测试。
        #[cfg(unix)]
        let events = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];
        #[cfg(windows)]
        let events = [
            windows_sys::Win32::System::Console::CTRL_C_EVENT,
            windows_sys::Win32::System::Console::CTRL_BREAK_EVENT,
        ];
        for event in events {
            let result = Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "shutdown::tests::termination_notification_is_handled_by_main_loop",
                ])
                .env(MARKER, event.to_string())
                .output()?;
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        Ok(())
    }
}
