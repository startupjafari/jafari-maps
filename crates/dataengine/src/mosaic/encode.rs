//! Pictures of 256×256 pixels: a baseline JPEG (ITU-T T.81) for a tile that is
//! full, a PNG with an alpha channel for one that is not.

use std::f32::consts::PI;
use std::io::Write;
use std::sync::LazyLock;

pub const SIDE: usize = 256;

/// The order in which the coefficients of a block are written, T.81 figure 5.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Steps for the brightness and for the colors, T.81 tables K.1 and K.2.
const STEPS: [[u8; 64]; 2] = [
    [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69,
        56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81,
        104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ],
    [
        17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99,
        99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];
/// 1 to 100, as the IJG library counts it.
const QUALITY: u32 = 88;

/// How many codes there are of 1 to 16 bits, and what they mean: T.81 tables
/// K.3 to K.6. First of the constant parts, then of the others.
type Codes = ([u8; 16], &'static [u8]);
const DC: [Codes; 2] = [
    (
        [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    ),
    (
        [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    ),
];
const AC: [Codes; 2] = [
    (
        [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
        &[
            0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51,
            0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1,
            0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18,
            0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
            0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57,
            0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
            0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92,
            0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
            0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
            0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8,
            0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2,
            0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
        ],
    ),
    (
        [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
        &[
            0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07,
            0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09,
            0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25,
            0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38,
            0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
            0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74,
            0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
            0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
            0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
            0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6,
            0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2,
            0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
        ],
    ),
];

struct Tables {
    /// In the order of the rows, for the brightness and for the colors.
    steps: [[u8; 64]; 2],
    /// Code and its length by value: constant parts and the others, twice.
    codes: [[[(u16, u8); 256]; 2]; 2],
    /// Rows are the waves of the cosine transform.
    waves: [[f32; 8]; 8],
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    steps: STEPS.map(|t| {
        let scale = 200 - 2 * QUALITY;
        t.map(|v| ((u32::from(v) * scale + 50) / 100).clamp(1, 255) as u8)
    }),
    codes: [0, 1].map(|i| [codes(DC[i]), codes(AC[i])]),
    waves: std::array::from_fn(|u| {
        let scale = if u == 0 { 0.125f32 } else { 0.25 }.sqrt();
        std::array::from_fn(|x| scale * ((2 * x + 1) as f32 * u as f32 * PI / 16.0).cos())
    }),
});

/// T.81, annex C: codes go up, and get a zero at the end with every bit more.
fn codes((counts, values): Codes) -> [(u16, u8); 256] {
    let mut out = [(0, 0); 256];
    let (mut code, mut next) = (0u16, values.iter());
    for (len, n) in (1u8..).zip(counts) {
        for v in next.by_ref().take(usize::from(n)) {
            out[usize::from(*v)] = (code, len);
            code += 1;
        }
        code <<= 1;
    }
    out
}

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u32,
    count: u8,
}

impl Bits {
    /// Up to 16 bits.
    fn put(&mut self, (bits, len): (u16, u8)) {
        self.held = self.held << len | u32::from(bits);
        self.count += len;
        while self.count >= 8 {
            self.count -= 8;
            let b = (self.held >> self.count) as u8;
            self.out.push(b);
            if b == 0xff {
                self.out.push(0); // Otherwise it would begin a marker.
            }
        }
        self.held &= (1 << self.count) - 1;
    }

    /// The bits of a number, T.81 F.1.2.1: a negative one less one.
    fn number(&mut self, v: i32, len: u8) {
        let bits = if v < 0 { v - 1 } else { v };
        self.put(((bits & ((1 << len) - 1)) as u16, len));
    }
}

fn length(v: i32) -> u8 {
    (32 - v.unsigned_abs().leading_zeros()) as u8
}

/// Colors row by row.
pub fn jpeg(pixels: &[[u8; 3]]) -> Vec<u8> {
    assert_eq!(pixels.len(), SIDE * SIDE);
    let t = &*TABLES;
    let mut out = vec![0xff, 0xd8];
    let mut part = |marker: u8, body: &[u8]| {
        out.extend([0xff, marker]);
        out.extend((body.len() as u16 + 2).to_be_bytes());
        out.extend(body);
    };
    // JFIF 1.1 without a thumbnail: the colors are those of BT.601.
    part(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    for (i, s) in (0u8..).zip(&t.steps) {
        let mut body = vec![i];
        body.extend(ZIGZAG.map(|z| s[usize::from(z)]));
        part(0xdb, &body);
    }
    let [high, low] = (SIDE as u16).to_be_bytes();
    // Three channels of the full size; the last two share their tables.
    let frame = [
        8, high, low, high, low, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1,
    ];
    part(0xc0, &frame);
    for i in 0..2 {
        for (class, table) in [(0, DC[i]), (0x10, AC[i])] {
            let mut body = vec![class | i as u8];
            body.extend(table.0);
            body.extend(table.1);
            part(0xc4, &body);
        }
    }
    part(0xda, &[3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);

    let mut bits = Bits::default();
    let mut last = [0; 3];
    for by in (0..SIDE).step_by(8) {
        for bx in (0..SIDE).step_by(8) {
            let mut blocks = [[[0f32; 8]; 8]; 3];
            for y in 0..8 {
                for x in 0..8 {
                    let [r, g, b] = pixels[(by + y) * SIDE + bx + x].map(f32::from);
                    let light = 0.299 * r + 0.587 * g + 0.114 * b;
                    blocks[0][y][x] = light - 128.0;
                    blocks[1][y][x] = (b - light) / 1.772;
                    blocks[2][y][x] = (r - light) / 1.402;
                }
            }
            for (i, block) in blocks.iter().enumerate() {
                let kind = usize::from(i > 0);
                let v = transform(block, &t.waves, &t.steps[kind]);
                write(&mut bits, &v, &mut last[i], &t.codes[kind]);
            }
        }
    }
    // The last byte is filled with ones.
    let rest = (8 - bits.count) % 8;
    bits.put(((1 << rest) - 1, rest));
    out.extend(bits.out);
    out.extend([0xff, 0xd9]);
    out
}

/// Whole steps of every wave, in the order they are written.
fn transform(block: &[[f32; 8]; 8], waves: &[[f32; 8]; 8], steps: &[u8; 64]) -> [i32; 64] {
    let mut rows = [[0f32; 8]; 8];
    for (row, line) in rows.iter_mut().zip(block) {
        for (v, wave) in row.iter_mut().zip(waves) {
            *v = wave.iter().zip(line).map(|(a, b)| a * b).sum();
        }
    }
    ZIGZAG.map(|z| {
        let (v, u) = (usize::from(z) / 8, usize::from(z) % 8);
        let sum: f32 = waves[v].iter().zip(&rows).map(|(a, r)| a * r[u]).sum();
        // Tables of 8 bits know no longer numbers.
        (sum / f32::from(steps[usize::from(z)]))
            .round()
            .clamp(-1023.0, 1023.0) as i32
    })
}

fn write(bits: &mut Bits, v: &[i32; 64], last: &mut i32, codes: &[[(u16, u8); 256]; 2]) {
    let change = v[0] - *last;
    *last = v[0];
    let n = length(change);
    bits.put(codes[0][usize::from(n)]);
    bits.number(change, n);
    let mut zeros = 0;
    for v in &v[1..] {
        if *v == 0 {
            zeros += 1;
            continue;
        }
        while zeros >= 16 {
            bits.put(codes[1][0xf0]);
            zeros -= 16;
        }
        let n = length(*v);
        bits.put(codes[1][zeros << 4 | usize::from(n)]);
        bits.number(*v, n);
        zeros = 0;
    }
    if zeros > 0 {
        bits.put(codes[1][0]);
    }
}

/// Colors with their opacity, row by row. <https://www.w3.org/TR/png-3/>
pub fn png(pixels: &[[u8; 4]]) -> Vec<u8> {
    assert_eq!(pixels.len(), SIDE * SIDE);
    let mut raw = Vec::with_capacity(SIDE * (SIDE * 4 + 1));
    for y in 0..SIDE {
        raw.push(4);
        for x in 0..SIDE {
            let at = |dx: usize, dy: usize| match (x.checked_sub(dx), y.checked_sub(dy)) {
                (Some(x), Some(y)) => pixels[y * SIDE + x],
                _ => [0; 4],
            };
            let (here, a, b, c) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
            raw.extend((0..4).map(|i| here[i].wrapping_sub(paeth(a[i], b[i], c[i]))));
        }
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(name);
        out.extend(data);
        let mut crc = flate2::Crc::new();
        crc.update(&out[from..]);
        out.extend(crc.sum().to_be_bytes());
    };
    // 8 bits, colors with opacity.
    chunk(b"IHDR", &[0, 0, 1, 0, 0, 0, 1, 0, 8, 6, 0, 0, 0]);
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw).expect("written to memory");
    chunk(b"IDAT", &z.finish().expect("written to memory"));
    chunk(b"IEND", &[]);
    out
}

/// Whichever neighbour is nearest to `a + b - c`.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let [x, y, z] = [a, b, c].map(i16::from);
    let (pa, pb, pc) = ((y - z).abs(), (x - z).abs(), (x + y - 2 * z).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
