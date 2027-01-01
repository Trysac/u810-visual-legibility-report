//! PNG reading (8-bit, non-interlaced) and writing (stored deflate), with an inflate decoder.

use crate::Error;

/// Largest accepted image, in pixels.
pub const MAX_PIXELS: usize = 4_194_304;
/// Largest accepted file, in bytes.
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];

fn bad(m: &str) -> Error {
    Error::new("bad-png", m)
}

/// A decoded RGB image (alpha is ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Interleaved RGB bytes, `width * height * 3` long.
    pub rgb: Vec<u8>,
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u32,
    cnt: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, Error> {
        while self.cnt < n {
            let b = *self
                .d
                .get(self.pos)
                .ok_or_else(|| bad("truncated deflate data"))?;
            self.pos += 1;
            self.buf |= u32::from(b) << self.cnt;
            self.cnt += 8;
        }
        let v = self.buf & ((1u32 << n) - 1);
        self.buf >>= n;
        self.cnt -= n;
        Ok(v)
    }
}

struct Huff {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Huff {
        let mut count = [0u16; 16];
        for l in lengths {
            count[usize::from(*l)] += 1;
        }
        let mut offs = [0u16; 16];
        for i in 1..15 {
            offs[i + 1] = offs[i] + count[i];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, l) in lengths.iter().enumerate() {
            if *l != 0 {
                let o = &mut offs[usize::from(*l)];
                symbol[usize::from(*o)] = u16::try_from(s).unwrap_or(0);
                *o += 1;
            }
        }
        Huff { count, symbol }
    }

    fn decode(&self, b: &mut Bits<'_>) -> Result<u16, Error> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= i32::try_from(b.take(1)?).unwrap_or(0);
            let count = i32::from(self.count[len]);
            if code - count < first {
                let at = usize::try_from(index + (code - first)).unwrap_or(usize::MAX);
                return self.symbol.get(at).copied().ok_or_else(|| bad("bad code"));
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(bad("bad huffman code"))
    }
}

const LBASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn codes(
    b: &mut Bits<'_>,
    lit: &Huff,
    dist: &Huff,
    out: &mut Vec<u8>,
    max: usize,
) -> Result<(), Error> {
    loop {
        let sym = lit.decode(b)?;
        if let Ok(byte) = u8::try_from(sym) {
            out.push(byte);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = usize::from(sym) - 257;
            if s >= 29 {
                return Err(bad("bad length symbol"));
            }
            let len = LBASE[s] + usize::try_from(b.take(LEXT[s])?).unwrap_or(0);
            let ds = usize::from(dist.decode(b)?);
            if ds >= 30 {
                return Err(bad("bad distance symbol"));
            }
            let d = DBASE[ds] + usize::try_from(b.take(DEXT[ds])?).unwrap_or(0);
            if d > out.len() {
                return Err(bad("distance too far back"));
            }
            for _ in 0..len {
                out.push(out[out.len() - d]);
            }
        }
        if out.len() > max {
            return Err(Error::new("too-large", "inflated data exceeds the limit"));
        }
    }
}

fn dynamic(b: &mut Bits<'_>) -> Result<(Huff, Huff), Error> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let nlen = usize::try_from(b.take(5)?).unwrap_or(0) + 257;
    let ndist = usize::try_from(b.take(5)?).unwrap_or(0) + 1;
    let ncode = usize::try_from(b.take(4)?).unwrap_or(0) + 4;
    if nlen > 286 || ndist > 30 {
        return Err(bad("bad table sizes"));
    }
    let mut cl = [0u8; 19];
    for o in ORDER.iter().take(ncode) {
        cl[*o] = u8::try_from(b.take(3)?).unwrap_or(0);
    }
    let clh = Huff::new(&cl);
    let mut lengths: Vec<u8> = Vec::new();
    while lengths.len() < nlen + ndist {
        let sym = clh.decode(b)?;
        let (val, rep) = match sym {
            0..=15 => (u8::try_from(sym).unwrap_or(0), 1),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| bad("repeat without a length"))?;
                (prev, 3 + usize::try_from(b.take(2)?).unwrap_or(0))
            }
            17 => (0, 3 + usize::try_from(b.take(3)?).unwrap_or(0)),
            _ => (0, 11 + usize::try_from(b.take(7)?).unwrap_or(0)),
        };
        for _ in 0..rep {
            lengths.push(val);
        }
    }
    if lengths.len() > nlen + ndist {
        return Err(bad("too many lengths"));
    }
    Ok((Huff::new(&lengths[..nlen]), Huff::new(&lengths[nlen..])))
}

/// Inflates a zlib stream (the checksum is not verified) into at most `max` bytes.
///
/// # Errors
///
/// Returns `bad-png` for malformed data and `too-large` when the output would exceed `max`.
pub fn zlib_inflate(data: &[u8], max: usize) -> Result<Vec<u8>, Error> {
    if data.len() < 2 || data[0] & 0x0f != 8 {
        return Err(bad("bad zlib header"));
    }
    let mut b = Bits {
        d: &data[2..],
        pos: 0,
        buf: 0,
        cnt: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = b.take(1)?;
        match b.take(2)? {
            0 => {
                b.buf = 0;
                b.cnt = 0;
                let h =
                    b.d.get(b.pos..b.pos + 4)
                        .ok_or_else(|| bad("truncated block"))?;
                let len = usize::from(u16::from_le_bytes([h[0], h[1]]));
                let nlen = u16::from_le_bytes([h[2], h[3]]);
                if u16::try_from(len).unwrap_or(0) != !nlen {
                    return Err(bad("stored block length mismatch"));
                }
                b.pos += 4;
                let body =
                    b.d.get(b.pos..b.pos + len)
                        .ok_or_else(|| bad("truncated block"))?;
                out.extend_from_slice(body);
                b.pos += len;
                if out.len() > max {
                    return Err(Error::new("too-large", "inflated data exceeds the limit"));
                }
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                codes(
                    &mut b,
                    &Huff::new(&l),
                    &Huff::new(&[5u8; 30]),
                    &mut out,
                    max,
                )?;
            }
            2 => {
                let (lit, dist) = dynamic(&mut b)?;
                codes(&mut b, &lit, &dist, &mut out, max)?;
            }
            _ => return Err(bad("bad block type")),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i32::from(a), i32::from(b), i32::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

struct Chunks {
    header: [u8; 13],
    palette: Vec<u8>,
    data: Vec<u8>,
}

fn read_chunks(bytes: &[u8]) -> Result<Chunks, Error> {
    let mut pos = 8usize;
    let mut hdr: Option<[u8; 13]> = None;
    let mut idat: Vec<u8> = Vec::new();
    let mut plte: Vec<u8> = Vec::new();
    while pos + 8 <= bytes.len() {
        let n = usize::try_from(u32::from_be_bytes([
            bytes[pos],
            bytes[pos + 1],
            bytes[pos + 2],
            bytes[pos + 3],
        ]))
        .unwrap_or(usize::MAX);
        let kind = &bytes[pos + 4..pos + 8];
        let end = (pos + 8)
            .checked_add(n)
            .ok_or_else(|| bad("chunk length"))?;
        let data = bytes
            .get(pos + 8..end)
            .ok_or_else(|| bad("truncated chunk"))?;
        pos = end + 4;
        match kind {
            b"IHDR" => {
                hdr = Some(<[u8; 13]>::try_from(data).map_err(|_| bad("bad IHDR size"))?);
            }
            b"PLTE" => plte = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
    }
    Ok(Chunks {
        header: hdr.ok_or_else(|| bad("missing IHDR"))?,
        palette: plte,
        data: idat,
    })
}

/// Undoes the row filters in place of `cur`; `prev` is the row above, already unfiltered.
fn unfilter(filter: u8, cur: &mut [u8], prev: &[u8], channels: usize) -> Result<(), Error> {
    for i in 0..cur.len() {
        let (left, upper_left) = if i >= channels {
            (cur[i - channels], prev[i - channels])
        } else {
            (0, 0)
        };
        let up = prev[i];
        let add = match filter {
            0 => 0,
            1 => left,
            2 => up,
            3 => u8::try_from(u16::midpoint(u16::from(left), u16::from(up))).unwrap_or(0),
            4 => paeth(left, up, upper_left),
            _ => return Err(bad("bad filter type")),
        };
        cur[i] = cur[i].wrapping_add(add);
    }
    Ok(())
}

fn push_rgb(rgb: &mut Vec<u8>, colour_type: u8, row: &[u8], palette: &[u8]) -> Result<(), Error> {
    match colour_type {
        0 => {
            for g in row {
                rgb.extend_from_slice(&[*g, *g, *g]);
            }
        }
        2 => rgb.extend_from_slice(row),
        3 => {
            for i in row {
                let s = 3 * usize::from(*i);
                let p = palette
                    .get(s..s + 3)
                    .ok_or_else(|| bad("palette index out of range"))?;
                rgb.extend_from_slice(p);
            }
        }
        4 => {
            for c in row.as_chunks::<2>().0 {
                rgb.extend_from_slice(&[c[0], c[0], c[0]]);
            }
        }
        _ => {
            for c in row.as_chunks::<4>().0 {
                rgb.extend_from_slice(&c[..3]);
            }
        }
    }
    Ok(())
}

/// Decodes a PNG (8-bit, non-interlaced, any colour type; alpha is ignored).
///
/// # Errors
///
/// Returns `not-png`, `bad-png`, `unsupported-png` or `too-large`.
pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Error::new("too-large", "PNG file is too large"));
    }
    if !bytes.starts_with(&SIG) {
        return Err(Error::new("not-png", "missing PNG signature"));
    }
    let chunks = read_chunks(bytes)?;
    let h = chunks.header;
    let width = usize::try_from(u32::from_be_bytes([h[0], h[1], h[2], h[3]])).unwrap_or(0);
    let height = usize::try_from(u32::from_be_bytes([h[4], h[5], h[6], h[7]])).unwrap_or(0);
    if width == 0 || height == 0 || width.checked_mul(height).is_none_or(|p| p > MAX_PIXELS) {
        return Err(Error::new("too-large", "image size is zero or too large"));
    }
    let (depth, ct, interlace) = (h[8], h[9], h[12]);
    let unsupported = || {
        Error::new(
            "unsupported-png",
            "only 8-bit non-interlaced PNG is supported",
        )
    };
    if depth != 8 || interlace != 0 || h[10] != 0 || h[11] != 0 {
        return Err(unsupported());
    }
    let ch: usize = match ct {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(unsupported()),
    };
    let stride = width * ch;
    let want = (stride + 1) * height;
    let raw = zlib_inflate(&chunks.data, want)?;
    if raw.len() != want {
        return Err(bad("pixel data has the wrong length"));
    }
    let mut prev = vec![0u8; stride];
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let base = y * (stride + 1);
        let ft = raw[base];
        let mut cur = raw[base + 1..base + 1 + stride].to_vec();
        unfilter(ft, &mut cur, &prev, ch)?;
        push_rgb(&mut rgb, ct, &cur, &chunks.palette)?;
        prev = cur;
    }
    Ok(Image { width, height, rgb })
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = u32::try_from(n).unwrap_or(0);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut c = 0xffff_ffffu32;
    for b in data {
        c = table[usize::from(u8::try_from(c & 0xff).unwrap_or(0) ^ *b)] ^ (c >> 8);
    }
    c ^ 0xffff_ffff
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for x in data {
        a = (a + u32::from(*x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) -> Result<(), Error> {
    let n = u32::try_from(data.len()).map_err(|_| Error::new("too-large", "chunk too large"))?;
    out.extend_from_slice(&n.to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    Ok(())
}

/// Writes a PNG from raw scanlines (each row starts with its filter byte).
///
/// # Errors
///
/// Returns `too-large` when a dimension does not fit the format.
pub fn encode_raw(
    width: usize,
    height: usize,
    color_type: u8,
    palette: Option<&[u8]>,
    raw: &[u8],
) -> Result<Vec<u8>, Error> {
    let dim =
        |v: usize| u32::try_from(v).map_err(|_| Error::new("too-large", "dimension too large"));
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&dim(width)?.to_be_bytes());
    ihdr.extend_from_slice(&dim(height)?.to_be_bytes());
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, blk) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = u16::try_from(blk.len()).unwrap_or(0);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(blk);
    }
    z.extend_from_slice(&adler32(raw).to_be_bytes());
    let mut out = SIG.to_vec();
    chunk(&mut out, *b"IHDR", &ihdr)?;
    if let Some(p) = palette {
        chunk(&mut out, *b"PLTE", p)?;
    }
    chunk(&mut out, *b"IDAT", &z)?;
    chunk(&mut out, *b"IEND", &[])?;
    Ok(out)
}

/// Writes an 8-bit greyscale (`channels` 1) or RGB (`channels` 3) PNG.
///
/// # Errors
///
/// Returns `bad-png` when `channels` or the data length does not match the size.
pub fn encode(width: usize, height: usize, channels: usize, data: &[u8]) -> Result<Vec<u8>, Error> {
    let ct = match channels {
        1 => 0,
        3 => 2,
        _ => return Err(bad("channels must be 1 or 3")),
    };
    if width == 0 || height == 0 || data.len() != width * height * channels {
        return Err(bad("data length does not match the size"));
    }
    let mut raw = Vec::with_capacity(data.len() + height);
    for row in data.chunks(width * channels) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    encode_raw(width, height, ct, None, &raw)
}
