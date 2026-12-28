//! The second factor: time-based one-time codes (RFC 6238 over HOTP,
//! RFC 4226) as every authenticator application computes them — SHA-1, six
//! digits, 30 seconds — and recovery codes for a lost phone.

use crate::crypto::random;
use ring::hmac;
use zeroize::Zeroizing;

pub const STEP: i64 = 30;
/// RFC 4226 recommends 160 bits.
pub const SECRET: usize = 20;
/// Steps accepted before and after the present one, for clocks that differ.
const DRIFT: i64 = 1;
pub const RECOVERY_CODES: usize = 10;
/// Characters of a recovery code: 80 bits, so that a stolen database does not
/// give the codes away even to somebody who has the encryption key.
const RECOVERY: usize = 16;

/// Base32 of RFC 4648 without padding.
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(5) * 8);
    let (mut acc, mut bits) = (0u32, 0);
    for b in data {
        acc = (acc << 8 | u32::from(*b)) & 0xfff;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[(acc >> bits & 31) as usize].into());
        }
    }
    if bits > 0 {
        out.push(ALPHABET[(acc << (5 - bits) & 31) as usize].into());
    }
    out
}

/// HOTP with `digits` decimal digits.
fn hotp(secret: &[u8], counter: u64, digits: u32) -> u32 {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &counter.to_be_bytes());
    let tag = tag.as_ref();
    let at = usize::from(tag[tag.len() - 1] & 15);
    let word = u32::from_be_bytes([tag[at], tag[at + 1], tag[at + 2], tag[at + 3]]);
    (word & 0x7fff_ffff) % 10u32.pow(digits)
}

/// What somebody typed as a second factor.
#[derive(Clone)]
pub enum Code {
    Time(u32),
    /// Upper case, without separators.
    Recovery(Zeroizing<String>),
}

impl Code {
    /// People copy codes with spaces and dashes.
    pub fn parse(s: &str) -> Option<Self> {
        let s: Zeroizing<String> = Zeroizing::new(
            s.chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .take(RECOVERY + 1)
                .collect(),
        );
        if s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()) {
            return s.parse().ok().map(Self::Time);
        }
        let s = Zeroizing::new(s.to_ascii_uppercase());
        let ok = s.len() == RECOVERY && s.bytes().all(|b| ALPHABET.contains(&b));
        ok.then_some(Self::Recovery(s))
    }
}

/// The step a code belongs to. Steps up to `used` are refused: a code works
/// once, even for somebody who looked over the shoulder.
pub fn check(secret: &[u8], code: u32, now: i64, used: i64) -> Option<i64> {
    let current = now.div_euclid(STEP);
    let mut found = None;
    // All steps are computed, so the time does not tell which one fits.
    for step in current - DRIFT..=current + DRIFT {
        let fits = u64::try_from(step).is_ok_and(|s| hotp(secret, s, 6) == code);
        if fits && step > used {
            found = found.or(Some(step));
        }
    }
    found
}

pub fn new_secret() -> Zeroizing<[u8; SECRET]> {
    Zeroizing::new(random())
}

/// Printed with dashes: `ABCD-EFGH-IJKL-MNOP`.
pub fn new_recovery_code() -> String {
    let raw = base32(&random::<{ RECOVERY * 5 / 8 }>());
    let (mut out, mut n) = (String::new(), 0);
    for c in raw.chars() {
        if n > 0 && n % 4 == 0 {
            out.push('-');
        }
        out.push(c);
        n += 1;
    }
    out
}

/// What the applications read from a QR code.
pub fn uri(login: &str, secret: &[u8]) -> String {
    let login: String = login
        .bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    format!(
        "otpauth://totp/Jafari%20Maps:{login}?secret={}&issuer=Jafari%20Maps&algorithm=SHA1&digits=6&period={STEP}",
        base32(secret)
    )
}

/// The code of a moment, for tests that play the authenticator.
#[cfg(test)]
pub fn code_at(secret: &[u8], now: i64) -> String {
    format!("{:06}", hotp(secret, (now / STEP) as u64, 6))
}

#[cfg(test)]
pub fn unbase32(s: &str) -> Vec<u8> {
    let (mut acc, mut bits, mut out) = (0u64, 0, Vec::new());
    for c in s.bytes() {
        let v = ALPHABET.iter().position(|a| *a == c).unwrap();
        acc = acc << 5 | v as u64;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B, and RFC 4226, appendix D (SHA-1).
    #[test]
    fn vectors_of_the_standards() {
        let secret = b"12345678901234567890";
        for (time, want) in [
            (59u64, 94_287_082),
            (1_111_111_109, 7_081_804),
            (1_111_111_111, 14_050_471),
            (1_234_567_890, 89_005_924),
            (2_000_000_000, 69_279_037),
            (20_000_000_000, 65_353_130),
        ] {
            assert_eq!(hotp(secret, time / 30, 8), want, "{time}");
        }
        let hotp6 = [
            755_224, 287_082, 359_152, 969_429, 338_314, 254_676, 287_922, 162_583, 399_871,
            520_489,
        ];
        for (n, want) in hotp6.into_iter().enumerate() {
            assert_eq!(hotp(secret, n as u64, 6), want);
        }
        // RFC 4648, section 10.
        for (raw, want) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(raw.as_bytes()), want);
            assert_eq!(unbase32(want), raw.as_bytes());
        }
    }

    #[test]
    fn a_code_works_once_and_only_near_its_time() {
        let secret = b"12345678901234567890";
        let code = |t| code_at(secret, t).parse().unwrap();
        let now = 1_111_111_111;
        let step = now / STEP;
        for (t, want) in [
            (-60, None),
            (-30, Some(-1)),
            (0, Some(0)),
            (30, Some(1)),
            (60, None),
        ] {
            let got = check(secret, code(now + t), now, 0);
            assert_eq!(got, want.map(|d| step + d), "{t}");
        }
        assert_eq!(check(secret, code(now), now, step), None, "used");
        assert_eq!(check(secret, code(now - 30), now, step), None, "older");
        assert_eq!(check(secret, code(now + 30), now, step), Some(step + 1));
        assert_eq!(
            check(secret, code(0), 0, -1),
            Some(0),
            "no step before 1970"
        );
    }

    #[test]
    fn codes_as_people_type_them() {
        assert!(matches!(
            Code::parse(" 123 456 "),
            Some(Code::Time(123_456))
        ));
        let c = new_recovery_code();
        assert_eq!((c.len(), c.matches('-').count()), (19, 3));
        let Some(Code::Recovery(a)) = Code::parse(&c.to_lowercase()) else {
            panic!()
        };
        assert_eq!(a.as_str(), c.replace('-', ""));
        for bad in [
            "",
            "12345",
            "1234567",
            "abcdef",
            "ABCD-EFGH-IJKL-MNO1",
            "١٢٣٤٥٦",
        ] {
            assert!(Code::parse(bad).is_none(), "{bad}");
        }
        let u = uri("a+b@corp.kz", b"foobar");
        assert!(u.starts_with("otpauth://totp/Jafari%20Maps:a%2Bb%40corp.kz?secret=MZXW6YTBOI&"));
    }
}
