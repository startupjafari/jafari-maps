//! Binary kernels of NAIF: "Double precision Array Files" with Chebyshev
//! polynomials. Only what DE440 and the lunar orientation need: little endian,
//! segments of type 2. Layout after the "Required Reading" on DAF, SPK and PCK.

use anyhow::{Context, Result, bail, ensure};

const RECORD: usize = 1024;

pub struct Kernel {
    words: Vec<f64>,
    segments: Vec<Segment>,
}

#[derive(Clone, Debug)]
pub struct Segment {
    pub from: f64,
    pub to: f64,
    /// SPK: target and centre. PCK: class of the frame and 0.
    pub id: (i32, i32),
    start: usize,
    init: f64,
    length: f64,
    size: usize,
    count: usize,
}

impl Kernel {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= RECORD, "kernel is too short");
        let spk = match &bytes[..8] {
            b"DAF/SPK " => true,
            b"DAF/PCK " => false,
            _ => bail!("not an SPK or a binary PCK"),
        };
        ensure!(&bytes[88..96] == b"LTL-IEEE", "only little endian kernels");
        let int = |at: usize| -> Result<i32> {
            let b = bytes.get(at..at + 4).context("kernel is cut")?;
            Ok(i32::from_le_bytes(b.try_into()?))
        };
        let (nd, ni) = (int(8)?, int(12)?);
        ensure!(
            (nd, ni) == (2, if spk { 6 } else { 5 }),
            "unknown summaries"
        );
        let words: Vec<f64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| f64::from_le_bytes(*b))
            .collect();

        let mut segments = Vec::new();
        let mut record = usize::try_from(int(76)?)?;
        // Records of summaries are a list; a loop in it is damage.
        for _ in 0..bytes.len() / RECORD {
            if record == 0 {
                break;
            }
            let at = (record - 1) * RECORD;
            let word = |i: usize| words.get(at / 8 + i).copied().context("kernel is cut");
            let count = word(2)?;
            ensure!((0.0..=25.0).contains(&count), "wrong count of segments");
            for s in 0..count as usize {
                let word_at = 3 + s * 5;
                let ints: Vec<i32> = (0..ni as usize)
                    .map(|i| int(at + (word_at + 2) * 8 + i * 4))
                    .collect::<Result<_>>()?;
                let (id, kind) = if spk {
                    ((ints[0], ints[1]), ints[3])
                } else {
                    ((ints[0], 0), ints[2])
                };
                ensure!(kind == 2, "segment of type {kind}, only 2 is supported");
                // The frame of reference: 1 is J2000 (ICRF).
                ensure!(ints[if spk { 2 } else { 1 }] == 1, "not in J2000");
                let [first, last] = [ints[ints.len() - 2], ints[ints.len() - 1]];
                ensure!(first >= 1 && last >= first + 4, "wrong segment");
                let (first, last) = (first as usize - 1, last as usize);
                ensure!(last <= words.len(), "kernel is cut");
                let tail = &words[last - 4..last];
                let (size, n) = (tail[2], tail[3]);
                ensure!(size >= 5.0 && n >= 1.0 && tail[1] > 0.0, "wrong segment");
                let (size, n) = (size as usize, n as usize);
                let whole = size.checked_mul(n).and_then(|w| w.checked_add(4));
                ensure!(
                    whole == Some(last - first) && (size - 2).is_multiple_of(3),
                    "wrong segment"
                );
                segments.push(Segment {
                    from: word(word_at)?,
                    to: word(word_at + 1)?,
                    id,
                    start: first,
                    init: tail[0],
                    length: tail[1],
                    size,
                    count: n,
                });
            }
            record = word(0)? as usize;
        }
        ensure!(!segments.is_empty(), "kernel without segments");
        Ok(Self { words, segments })
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Three values and their rates at a time in seconds TDB after J2000.
    pub fn at(&self, id: (i32, i32), et: f64) -> Result<([f64; 3], [f64; 3])> {
        let s = self
            .segments
            .iter()
            .rev()
            .find(|s| s.id == id && s.from <= et && et <= s.to)
            .with_context(|| format!("no data of {id:?} at {et}"))?;
        let index = (((et - s.init) / s.length).floor().max(0.0) as usize).min(s.count - 1);
        let r = &self.words[s.start + index * s.size..][..s.size];
        let (mid, radius) = (r[0], r[1]);
        let x = (et - mid) / radius;
        let n = (s.size - 2) / 3;
        let (mut value, mut rate) = ([0.0; 3], [0.0; 3]);
        for axis in 0..3 {
            let (v, d) = chebyshev(&r[2 + axis * n..][..n], x);
            value[axis] = v;
            rate[axis] = d / radius;
        }
        Ok((value, rate))
    }
}

/// Sum of a series and its derivative.
fn chebyshev(c: &[f64], x: f64) -> (f64, f64) {
    let (mut t0, mut t1) = (1.0, x);
    let (mut d0, mut d1) = (0.0, 1.0);
    let (mut value, mut rate) = (0.0, 0.0);
    for (i, k) in c.iter().enumerate() {
        value += k * t0;
        rate += k * d0;
        let (t, d) = if i == 0 {
            (2.0 * x * x - 1.0, 4.0 * x)
        } else {
            (2.0 * x * t1 - t0, 2.0 * t1 + 2.0 * x * d1 - d0)
        };
        (t0, d0) = (t1, d1);
        (t1, d1) = (t, d);
    }
    (value, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_and_its_rate() {
        // 1 + 2x + 3(2x²−1) + 4(4x³−3x)
        let (v, d) = chebyshev(&[1.0, 2.0, 3.0, 4.0], 0.3);
        let x: f64 = 0.3;
        let want = 1.0 + 2.0 * x + 3.0 * (2.0 * x * x - 1.0) + 4.0 * (4.0 * x.powi(3) - 3.0 * x);
        assert!((v - want).abs() < 1e-12);
        assert!((d - (2.0 + 12.0 * x + 48.0 * x * x - 12.0)).abs() < 1e-12);
    }

    #[test]
    fn damage_is_an_error() {
        assert!(Kernel::read(b"DAF/SPK ").is_err());
        assert!(Kernel::read(&[0; 4096]).is_err());
        let mut b = vec![0u8; 4096];
        b[..8].copy_from_slice(b"DAF/SPK ");
        b[88..96].copy_from_slice(b"LTL-IEEE");
        assert!(Kernel::read(&b).is_err());
        b[8] = 2;
        b[12] = 6;
        assert!(Kernel::read(&b).is_err());
        // A summary that points behind the end.
        b[76] = 2;
        b[1024 + 16..1024 + 24].copy_from_slice(&1f64.to_le_bytes());
        for (i, v) in [10i32, 0, 1, 2, 1, 1_000_000].iter().enumerate() {
            b[1024 + 40 + i * 4..][..4].copy_from_slice(&v.to_le_bytes());
        }
        assert!(Kernel::read(&b).is_err());
        // A list that leads to itself ends.
        b[1024..1032].copy_from_slice(&2f64.to_le_bytes());
        b[1024 + 16..1024 + 24].copy_from_slice(&0f64.to_le_bytes());
        assert!(Kernel::read(&b).is_err());
    }
}
