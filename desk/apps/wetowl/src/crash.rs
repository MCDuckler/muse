//! Windows: WetOwl is a window app (no console window when started from Explorer), but a start
//! from a terminal still prints there. A panic or a crash is written to
//! %LOCALAPPDATA%\WetOwl\wetowl.log and shown in a message box, so a start that fails says why
//! instead of a console flashing by.

use std::{io::Write, path::PathBuf};
use windows::{
    core::PCWSTR,
    Win32::{
        System::{
            Console::{AttachConsole, ATTACH_PARENT_PROCESS},
            Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS},
        },
        UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
    },
};

/// Where crashes are written.
pub fn log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("WetOwl").join("wetowl.log")
}

fn write_log(text: &str) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(f, "--- unix time {now}, build {}\n{text}\n", option_env!("WO_BUILD_COMMIT").unwrap_or("local"));
    }
}

fn message_box(text: &str) {
    // Nobody to click it on CI (GitHub sets CI): the log has it.
    if std::env::var_os("CI").is_some() {
        return;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("WetOwl"));
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR);
    }
}

/// A crash Rust cannot catch (an access violation in native code): logged and shown.
unsafe extern "system" fn on_crash(info: *const EXCEPTION_POINTERS) -> i32 {
    let (code, at) = unsafe {
        info.as_ref()
            .and_then(|i| i.ExceptionRecord.as_ref())
            .map_or((0, 0), |r| (r.ExceptionCode.0 as u32, r.ExceptionAddress as usize))
    };
    let bt = std::backtrace::Backtrace::force_capture();
    let text = format!("crash: exception 0x{code:08x} at 0x{at:x}\n{bt}");
    write_log(&text);
    message_box(&format!("WetOwl crashed (exception 0x{code:08x}).\n\nDetails were written to\n{}", log_path().display()));
    // EXCEPTION_CONTINUE_SEARCH: Windows' own handling goes on (the process ends).
    0
}

/// Call first thing in main.
pub fn install() {
    // From a terminal: print there (the handles stay pipes when redirected, as on CI).
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        write_log(&format!("panic in thread {thread}: {info}\n{bt}"));
        // Only the main thread's panic ends the app; others are logged quietly.
        if thread == "main" {
            message_box(&format!("WetOwl stopped:\n\n{info}\n\nDetails were written to\n{}", log_path().display()));
        }
        previous(info);
    }));
    unsafe {
        SetUnhandledExceptionFilter(Some(on_crash));
    }
}
