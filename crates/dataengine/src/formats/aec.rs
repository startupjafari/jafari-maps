//! Decoder of CCSDS 121.0-B lossless compression ("AEC"), as GRIB2 uses it.
//! Written from the recommendation: <https://public.ccsds.org/Pubs/121x0b3.pdf>.

use super::grib::GribError;

/// How the samples were compressed.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Bits of a sample, 1 to 32.
    pub bits: u32,
    /// Samples of a block: 8, 16, 32 or 64.
    pub block: usize,
    /// Blocks between two reference samples.
    pub interval: usize,
    /// Samples are differences from a prediction.
    pub predicted: bool,
    /// Every interval starts at a whole byte.
    pub aligned: bool,
}

struct Bits<'a> {
    data: &'a [u8],
    /// Of the next bit.
    at: usize,
}

impl Bits<'_> {
    fn get(&mut self, n: u32) -> Result<u32, GribError> {
        let end = self.at + n as usize;
        if end > self.data.len() * 8 {
            return Err(GribError::Short);
        }
        let mut v = 0u64;
        for b in &self.data[self.at / 8..end.div_ceil(8)] {
            v = v << 8 | u64::from(*b);
        }
        v >>= end.div_ceil(8) * 8 - end;
        self.at = end;
        Ok((v & ((1u64 << n) - 1)) as u32)
    }

    /// Zeros before the next one.
    fn unary(&mut self) -> Result<u32, GribError> {
        let mut n = 0u32;
        loop {
            let b = *self.data.get(self.at / 8).ok_or(GribError::Short)?;
            let skip = (self.at % 8) as u32;
            let zeros = (b << skip).leading_zeros().min(8 - skip);
            n = n.checked_add(zeros).ok_or(GribError::Damaged)?;
            self.at += zeros as usize;
            if zeros < 8 - skip {
                self.at += 1;
                return Ok(n);
            }
        }
    }
}

/// The first `count` samples. `Short`: the data ends before them, which is no
/// damage if only its beginning is here.
pub fn decode(data: &[u8], p: &Params, count: usize) -> Result<Vec<u32>, GribError> {
    if !(1..=32).contains(&p.bits)
        || ![8, 16, 32, 64].contains(&p.block)
        || !(1..=4096).contains(&p.interval)
    {
        return Err(GribError::Unsupported("parameters of CCSDS packing"));
    }
    let max = u32::MAX >> (32 - p.bits);
    let id_bits = match p.bits {
        0..=8 => 3,
        9..=16 => 4,
        _ => 5,
    };
    let raw = (1u32 << id_bits) - 1;
    let whole = p.block * p.interval;
    let mut bits = Bits { data, at: 0 };
    let mut out: Vec<u32> = Vec::new();
    let mut interval: Vec<u32> = Vec::with_capacity(whole);
    while out.len() < count {
        if p.aligned {
            bits.at = bits.at.next_multiple_of(8);
        }
        interval.clear();
        // The last interval may be cut after any block.
        let wanted = (count - out.len()).min(whole);
        while interval.len() < wanted {
            // The first sample of an interval stands as it is.
            let first = p.predicted && interval.is_empty();
            let end = interval.len() + p.block;
            let id = bits.get(id_bits)?;
            if id == 0 {
                let pairs = bits.get(1)? == 1;
                if first {
                    let r = bits.get(p.bits)?;
                    interval.push(r);
                }
                if pairs {
                    second_extension(&mut bits, &mut interval, end)?;
                } else {
                    let n = bits.unary()? as usize + 1;
                    let done = (end - p.block) / p.block;
                    let blocks = match n {
                        // To the end of the segment of 64 blocks.
                        5 => (p.interval - done).min(64 - done % 64),
                        6.. => n - 1,
                        n => n,
                    };
                    if done + blocks > p.interval {
                        return Err(GribError::Damaged);
                    }
                    interval.resize((done + blocks) * p.block, 0);
                }
            } else if id == raw {
                while interval.len() < end {
                    let v = bits.get(p.bits)?;
                    interval.push(v);
                }
            } else {
                let k = id - 1;
                if first {
                    let r = bits.get(p.bits)?;
                    interval.push(r);
                }
                let from = interval.len();
                while interval.len() < end {
                    let high = bits.unary()?;
                    if u64::from(high) << k > u64::from(max) {
                        return Err(GribError::Damaged);
                    }
                    interval.push(high << k);
                }
                if k > 0 {
                    for v in &mut interval[from..] {
                        *v |= bits.get(k)?;
                    }
                }
            }
        }
        if p.predicted {
            restore(&mut interval, max);
        }
        out.extend(&interval[..wanted]);
    }
    Ok(out)
}

/// Two samples in one code: `m = (a + b)(a + b + 1) / 2 + b`.
fn second_extension(bits: &mut Bits<'_>, out: &mut Vec<u32>, end: usize) -> Result<(), GribError> {
    while out.len() < end {
        let m = bits.unary()?;
        // An encoder takes another way long before that.
        if m > 1 << 16 {
            return Err(GribError::Damaged);
        }
        let sum = ((8 * m + 1).isqrt() - 1) / 2;
        let b = m - sum * (sum + 1) / 2;
        // Beside a reference sample the first of the pair is not used.
        if out.len().is_multiple_of(2) {
            out.push(sum - b);
        }
        out.push(b);
    }
    Ok(())
}

/// Differences to samples between 0 and `max`.
fn restore(v: &mut [u32], max: u32) {
    let Some((first, rest)) = v.split_first_mut() else {
        return;
    };
    let mut last = *first;
    for d in rest {
        let room = last.min(max - last);
        last = if d.div_ceil(2) > room {
            // Only one direction is possible.
            if last > max / 2 {
                max.wrapping_sub(*d)
            } else {
                *d
            }
        } else if *d % 2 == 0 {
            last + *d / 2
        } else {
            last - d.div_ceil(2)
        }
        .min(max);
        *d = last;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Params = Params {
        bits: 8,
        block: 8,
        interval: 128,
        predicted: false,
        aligned: false,
    };

    /// Bits by hand, as the recommendation writes them.
    fn bits(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        let byte = |c: &[u8]| {
            let t = String::from_utf8(c.to_vec()).unwrap();
            u8::from_str_radix(&format!("{t:0<8}"), 2).unwrap()
        };
        s.as_bytes().chunks(8).map(byte).collect()
    }

    #[test]
    fn every_way_to_write_a_block() {
        // Split by 1: the high parts in unary, then the low bits.
        let split = bits("010 1 01 001 1 1 1 1 1 1 0 1 0 0 0 0 1");
        assert_eq!(decode(&split, &P, 8).unwrap(), [1, 2, 5, 0, 0, 0, 0, 1]);
        // Zeros: a second block after two empty ones.
        let zero = bits(
            "000 0 01 111 00000001 00000010 00000011 00000100 00000101 00000110 00000111 11111111",
        );
        let v = decode(&zero, &P, 24).unwrap();
        assert_eq!(v[..16], [0; 16]);
        assert_eq!(v[16..], [1, 2, 3, 4, 5, 6, 7, 255]);
        // To the end of the segment of 64 blocks.
        let segment = bits(
            "000 0 00001 111 00000001 00000001 00000001 00000001 00000001 00000001 00000001 00000001",
        );
        let v = decode(&segment, &P, 65 * 8).unwrap();
        assert!(v[..512].iter().all(|v| *v == 0) && v[512..] == [1; 8]);
        // Pairs: (0,0) (1,0) (0,1) (2,0).
        let pairs = bits("000 1 1 01 001 0001");
        assert_eq!(decode(&pairs, &P, 8).unwrap(), [0, 0, 1, 0, 0, 1, 2, 0]);
    }

    #[test]
    fn differences_stay_in_the_range() {
        let p = Params {
            predicted: true,
            ..P
        };
        // 254, then +1, -1 and 3: more than up is possible, so down from 255.
        let d = bits("111 11111110 00000010 00000001 00000011 00000000 00000000 00000000 00000000");
        assert_eq!(decode(&d, &p, 5).unwrap(), [254, 255, 254, 252, 252]);
    }

    #[test]
    fn strange_data_ends() {
        for p in [
            P,
            Params {
                bits: 32,
                block: 64,
                interval: 4096,
                predicted: true,
                aligned: true,
            },
        ] {
            let mut x = 1u32;
            for n in 0..300 {
                let data: Vec<u8> = (0..n)
                    .map(|_| {
                        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (x >> 24) as u8
                    })
                    .collect();
                let _ = decode(&data, &p, 1000);
            }
            assert_eq!(decode(&[0; 100], &p, 8), Err(GribError::Short));
            assert!(decode(&[], &Params { block: 7, ..p }, 8).is_err());
            assert!(decode(&[], &Params { bits: 0, ..p }, 8).is_err());
        }
    }
}
