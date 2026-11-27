/// The Windows executable uses the GUI subsystem, so Explorer launches never
/// allocate a console. CLI invocations may attach to an existing parent console;
/// they never allocate a new one. Redirected standard handles are left intact.
pub fn attach_for_cli() {
    #[cfg(windows)]
    if cli_invocation() {
        // SAFETY: documented sentinel; no pointers or owned handles involved.
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(u32::MAX);
        }
    }
}
#[cfg(windows)]
fn cli_invocation() -> bool {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--headless" | "--diagnose" | "--help" | "-h" | "--version" | "-V") => {
                return true
            }
            Some(
                "--root"
                | "--query"
                | "--filter"
                | "--max-entries"
                | "--content-limit-mib"
                | "--sort"
                | "--columns",
            ) => {
                args.next();
            }
            _ => {}
        }
    }
    false
}
pub fn report_error(message: &str) {
    eprintln!("Needle: {message}");
    #[cfg(windows)]
    if !cli_invocation() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let text: Vec<u16> = message
            .replace('\0', " ")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = "Needle\0".encode_utf16().collect();
        // SAFETY: valid NUL-terminated UTF-16 strings for this synchronous call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}
