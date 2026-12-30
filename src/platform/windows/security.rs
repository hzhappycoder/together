//! Private credentials and requests must not inherit access from a shared parent.
use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        SetFileSecurityW,
    },
};

pub(crate) struct OwnerOnly(PSECURITY_DESCRIPTOR);

impl OwnerOnly {
    pub fn new(directory: bool) -> io::Result<Self> {
        let mut descriptor = ptr::null_mut();
        // OWNER RIGHTS, inherited by child files and directories for scratch space.
        let sddl = if directory {
            windows_sys::w!("D:P(A;OICI;FA;;;OW)")
        } else {
            windows_sys::w!("D:P(A;;GA;;;OW)")
        };
        // SAFETY: constant NUL-terminated input, Windows allocates the output.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(descriptor))
    }

    pub fn as_ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        // SAFETY: ownership of the converted descriptor is exclusive.
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub(crate) fn restrict(path: &Path) -> io::Result<()> {
    let descriptor = OwnerOnly::new(true)?;
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path names a newly created directory and both buffers live through the call.
    if unsafe {
        SetFileSecurityW(
            wide.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor.as_ptr(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
