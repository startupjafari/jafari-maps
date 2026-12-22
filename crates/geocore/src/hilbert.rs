//! Hilbert curve: keeps objects that are close on the map close on disk.

/// Distance along the Hilbert curve of the given `order` (at most 32).
pub fn encode(order: u32, mut x: u32, mut y: u32) -> u64 {
    debug_assert!(order <= 32);
    let mut d = 0u64;
    let mut s = if order == 0 { 0 } else { 1u32 << (order - 1) };
    while s > 0 {
        let rx = u32::from(x & s != 0);
        let ry = u32::from(y & s != 0);
        d += u64::from(s) * u64::from(s) * u64::from((3 * rx) ^ ry);
        // Only the bits below `s` matter from here on.
        x &= s - 1;
        y &= s - 1;
        if ry == 0 {
            if rx == 1 {
                x = (s - 1) - x;
                y = (s - 1) - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s >>= 1;
    }
    d
}

/// Inverse of [`encode`].
pub fn decode(order: u32, mut d: u64) -> (u32, u32) {
    let (mut x, mut y) = (0u32, 0u32);
    for i in 0..order {
        let s = 1u32 << i;
        let rx = (1 & (d >> 1)) as u32;
        let ry = (1 & (d ^ u64::from(rx))) as u32;
        if ry == 0 {
            if rx == 1 {
                x = (s - 1) - x;
                y = (s - 1) - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        x += s * rx;
        y += s * ry;
        d >>= 2;
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_adjacency() {
        let mut prev = decode(6, 0);
        for d in 0..4096u64 {
            let (x, y) = decode(6, d);
            assert_eq!(encode(6, x, y), d);
            if d > 0 {
                assert_eq!(x.abs_diff(prev.0) + y.abs_diff(prev.1), 1);
            }
            prev = (x, y);
        }
    }

    #[test]
    fn full_order_corners() {
        for (x, y) in [(0, 0), (u32::MAX, 0), (0, u32::MAX), (u32::MAX, u32::MAX)] {
            assert_eq!(decode(32, encode(32, x, y)), (x, y));
        }
    }
}
