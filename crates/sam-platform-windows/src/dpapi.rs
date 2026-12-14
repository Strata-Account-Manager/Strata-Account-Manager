//! Windows DPAPI secret protection (`CurrentUser` scope) and legacy 56-byte entropy decoder.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Scope unsafe_code lint strictly to isolated Win32 DPAPI FFI submodule.
//! - 1.0.0 (2026-12-13): Initial WindowsDpapiProtector with consistent CurrentUser scope and legacy RAM v3 compatibility.

use sam_core::error::{SamError, SamResult};

/// Exact 56-byte shared entropy used by legacy `AccountData.json` DPAPI files.
pub const LEGACY_RAM_DPAPI_ENTROPY: &[u8; 56] =
    b"ROBLOX ACCOUNT MANAGER | :) | BROUGHT TO YOU BUY ic3w0lf";

/// Native Windows DPAPI wrapper using consistent `CurrentUser` scope.
pub struct WindowsDpapiProtector;

impl WindowsDpapiProtector {
    /// Encrypts `plaintext` under the current Windows user profile (`CurrentUser` scope).
    pub fn protect_current_user(plaintext: &[u8], entropy: Option<&[u8]>) -> SamResult<Vec<u8>> {
        #[cfg(windows)]
        {
            win_dpapi::protect(plaintext, entropy)
        }
        #[cfg(not(windows))]
        {
            let _ = (plaintext, entropy);
            Err(SamError::platform_unsupported(
                "Windows DPAPI is only available on Windows",
            ))
        }
    }

    /// Decrypts `ciphertext` previously encrypted via DPAPI.
    pub fn unprotect(ciphertext: &[u8], entropy: Option<&[u8]>) -> SamResult<Vec<u8>> {
        #[cfg(windows)]
        {
            win_dpapi::unprotect(ciphertext, entropy)
        }
        #[cfg(not(windows))]
        {
            let _ = (ciphertext, entropy);
            Err(SamError::platform_unsupported(
                "Windows DPAPI is only available on Windows",
            ))
        }
    }

    /// Decrypts a legacy `RAM v3` DPAPI blob using the exact 56-byte legacy entropy.
    pub fn unprotect_legacy_ram_blob(ciphertext: &[u8]) -> SamResult<Vec<u8>> {
        Self::unprotect(ciphertext, Some(LEGACY_RAM_DPAPI_ENTROPY))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_dpapi {
    use super::*;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    struct LocalAllocBlob(CRYPT_INTEGER_BLOB);

    impl Drop for LocalAllocBlob {
        fn drop(&mut self) {
            if !self.0.pbData.is_null() {
                // Scrub sensitive plaintext/ciphertext bytes before releasing OS heap memory.
                // SAFETY: `pbData` points to `cbData` writable bytes allocated by DPAPI `LocalAlloc`.
                unsafe {
                    core::ptr::write_bytes(self.0.pbData, 0, self.0.cbData as usize);
                    LocalFree(self.0.pbData.cast());
                }
            }
        }
    }

    pub fn protect(plaintext: &[u8], entropy: Option<&[u8]>) -> SamResult<Vec<u8>> {
        let mut in_copy = plaintext.to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_copy.len() as u32,
            pbData: in_copy.as_mut_ptr(),
        };
        let mut ent_copy = entropy.map(|e| e.to_vec());
        let ent_blob = ent_copy.as_mut().map(|v| CRYPT_INTEGER_BLOB {
            cbData: v.len() as u32,
            pbData: v.as_mut_ptr(),
        });
        let ent_ptr = ent_blob
            .as_ref()
            .map_or(core::ptr::null(), |b| core::ptr::from_ref(b));

        let mut out = LocalAllocBlob(CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: core::ptr::null_mut(),
        });

        // SAFETY: Input blobs reference valid Rust buffers for the duration of `CryptProtectData`.
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                core::ptr::null(),
                ent_ptr,
                core::ptr::null_mut(),
                core::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        };
        // Zero temporary plaintext copy.
        in_copy.fill(0);

        if ok == 0 || out.0.pbData.is_null() {
            return Err(SamError::crypto(
                "Windows DPAPI CryptProtectData failed for CurrentUser scope",
            ));
        }
        // SAFETY: DPAPI returned a valid buffer of `out.0.cbData` bytes.
        let slice = unsafe { core::slice::from_raw_parts(out.0.pbData, out.0.cbData as usize) };
        Ok(slice.to_vec())
    }

    pub fn unprotect(ciphertext: &[u8], entropy: Option<&[u8]>) -> SamResult<Vec<u8>> {
        let mut in_copy = ciphertext.to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_copy.len() as u32,
            pbData: in_copy.as_mut_ptr(),
        };
        let mut ent_copy = entropy.map(|e| e.to_vec());
        let ent_blob = ent_copy.as_mut().map(|v| CRYPT_INTEGER_BLOB {
            cbData: v.len() as u32,
            pbData: v.as_mut_ptr(),
        });
        let ent_ptr = ent_blob
            .as_ref()
            .map_or(core::ptr::null(), |b| core::ptr::from_ref(b));

        let mut out = LocalAllocBlob(CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: core::ptr::null_mut(),
        });

        // SAFETY: `in_blob` and optional `ent_ptr` point to valid buffers for `CryptUnprotectData`.
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                core::ptr::null_mut(),
                ent_ptr,
                core::ptr::null_mut(),
                core::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        };
        if ok == 0 || out.0.pbData.is_null() {
            return Err(SamError::crypto(
                "Windows DPAPI CryptUnprotectData failed (wrong user profile or entropy)",
            ));
        }
        // SAFETY: DPAPI returned a valid plaintext buffer of `out.0.cbData` bytes.
        let slice = unsafe { core::slice::from_raw_parts(out.0.pbData, out.0.cbData as usize) };
        Ok(slice.to_vec())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn round_trips_current_user_and_legacy_56_byte_entropy()
    -> Result<(), Box<dyn std::error::Error>> {
        let secret = b"strata-dek-32-bytes-roundtrip-ok";
        let protected = WindowsDpapiProtector::protect_current_user(secret, None)?;
        assert_ne!(protected.as_slice(), secret);
        let recovered = WindowsDpapiProtector::unprotect(&protected, None)?;
        assert_eq!(recovered.as_slice(), secret);

        // Verify legacy 56-byte shared entropy round-trip.
        let legacy_blob = WindowsDpapiProtector::protect_current_user(
            b"[{\"Username\":\"legacy\"}]",
            Some(LEGACY_RAM_DPAPI_ENTROPY),
        )?;
        let legacy_plain = WindowsDpapiProtector::unprotect_legacy_ram_blob(&legacy_blob)?;
        assert_eq!(legacy_plain, b"[{\"Username\":\"legacy\"}]");
        assert!(WindowsDpapiProtector::unprotect(&legacy_blob, None).is_err());
        Ok(())
    }
}
