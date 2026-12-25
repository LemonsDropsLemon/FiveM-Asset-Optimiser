//! Decoding, resizing and re-encoding for every texture format in a legacy (RSC7) .ytd.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    A8R8G8B8,
    X8R8G8B8,
    A1R5G5B5,
    A8,
    A8B8G8R8,
    L8,
    Dxt1,
    Dxt3,
    Dxt5,
    Ati1,
    Ati2,
    Bc7,
}

impl Format {
    pub fn from_code(c: u32) -> Option<Self> {
        use Format::*;
        Some(match c {
            21 => A8R8G8B8,
            22 => X8R8G8B8,
            25 => A1R5G5B5,
            28 => A8,
            32 => A8B8G8R8,
            50 => L8,
            0x3154_5844 => Dxt1,
            0x3354_5844 => Dxt3,
            0x3554_5844 => Dxt5,
            0x3149_5441 => Ati1,
            0x3249_5441 => Ati2,
            0x2037_4342 => Bc7,
            _ => return None,
        })
    }
    pub fn code(self) -> u32 {
        use Format::*;
        match self {
            A8R8G8B8 => 21,
            X8R8G8B8 => 22,
            A1R5G5B5 => 25,
            A8 => 28,
            A8B8G8R8 => 32,
            L8 => 50,
            Dxt1 => 0x3154_5844,
            Dxt3 => 0x3354_5844,
            Dxt5 => 0x3554_5844,
            Ati1 => 0x3149_5441,
            Ati2 => 0x3249_5441,
            Bc7 => 0x2037_4342,
        }
    }
    /// Bytes per 4x4 block, or `None` for uncompressed formats.
    pub fn block_bytes(self) -> Option<usize> {
        use Format::*;
        match self {
            Dxt1 | Ati1 => Some(8),
            Dxt3 | Dxt5 | Ati2 | Bc7 => Some(16),
            _ => None,
        }
    }
    fn pixel_bytes(self) -> usize {
        use Format::*;
        match self {
            A8 | L8 => 1,
            A1R5G5B5 => 2,
            _ => 4,
        }
    }
    pub fn min_dim(self) -> usize {
        if self.block_bytes().is_some() { 4 } else { 1 }
    }
    pub fn level_bytes(self, w: usize, h: usize) -> usize {
        match self.block_bytes() {
            Some(b) => w.div_ceil(4) * h.div_ceil(4) * b,
            None => w * h * self.pixel_bytes(),
        }
    }
}

pub type Block = [[u8; 4]; 16];

fn c565(c: u16) -> [u8; 3] {
    let c = c as u32;
    [(((c >> 11) & 31) * 255 / 31) as u8, (((c >> 5) & 63) * 255 / 63) as u8, ((c & 31) * 255 / 31) as u8]
}

fn mix(a: [u8; 3], b: [u8; 3], wa: u16, wb: u16) -> [u8; 3] {
    std::array::from_fn(|i| ((wa * a[i] as u16 + wb * b[i] as u16) / (wa + wb)) as u8)
}

pub fn color_palette(c0: u16, c1: u16, force_four: bool) -> [[u8; 4]; 4] {
    let (a, b) = (c565(c0), c565(c1));
    let o = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    if force_four || c0 > c1 {
        [o(a), o(b), o(mix(a, b, 2, 1)), o(mix(a, b, 1, 2))]
    } else {
        [o(a), o(b), o(mix(a, b, 1, 1)), [0, 0, 0, 0]]
    }
}

pub fn bc4_palette(a0: u8, a1: u8) -> [u8; 8] {
    let (x, y) = (a0 as u32, a1 as u32);
    let mut p = [a0, a1, 0, 0, 0, 0, 0, 255];
    if a0 > a1 {
        for i in 2..8u32 {
            p[i as usize] = (((8 - i) * x + (i - 1) * y) / 7) as u8;
        }
    } else {
        for i in 2..6u32 {
            p[i as usize] = (((6 - i) * x + (i - 1) * y) / 5) as u8;
        }
    }
    p
}

fn le16(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

fn decode_color(d: &[u8], px: &mut Block, force_four: bool) {
    let pal = color_palette(le16(d, 0), le16(d, 2), force_four);
    let bits = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
    for (k, p) in px.iter_mut().enumerate() {
        *p = pal[((bits >> (2 * k)) & 3) as usize];
    }
}

fn decode_bc4(d: &[u8], px: &mut Block, ch: usize) {
    let pal = bc4_palette(d[0], d[1]);
    let mut bits = 0u64;
    for i in 0..6 {
        bits |= (d[2 + i] as u64) << (8 * i);
    }
    for (k, p) in px.iter_mut().enumerate() {
        p[ch] = pal[((bits >> (3 * k)) & 7) as usize];
    }
}

fn decode_block(f: Format, d: &[u8]) -> Block {
    let mut px: Block = [[0, 0, 0, 255]; 16];
    match f {
        Format::Dxt1 => decode_color(d, &mut px, false),
        Format::Dxt3 => {
            decode_color(&d[8..], &mut px, true);
            for (k, p) in px.iter_mut().enumerate() {
                p[3] = ((d[k / 2] >> ((k & 1) * 4)) & 15) * 17;
            }
        }
        Format::Dxt5 => {
            decode_color(&d[8..], &mut px, true);
            decode_bc4(d, &mut px, 3);
        }
        Format::Ati1 => decode_bc4(d, &mut px, 0),
        Format::Ati2 => {
            decode_bc4(d, &mut px, 0);
            decode_bc4(&d[8..], &mut px, 1);
        }
        Format::Bc7 => {
            let mut out = [0u8; 64];
            bcdec_rs::bc7(d, &mut out, 16);
            for (k, p) in px.iter_mut().enumerate() {
                p.copy_from_slice(&out[k * 4..k * 4 + 4]);
            }
        }
        _ => {}
    }
    px
}

/// Decodes one mip level to four bytes per pixel, in the file's own channel order.
/// The caller guarantees `data.len() >= f.level_bytes(w, h)`.
pub fn decode(data: &[u8], f: Format, w: usize, h: usize) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8, 0, 0, 255]; w * h];
    if let Some(bs) = f.block_bytes() {
        let bw = w.div_ceil(4);
        for (i, chunk) in data.chunks_exact(bs).take(bw * h.div_ceil(4)).enumerate() {
            let block = decode_block(f, chunk);
            for (k, p) in block.iter().enumerate() {
                let (x, y) = ((i % bw) * 4 + k % 4, (i / bw) * 4 + k / 4);
                if x < w && y < h {
                    px[y * w + x] = *p;
                }
            }
        }
        return px;
    }
    for (i, p) in px.iter_mut().enumerate() {
        match f {
            Format::A8 | Format::L8 => p[0] = data[i],
            Format::A1R5G5B5 => {
                let v = le16(data, i * 2) as u32;
                let s = |n: u32| (((v >> n) & 31) * 255 / 31) as u8;
                *p = [s(0), s(5), s(10), if v & 0x8000 != 0 { 255 } else { 0 }];
            }
            _ => p.copy_from_slice(&data[i * 4..i * 4 + 4]),
        }
    }
    px
}

/// Source pixels and their coverage for one destination pixel along one axis.
fn spans(src: usize, dst: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = src as f64 / dst as f64;
    (0..dst)
        .map(|d| {
            let (a, b) = (d as f64 * scale, (d + 1) as f64 * scale);
            (a.floor() as usize..(b.ceil() as usize).min(src))
                .map(|s| (s, ((b.min(s as f64 + 1.0) - a.max(s as f64)) / scale) as f32))
                .filter(|&(_, weight)| weight > 1e-6)
                .collect()
        })
        .collect()
}

/// Area-average resize to any size. `cutout` keeps DXT1 one-bit alpha from bleeding dark edges.
pub fn resize(px: &[[u8; 4]], w: usize, h: usize, nw: usize, nh: usize, cutout: bool) -> Vec<[u8; 4]> {
    let (xs, ys) = (spans(w, nw), spans(h, nh));
    let mut out = Vec::with_capacity(nw * nh);
    for row in &ys {
        for col in &xs {
            let mut sum = [0f32; 4];
            let mut cover = 0f32;
            for &(y, wy) in row {
                for &(x, wx) in col {
                    let p = px[y * w + x];
                    let weight = wx * wy;
                    if cutout && p[3] < 128 {
                        continue;
                    }
                    cover += weight;
                    for c in 0..4 {
                        sum[c] += p[c] as f32 * weight;
                    }
                }
            }
            let total = if cutout { cover.max(1e-6) } else { 1.0 };
            let mut p: [u8; 4] = std::array::from_fn(|c| (sum[c] / total + 0.5 + 1e-3).clamp(0.0, 255.0) as u8);
            if cutout {
                p[3] = if cover >= 0.499 { 255 } else { 0 };
                if p[3] == 0 {
                    p = [0; 4];
                }
            }
            out.push(p);
        }
    }
    out
}

fn q565(c: [f32; 3]) -> u16 {
    let q = |v: f32, m: f32| (v.clamp(0.0, 255.0) * m / 255.0).round() as u16;
    (q(c[0], 31.0) << 11) | (q(c[1], 63.0) << 5) | q(c[2], 31.0)
}

/// Principal-axis endpoints of a set of points.
fn axis_ends<const N: usize>(pts: &[[f32; N]]) -> ([f32; N], [f32; N]) {
    let n = pts.len().max(1) as f32;
    let mean: [f32; N] = std::array::from_fn(|i| pts.iter().map(|p| p[i]).sum::<f32>() / n);
    let mut cov = [[0f32; N]; N];
    for p in pts {
        for i in 0..N {
            for j in 0..N {
                cov[i][j] += (p[i] - mean[i]) * (p[j] - mean[j]);
            }
        }
    }
    // Start from the widest channel so the iteration cannot begin orthogonal to the answer.
    let widest = (0..N).max_by(|&a, &b| cov[a][a].total_cmp(&cov[b][b])).unwrap_or(0);
    let mut axis: [f32; N] = cov[widest];
    for _ in 0..8 {
        let len = axis.iter().map(|v| v * v).sum::<f32>().sqrt();
        if len < 1e-6 {
            return (mean, mean);
        }
        axis = axis.map(|v| v / len);
        axis = std::array::from_fn(|i| (0..N).map(|j| cov[i][j] * axis[j]).sum());
    }
    let len = axis.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    axis = axis.map(|v| v / len);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for p in pts {
        let t: f32 = (0..N).map(|i| (p[i] - mean[i]) * axis[i]).sum();
        lo = lo.min(t);
        hi = hi.max(t);
    }
    (std::array::from_fn(|i| mean[i] + axis[i] * lo), std::array::from_fn(|i| mean[i] + axis[i] * hi))
}

fn sq(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(&x, &y)| (x as i32 - y as i32).pow(2) as u32).sum()
}

fn nearest<const N: usize>(pal: &[[u8; N]], p: &[u8; N]) -> (usize, u32) {
    let mut best = (0, u32::MAX);
    for (i, c) in pal.iter().enumerate() {
        let e = sq(c, p);
        if e < best.1 {
            best = (i, e);
        }
    }
    best
}

fn encode_color(px: &Block, out: &mut [u8], allow_punch: bool) {
    let used: [bool; 16] = std::array::from_fn(|k| !allow_punch || px[k][3] >= 128);
    let punch = used.contains(&false);
    let rgb: [[u8; 3]; 16] = std::array::from_fn(|k| [px[k][0], px[k][1], px[k][2]]);
    let pts: Vec<[f32; 3]> = (0..16).filter(|&k| used[k]).map(|k| rgb[k].map(f32::from)).collect();
    if pts.is_empty() {
        out.copy_from_slice(&[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
        return;
    }
    let (a, b) = axis_ends(&pts);
    let mn: [f32; 3] = std::array::from_fn(|i| pts.iter().fold(255f32, |m, p| m.min(p[i])));
    let mx: [f32; 3] = std::array::from_fn(|i| pts.iter().fold(0f32, |m, p| m.max(p[i])));
    let mut best = (u32::MAX, 0u16, 0u16, 0u32);
    for (e0, e1) in [(a, b), (mn, mx)] {
        let (mut c0, mut c1) = (q565(e0), q565(e1));
        if punch != (c0 < c1) && c0 != c1 {
            std::mem::swap(&mut c0, &mut c1);
        }
        let four = !punch && c0 > c1;
        let pal: [[u8; 3]; 4] = color_palette(c0, c1, four).map(|c| [c[0], c[1], c[2]]);
        let n = if four { 4 } else { 3 };
        let (mut bits, mut err) = (0u32, 0u32);
        for k in 0..16 {
            let i = if used[k] {
                let (i, e) = nearest(&pal[..n], &rgb[k]);
                err += e;
                i
            } else {
                3
            };
            bits |= (i as u32) << (2 * k);
        }
        if err < best.0 {
            best = (err, c0, c1, bits);
        }
    }
    out[0..2].copy_from_slice(&best.1.to_le_bytes());
    out[2..4].copy_from_slice(&best.2.to_le_bytes());
    out[4..8].copy_from_slice(&best.3.to_le_bytes());
}

fn encode_bc4(px: &Block, ch: usize, out: &mut [u8]) {
    let mn = px.iter().map(|p| p[ch]).min().unwrap_or(0);
    let mx = px.iter().map(|p| p[ch]).max().unwrap_or(0);
    let pal = bc4_palette(mx, mn).map(|v| [v]);
    let mut bits = 0u64;
    for (k, p) in px.iter().enumerate() {
        bits |= (nearest(&pal, &[p[ch]]).0 as u64) << (3 * k);
    }
    out[0] = mx;
    out[1] = mn;
    out[2..8].copy_from_slice(&bits.to_le_bytes()[..6]);
}

const BC7_WEIGHTS: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// BC7 mode 6: one subset, RGBA endpoints (7 bits plus a shared low bit), 4-bit indices.
fn encode_bc7(px: &Block, out: &mut [u8]) {
    let pts: Vec<[f32; 4]> = px.iter().map(|p| p.map(f32::from)).collect();
    let (a, b) = axis_ends(&pts);
    let opaque = px.iter().all(|p| p[3] == 255);
    let mut best = (u32::MAX, [[0u8; 4]; 2], [0u8; 2], [0u8; 16]);
    for combo in if opaque { 3..4u8 } else { 0..4u8 } {
        let p = [combo & 1, combo >> 1];
        let quant = |c: [f32; 4], p: u8| c.map(|v| ((v - p as f32) / 2.0).round().clamp(0.0, 127.0) as u8);
        let q = [quant(a, p[0]), quant(b, p[1])];
        let full: [[u32; 4]; 2] = std::array::from_fn(|e| q[e].map(|v| ((v << 1) | p[e]) as u32));
        let pal: [[u8; 4]; 16] = std::array::from_fn(|i| {
            let w = BC7_WEIGHTS[i];
            std::array::from_fn(|c| (((64 - w) * full[0][c] + w * full[1][c] + 32) >> 6) as u8)
        });
        let mut idx = [0u8; 16];
        let mut err = 0;
        for k in 0..16 {
            let (i, e) = nearest(&pal, &px[k]);
            idx[k] = i as u8;
            err += e;
        }
        if err < best.0 {
            best = (err, q, p, idx);
        }
    }
    let (_, mut q, mut p, mut idx) = best;
    // The first index is stored with 3 bits, so its top bit must be clear.
    if idx[0] >= 8 {
        q.swap(0, 1);
        p.swap(0, 1);
        idx = idx.map(|i| 15 - i);
    }
    let mut bits = 1u128 << 6;
    let mut at = 7;
    let mut put = |v: u8, n: u32| {
        bits |= (v as u128) << at;
        at += n;
    };
    for c in 0..4 {
        put(q[0][c], 7);
        put(q[1][c], 7);
    }
    put(p[0], 1);
    put(p[1], 1);
    put(idx[0], 3);
    for &i in &idx[1..] {
        put(i, 4);
    }
    out.copy_from_slice(&bits.to_le_bytes());
}

fn encode_block(f: Format, px: &Block, out: &mut [u8]) {
    match f {
        Format::Dxt1 => encode_color(px, out, true),
        Format::Dxt3 => {
            for k in 0..16 {
                out[k / 2] |= ((px[k][3] as u32 * 15 + 127) / 255) as u8 * (1 << ((k & 1) * 4));
            }
            encode_color(px, &mut out[8..], false);
        }
        Format::Dxt5 => {
            encode_bc4(px, 3, out);
            encode_color(px, &mut out[8..], false);
        }
        Format::Ati1 => encode_bc4(px, 0, out),
        Format::Ati2 => {
            encode_bc4(px, 0, out);
            encode_bc4(px, 1, &mut out[8..]);
        }
        Format::Bc7 => encode_bc7(px, out),
        _ => {}
    }
}

pub fn encode(px: &[[u8; 4]], f: Format, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; f.level_bytes(w, h)];
    if let Some(bs) = f.block_bytes() {
        let bw = w.div_ceil(4);
        for (i, chunk) in out.chunks_exact_mut(bs).enumerate() {
            let block: Block = std::array::from_fn(|k| {
                let (x, y) = ((i % bw) * 4 + k % 4, (i / bw) * 4 + k / 4);
                px[y.min(h - 1) * w + x.min(w - 1)]
            });
            encode_block(f, &block, chunk);
        }
        return out;
    }
    for (i, p) in px.iter().enumerate() {
        match f {
            Format::A8 | Format::L8 => out[i] = p[0],
            Format::A1R5G5B5 => {
                let s = |v: u8| (v as u32 * 31 + 127) / 255;
                let v = (if p[3] >= 128 { 0x8000 } else { 0 }) | (s(p[2]) << 10) | (s(p[1]) << 5) | s(p[0]);
                out[i * 2..i * 2 + 2].copy_from_slice(&(v as u16).to_le_bytes());
            }
            _ => out[i * 4..i * 4 + 4].copy_from_slice(p),
        }
    }
    out
}
