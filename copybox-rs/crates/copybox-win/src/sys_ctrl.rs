use std::ffi::c_void;
use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND,
};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, SW_SHOWNORMAL};

pub fn set_start_with_windows(enable: bool) -> bool {
    unsafe {
        let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let val = format!("\"{}\" --silent", exe.to_string_lossy());
                let wide: Vec<u16> = val.encode_utf16().chain(Some(0)).collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, w!("CopyBox"), 0, REG_SZ, Some(bytes)).is_ok()
            } else {
                false
            }
        } else {
            let _ = RegDeleteValueW(hkey, w!("CopyBox"));
            true
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn open_url_or_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return false;
    }
    let wide: Vec<u16> = trimmed.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let res = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

/// Opens a local file or folder with its default Windows Shell handler.
pub fn open_file_in_shell(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || (!trimmed.starts_with(r"\\") && !Path::new(trimmed).exists()) {
        return false;
    }
    open_url_or_uri(trimmed)
}

/// Opens Windows File Explorer and highlights `path` directly (`/select,"<path>"`).
/// Falls back to opening the parent directory if the file itself was moved or deleted.
pub fn reveal_file_in_explorer(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    let args = if trimmed.starts_with(r"\\") || p.exists() {
        format!("/select,\"{}\"", trimmed.replace('"', ""))
    } else if let Some(parent) = p.parent().filter(|d| d.exists()) {
        format!("\"{}\"", parent.to_string_lossy().replace('"', ""))
    } else {
        return false;
    };
    let w_args: Vec<u16> = args.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let res = ShellExecuteW(
            HWND::default(),
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(w_args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

/// Windows app color preference. Missing/unreadable preferences fall back to light.
/// This is read-only and is shared by painting and the native window backdrop.
pub fn system_uses_light_theme() -> bool {
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    unsafe {
        let result = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        );
        result.is_err() || value != 0
    }
}

const SECURITY_MANDATORY_MEDIUM_RID: u32 = 0x2000;
const SECURITY_MANDATORY_HIGH_RID: u32 = 0x3000;

unsafe fn query_token_integrity_rid(h_tok: HANDLE) -> Option<u32> {
    let mut len = 0u32;
    let _ = GetTokenInformation(h_tok, TokenIntegrityLevel, None, 0, &mut len);
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    if GetTokenInformation(
        h_tok,
        TokenIntegrityLevel,
        Some(buf.as_mut_ptr() as *mut c_void),
        len,
        &mut len,
    )
    .is_err()
    {
        return None;
    }
    let tml = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
    let sid = tml.Label.Sid;
    if sid.0.is_null() {
        return None;
    }
    let count_ptr = GetSidSubAuthorityCount(sid);
    if count_ptr.is_null() || *count_ptr == 0 {
        return None;
    }
    let rid_ptr = GetSidSubAuthority(sid, (*count_ptr as u32) - 1);
    if rid_ptr.is_null() {
        return None;
    }
    Some(*rid_ptr)
}

/// Returns the Mandatory Integrity Level RID for the current process (e.g. 0x2000 Medium, 0x3000 High).
pub fn get_current_process_integrity_rid() -> u32 {
    unsafe {
        let mut h_tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h_tok).is_ok() {
            let rid = query_token_integrity_rid(h_tok);
            let _ = CloseHandle(h_tok);
            if let Some(v) = rid {
                return v;
            }
        }
    }
    SECURITY_MANDATORY_MEDIUM_RID
}

/// Returns true when CopyBox itself is running with High/Administrator integrity (RID >= 0x3000).
pub fn is_current_process_elevated() -> bool {
    get_current_process_integrity_rid() >= SECURITY_MANDATORY_HIGH_RID
}

/// Returns `Ok(rid)` for `pid`, or `Err(true)` when access was denied (typically a higher-integrity process).
pub fn get_process_integrity_rid(pid: u32) -> Result<u32, bool> {
    if pid == 0 {
        return Err(false);
    }
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h_proc) => {
                let mut h_tok = HANDLE::default();
                let res = if OpenProcessToken(h_proc, TOKEN_QUERY, &mut h_tok).is_ok() {
                    let rid = query_token_integrity_rid(h_tok);
                    let _ = CloseHandle(h_tok);
                    rid.ok_or(false)
                } else {
                    Err(GetLastError() == ERROR_ACCESS_DENIED)
                };
                let _ = CloseHandle(h_proc);
                res
            }
            Err(_) => Err(GetLastError() == ERROR_ACCESS_DENIED),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UipiMismatch {
    None,
    /// CopyBox is Medium and target is High (Admin) — Windows blocks drop upward.
    TargetHigher,
    /// CopyBox is High (Admin) and target is Medium/Low — Windows blocks COM callback across MIC.
    SelfHigher,
}

/// Detects cross-integrity UIPI mismatch between CopyBox and `target_hwnd` in either direction.
pub fn check_window_uipi_mismatch(target_hwnd: HWND) -> UipiMismatch {
    if target_hwnd.0.is_null() {
        return UipiMismatch::None;
    }
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut target_pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(target_hwnd, Some(&mut target_pid));
    }
    if target_pid == 0 || target_pid == self_pid {
        return UipiMismatch::None;
    }
    let self_rid = get_current_process_integrity_rid();
    match get_process_integrity_rid(target_pid) {
        Ok(target_rid) => {
            if self_rid < SECURITY_MANDATORY_HIGH_RID && target_rid >= SECURITY_MANDATORY_HIGH_RID {
                UipiMismatch::TargetHigher
            } else if self_rid >= SECURITY_MANDATORY_HIGH_RID
                && target_rid < SECURITY_MANDATORY_HIGH_RID
            {
                UipiMismatch::SelfHigher
            } else {
                UipiMismatch::None
            }
        }
        Err(access_denied) => {
            if access_denied && self_rid < SECURITY_MANDATORY_HIGH_RID {
                UipiMismatch::TargetHigher
            } else {
                UipiMismatch::None
            }
        }
    }
}

/// Detects whether `target_hwnd` belongs to a process running at a strictly higher Windows integrity level
/// than CopyBox itself (in which case Windows UIPI blocks cross-process OLE Drag & Drop into it).
pub fn is_window_elevated_above_self(target_hwnd: HWND) -> bool {
    check_window_uipi_mismatch(target_hwnd) == UipiMismatch::TargetHigher
}

/// Launches a new elevated instance of CopyBox via the standard Windows UAC `runas` verb.
/// Uses `--wait-mutex` so the elevated instance cleanly takes over once this process exits.
pub fn restart_as_administrator(start_silent: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_str = exe.to_string_lossy();
    let args = if start_silent {
        "--wait-mutex --silent"
    } else {
        "--wait-mutex"
    };
    let w_exe: Vec<u16> = exe_str.encode_utf16().chain(Some(0)).collect();
    let w_args: Vec<u16> = args.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let res = ShellExecuteW(
            HWND::default(),
            w!("runas"),
            PCWSTR(w_exe.as_ptr()),
            PCWSTR(w_args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}
