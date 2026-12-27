use hmac::{Hmac, Mac};
use rand::RngCore;
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

const PERIOD: u64 = 30;
const DIGITS: usize = 6;

pub fn base32_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        buffer = (buffer << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 31) as usize;
            out.push(ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 31) as usize;
        out.push(ALPHABET[idx] as char);
    }
    out
}

pub fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for c in s.chars() {
        if c == '=' || c == ' ' || c == '-' {
            continue;
        }
        let val: u32 = match c.to_ascii_uppercase() {
            'A'..='Z' => c as u32 - 'A' as u32,
            '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn hotp(secret: &[u8], counter: u64) -> String {
    let mut mac = HmacSha1::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(&counter.to_be_bytes());
    let result = mac.finalize().into_bytes();
    let offset = (result[19] & 0x0f) as usize;
    let code = ((result[offset] as u32 & 0x7f) << 24)
        | ((result[offset + 1] as u32 & 0xff) << 16)
        | ((result[offset + 2] as u32 & 0xff) << 8)
        | (result[offset + 3] as u32 & 0xff);
    let modulus = 10u32.pow(DIGITS as u32);
    format!("{:0>width$}", code % modulus, width = DIGITS)
}

pub fn totp_at(secret: &[u8], unix_seconds: u64) -> String {
    hotp(secret, unix_seconds / PERIOD)
}

/// Membuat rahasia baru (160-bit) terenkode Base32.
pub fn generate_secret() -> String {
    let mut buf = [0u8; 20];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    base32_encode(&buf)
}

/// Verifikasi kode 6 digit pada jendela ±1 periode.
/// Mengembalikan nomor langkah yang cocok bila > last_step (anti-replay).
pub fn verify(secret_b32: &str, code: &str, now_unix: u64, last_step: i64) -> Option<i64> {
    let secret = base32_decode(secret_b32)?;
    let code = code.trim().replace(' ', "");
    if code.len() != DIGITS || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let current = (now_unix / PERIOD) as i64;
    for step in [current - 1, current, current + 1] {
        if step < 0 || step <= last_step {
            continue;
        }
        if hotp(&secret, step as u64) == code {
            return Some(step);
        }
    }
    None
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn otpauth_url(issuer: &str, account: &str, secret_b32: &str) -> String {
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}&algorithm=SHA1&digits=6&period=30",
        url_encode_component(issuer),
        url_encode_component(account),
        secret_b32,
        url_encode_component(issuer)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4226_hotpot_vectors() {
        // RFC 4226 Appendix D: secret ASCII "12345678901234567890"
        let secret = b"12345678901234567890";
        let expected = [
            "755224", "287082", "359152", "969429", "338314",
            "254676", "287922", "162583", "399871", "520489",
        ];
        for (counter, exp) in expected.iter().enumerate() {
            assert_eq!(hotp(secret, counter as u64), *exp, "counter {}", counter);
        }
    }

    #[test]
    fn base32_roundtrip_and_totp() {
        let decoded = base32_decode("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").expect("decode");
        assert_eq!(decoded, b"12345678901234567890".to_vec());
        assert_eq!(base32_encode(&decoded), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        // T=59 detik -> counter 1 -> 287082 (RFC 6238, 6 digit terakhir dari 94287082)
        assert_eq!(totp_at(&decoded, 59), "287082");
        // verify menerima kode sekarang, menolak replay langkah yang sama
        let step = verify("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "287082", 59, -1).expect("verify");
        assert_eq!(step, 1);
        assert!(verify("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "287082", 59, 1).is_none());
    }
}
