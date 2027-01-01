//! Small Win32 helpers: security descriptors and registry reads.

use std::path::Path;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WIN32_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
    SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    GetSecurityDescriptorDacl, GetTokenInformation, TokenUser, ACL, DACL_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyValueW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, KEY_READ, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

/// A security descriptor built from SDDL, freed on drop.
pub struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    pub fn from_sddl(sddl: &str) -> windows::core::Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
        }
        Ok(Self(descriptor))
    }

    pub fn as_ptr(&self) -> *mut core::ffi::c_void {
        self.0 .0
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0 .0))) };
    }
}

/// Locks a folder down to the current user, Administrators and SYSTEM, replacing inherited access.
pub fn restrict_directory_to_current_user(dir: &Path) -> windows::core::Result<()> {
    let user = current_user_sid()?;
    let sd = SecurityDescriptor::from_sddl(&format!(
        "D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)"
    ))?;
    unsafe {
        let mut present = false.into();
        let mut defaulted = false.into();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        GetSecurityDescriptorDacl(sd.0, &mut present, &mut dacl, &mut defaulted)?;
        let status: WIN32_ERROR = SetNamedSecurityInfoW(
            &HSTRING::from(dir.as_os_str()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl),
            None,
        );
        status.ok()
    }
}

fn current_user_sid() -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // u64s rather than bytes: TOKEN_USER must be pointer-aligned.
        let mut buffer = [0u64; 32];
        let mut length = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string().map_err(|_| Error::empty());
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

pub fn registry_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    unsafe {
        let mut bytes = 0u32;
        RegGetValueW(root, &key, &name, flags, None, None, Some(&mut bytes)).ok().ok()?;
        let mut buffer = vec![0u16; bytes as usize / 2 + 1];
        bytes = (buffer.len() * 2) as u32;
        RegGetValueW(root, &key, &name, flags, None, Some(buffer.as_mut_ptr().cast()), Some(&mut bytes))
            .ok()
            .ok()?;
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..end]))
    }
}

pub fn registry_dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut bytes = 4u32;
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    Some(value)
}

/// The start of a short binary value.
pub fn registry_bytes(root: HKEY, key: &str, name: &str) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 64];
    let mut bytes = buffer.len() as u32;
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe { RegGetValueW(root, &key, &name, RRF_RT_REG_BINARY, None, Some(buffer.as_mut_ptr().cast()), Some(&mut bytes)) }.ok().ok()?;
    buffer.truncate(bytes as usize);
    Some(buffer)
}

/// Writes text under HKEY_CURRENT_USER.
pub fn set_user_string(key: &str, name: &str, value: &str) -> windows::core::Result<()> {
    let text = wide(value);
    let size = (text.len() * 2) as u32;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), REG_SZ.0, Some(text.as_ptr().cast()), size) }.ok()
}

/// Removes a value under HKEY_CURRENT_USER, if it is there.
pub fn remove_user_value(key: &str, name: &str) {
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
}

pub fn registry_subkeys(root: HKEY, key: &str) -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let mut handle = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut handle).is_err() {
            return names;
        }
        for index in 0.. {
            let mut buffer = [0u16; 256]; // the registry caps key names at 255 characters
            let mut length = buffer.len() as u32;
            let status = RegEnumKeyExW(
                handle,
                index,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            );
            if status.is_err() {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        let _ = RegCloseKey(handle);
    }
    names
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Convenience for passing an optional HSTRING where Win32 takes a nullable string.
pub fn pcwstr_or_null(text: Option<&HSTRING>) -> PCWSTR {
    text.map_or(PCWSTR::null(), |t| PCWSTR(t.as_ptr()))
}
