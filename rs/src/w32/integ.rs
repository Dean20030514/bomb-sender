//! 完整性级别：SendInput 被 UIPI 挡下时不报错、返回值也正常，只能提前比对。

use super::ffi::*;

/// 从令牌里取完整性级别 RID（0x1000 低 / 0x2000 中 / 0x3000 高）。
/// SID 结构：Revision(1) SubAuthorityCount(1) IdentifierAuthority(6) SubAuthority[count](u32)
/// 最后一个 sub-authority 就是 RID。
fn token_integrity(handle: HANDLE) -> Option<u32> {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(handle, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut needed: u32 = 0;
        GetTokenInformation(token, TOKEN_INTEGRITY_LEVEL, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 {
            CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TOKEN_INTEGRITY_LEVEL,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        // TOKEN_MANDATORY_LABEL { SID_AND_ATTRIBUTES { PSID Sid; DWORD Attributes } }
        let sid = *(buf.as_ptr() as *const usize);
        if sid == 0 {
            return None;
        }
        let sid_bytes = std::slice::from_raw_parts(sid as *const u8, 8);
        let count = sid_bytes[1] as usize;
        if count == 0 {
            return None;
        }
        // 8 字节头之后是 count 个 u32
        let sub_ptr = (sid + 8) as *const u32;
        let subs = std::slice::from_raw_parts(sub_ptr, count);
        Some(subs[count - 1])
    }
}

pub fn integrity_level(pid: u32) -> Option<u32> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let level = token_integrity(handle);
        CloseHandle(handle);
        level
    }
}

pub fn self_integrity() -> Option<u32> {
    unsafe { token_integrity(GetCurrentProcess()) }
}
