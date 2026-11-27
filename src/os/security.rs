/// A cached elevated scan must not be reused by an unelevated process or a
/// different user merely because both launch the same portable executable.
#[cfg(windows)]
pub fn cache_identity() -> Result<String, String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenElevation, TokenUser,
            TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = std::ptr::null_mut();
    // SAFETY: all out-pointers and buffers below are initialized/aligned and live
    // for their synchronous Win32 calls. Token and LocalAlloc handles are freed.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let result = (|| {
            let mut elevation = std::mem::zeroed::<TOKEN_ELEVATION>();
            let mut needed = 0;
            if GetTokenInformation(
                token,
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut needed,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
            if needed == 0 || needed > 65536 {
                return Err("Cannot size Windows token user".into());
            }
            let mut data = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
            if GetTokenInformation(
                token,
                TokenUser,
                data.as_mut_ptr().cast(),
                needed,
                &mut needed,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let user = &*data.as_ptr().cast::<TOKEN_USER>();
            let mut sid = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mut len = 0;
            while *sid.add(len) != 0 {
                len += 1;
            }
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(sid, len));
            LocalFree(sid.cast());
            Ok(format!(
                "windows:{name}:elevated={}",
                elevation.TokenIsElevated != 0
            ))
        })();
        CloseHandle(token);
        result
    }
}
#[cfg(target_os = "linux")]
pub fn cache_identity() -> Result<String, String> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self")
        .map(|m| format!("linux:uid={}", m.uid()))
        .map_err(|e| e.to_string())
}
