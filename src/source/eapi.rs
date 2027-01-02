//! 网易云 EAPI 请求加密（登录二维码通道）。
//!
//! EAPI 是网易云客户端/新版 API 使用的加密方式：AES-128-ECB，固定密钥
//! `e82ckenh8dichen8`，PKCS#7 填充，输出大写十六进制。
//!
//! 明文结构：
//! ```text
//! message = "nobody" + uri + "use" + json + "md5forencrypt"
//! digest  = md5(message)
//! data    = uri + "-36cd479b6b5-" + json + "-36cd479b6b5-" + digest
//! params  = AES-128-ECB(data, key)
//! ```
//!
//! 该格式与 NeteaseCloudMusicApi Enhanced 的 `util/crypto.js::eapi` 一致。

use aes::{
    Aes128,
    cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray},
};
use md5::{Digest, Md5};

pub const EAPI_KEY: &[u8; 16] = b"e82ckenh8dichen8";
pub const EAPI_SEPARATOR: &str = "-36cd479b6b5-";

/// 小写十六进制。
pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// 大写十六进制。
pub fn hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02X}"));
    }
    out
}

/// AES-128-ECB + PKCS#7 填充，返回大写十六进制字符串。
pub fn aes_ecb_pkcs7_hex(input: &[u8]) -> String {
    let cipher = Aes128::new(GenericArray::from_slice(EAPI_KEY));

    let mut padded = input.to_vec();
    let padding = 16 - (padded.len() % 16);
    padded.extend(std::iter::repeat_n(padding as u8, padding));

    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.as_chunks::<16>().0 {
        let mut block = GenericArray::clone_from_slice(chunk);
        cipher.encrypt_block(&mut block);
        out.extend_from_slice(&block);
    }
    hex_upper(&out)
}

/// 计算 EAPI 的 `params` 字段。
pub fn eapi_params(uri: &str, json: &str) -> String {
    let message = format!("nobody{uri}use{json}md5forencrypt");
    let digest = hex_lower(&Md5::digest(message.as_bytes()));
    let data = format!("{uri}{EAPI_SEPARATOR}{json}{EAPI_SEPARATOR}{digest}");
    aes_ecb_pkcs7_hex(data.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_helpers() {
        assert_eq!(hex_lower(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(hex_upper(&[0x00, 0x0f, 0xa5, 0xff]), "000FA5FF");
    }

    #[test]
    fn aes_ecb_pkcs7_matches_openssl_reference() {
        // 参考命令：
        // printf '1234567890abcdef' | openssl enc -aes-128-ecb \
        //   -K "$(printf 'e82ckenh8dichen8' | xxd -p)" -nosalt | xxd -p
        // 16 字节输入 + PKCS#7 再补 16 字节，因此输出 32 字节（64 个十六进制字符）。
        let out = aes_ecb_pkcs7_hex(b"1234567890abcdef");
        assert_eq!(
            out,
            "6B5B9DBC92B59028E04A705D2C53961B6AA3B102FBE7296AB0DB9EA5C46AD12B"
        );
        assert_eq!(out.len(), 64);
        assert_eq!(out, aes_ecb_pkcs7_hex(b"1234567890abcdef"));
        assert_ne!(out, aes_ecb_pkcs7_hex(b"1234567890abcde"));
    }

    #[test]
    fn eapi_params_is_uppercase_hex_and_deterministic() {
        let json = r#"{"type":3,"e_r":false}"#;
        let params = eapi_params("/api/login/qrcode/unikey", json);
        assert!(!params.is_empty());
        assert!(params.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(params.chars().all(|c| !c.is_ascii_lowercase()));
        assert_eq!(params, eapi_params("/api/login/qrcode/unikey", json));
        assert_ne!(params, eapi_params("/api/login/qrcode/client/login", json));
    }

    #[test]
    fn pkcs7_padding_adds_full_block_for_aligned_input() {
        // 16 字节输入 → 填充 16 字节 → 两个分组 → 64 个十六进制字符。
        let out = aes_ecb_pkcs7_hex(b"1234567890abcdef");
        assert_eq!(out.len(), 64);
        // 15 字节输入 → 填充 1 字节 → 一个分组 → 32 个十六进制字符。
        let out = aes_ecb_pkcs7_hex(b"1234567890abcde");
        assert_eq!(out.len(), 32);
    }
}
