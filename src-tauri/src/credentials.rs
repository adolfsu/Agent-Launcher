use base64::{engine::general_purpose::STANDARD, Engine};
use std::{io, ptr};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

pub(crate) fn transform(bytes: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_owned();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

pub(crate) fn protect(secret: &str) -> Result<String, String> {
    transform(secret.as_bytes(), true)
        .map(|v| STANDARD.encode(v))
        .map_err(|e| format!("无法使用 Windows 账户保护密钥：{e}"))
}

pub(crate) fn unprotect(secret: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(secret).map_err(|_| "密钥数据无效")?;
    String::from_utf8(
        transform(&bytes, false).map_err(|e| format!("当前 Windows 账户无法读取密钥：{e}"))?,
    )
    .map_err(|_| "密钥编码无效".into())
}
