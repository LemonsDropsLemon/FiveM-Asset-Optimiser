//! RSC7 texture dictionary reader, shrinker and verifying writer. Pure functions: no file access.

pub mod pixels;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use pixels::Format;
use std::{collections::HashSet, io::Read, io::Write};

const SYS_BASE: u64 = 0x5000_0000;
const GFX_BASE: u64 = 0x6000_0000;
const ALIGN: usize = 16;
const MAX_GFX_PAGES: usize = 64;
const PAGE_LIMITS: [usize; 5] = [127, 63, 15, 3, 1];
const GIB: usize = 1 << 30;
const MAX_DIM: usize = 16384;

pub const RULE_SIZES: [u32; 6] = [4096, 2048, 1024, 512, 256, 128];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alpha {
    Off,
    Exact,
    Near,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Hard upper limit on the longest side.
    pub max: Option<u32>,
    /// Target for textures whose longest side is `RULE_SIZES[i]`.
    pub rules: [Option<u32>; 6],
    /// (exact longest side to match, target).
    pub custom: Option<(u32, u32)>,
    pub normal: Option<u32>,
    pub tagged: Option<u32>,
    pub tags: Vec<String>,
    pub alpha: Alpha,
    pub max_input: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            max: None,
            rules: [None; 6],
            custom: None,
            normal: None,
            tagged: None,
            tags: Vec::new(),
            alpha: Alpha::Off,
            max_input: 2 * GIB as u64,
        }
    }
}

#[derive(Debug)]
pub struct Shrunk {
    pub bytes: Vec<u8>,
    pub note: String,
}

fn is_normal_or_spec(name: &str) -> bool {
    name.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|t| {
        matches!(t, "n" | "nm" | "nrm" | "normal" | "nmap" | "bump" | "s" | "sp" | "spec" | "specular")
            || (t.len() > 1 && (t.starts_with('n') || t.starts_with('s')) && t[1..].bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The largest longest-side this texture may keep, or `None` to leave its size alone.
pub fn cap_for(name: &str, longest: usize, o: &Options) -> Option<u32> {
    let lower = name.to_lowercase();
    if o.tags.iter().any(|t| !t.is_empty() && lower.contains(t.as_str())) {
        return o.tagged;
    }
    if is_normal_or_spec(name) {
        return o.normal;
    }
    let rule = match o.custom {
        Some((size, target)) if size as usize == longest => Some(target),
        _ => RULE_SIZES.iter().position(|&s| s as usize == longest).and_then(|i| o.rules[i]),
    };
    [rule, o.max].into_iter().flatten().min()
}

struct Page {
    start: usize,
    size: usize,
}

fn decode_flags(f: u32) -> (usize, Vec<Page>) {
    let unit = 0x200usize << (f & 0xF);
    let fields = [(4, 1), (5, 3), (7, 15), (11, 63), (17, 127), (24, 1), (25, 1), (26, 1), (27, 1)];
    let (mut pages, mut off) = (Vec::new(), 0);
    for (i, (shift, mask)) in fields.into_iter().enumerate() {
        let size = unit << (8 - i);
        for _ in 0..(f >> shift) & mask {
            pages.push(Page { start: off, size });
            off += size;
        }
    }
    (off, pages)
}

struct Header {
    version: u32,
    sys_flags: u32,
    gfx_flags: u32,
    sys: usize,
    gfx: usize,
    gfx_pages: Vec<Page>,
}

fn u16_at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}
fn put16(d: &mut [u8], o: usize, v: u16) {
    d[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(d: &mut [u8], o: usize, v: u32) {
    d[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

const UNSUPPORTED: &str = "This .ytd layout is not supported";

fn parse_header(buf: &[u8], max_inflated: u64) -> Result<Header, &'static str> {
    if buf.len() < 32 {
        return Err(UNSUPPORTED);
    }
    match &buf[..4] {
        b"RSC7" => {}
        b"RSC8" => return Err("Gen9 / Enhanced .ytd files are not supported yet"),
        _ => return Err(UNSUPPORTED),
    }
    let (sys_flags, gfx_flags) = (u32_at(buf, 8), u32_at(buf, 12));
    let (sys, _) = decode_flags(sys_flags);
    let (gfx, gfx_pages) = decode_flags(gfx_flags);
    if sys == 0 || gfx == 0 || sys as u64 + gfx as u64 > max_inflated {
        return Err(UNSUPPORTED);
    }
    Ok(Header {
        version: u32_at(buf, 4),
        sys_flags,
        gfx_flags,
        sys,
        gfx,
        gfx_pages,
    })
}

/// Inflates to exactly `expected` bytes; anything longer or shorter is rejected (no decompression bombs).
fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    out.try_reserve_exact(expected + 1).map_err(|_| "Not enough memory for this file")?;
    DeflateDecoder::new(data).take(expected as u64 + 1).read_to_end(&mut out).map_err(|_| UNSUPPORTED)?;
    if out.len() == expected { Ok(out) } else { Err(UNSUPPORTED) }
}

fn deflate(a: &[u8], b: &[u8], head: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    let mut e = DeflateEncoder::new(head, Compression::best());
    e.write_all(a).and_then(|()| e.write_all(b)).and_then(|()| e.finish()).map_err(|_| "Compression failed")
}

struct Texture {
    at: usize,
    name: String,
    name_len: usize,
    w: usize,
    h: usize,
    stride: usize,
    code: u32,
    levels: usize,
    off: usize,
    len: usize,
}

fn level_sizes(stride: usize, h: usize, levels: usize) -> impl Iterator<Item = usize> {
    (0..levels).map(move |i| (stride * h) >> (2 * i))
}

fn parse_body(h: &Header, d: &[u8]) -> Result<(Vec<Texture>, usize), &'static str> {
    if d.len() != h.sys + h.gfx || h.sys < 0x40 {
        return Err(UNSUPPORTED);
    }
    let ptr = |o: usize| if u32_at(d, o + 4) == 0 { Some(u32_at(d, o) as u64) } else { None };
    // System-segment pointer to an offset with room for `need` bytes.
    let sys_off = |p: Option<u64>, need: usize| {
        p.filter(|&p| p >> 28 == 5)
            .map(|p| (p - SYS_BASE) as usize)
            .filter(|&o| o + need <= h.sys)
            .ok_or(UNSUPPORTED)
    };
    let pages_info = sys_off(ptr(0x08), 16)?;
    let count = u16_at(d, 0x38) as usize;
    if count == 0 || count > 4096 || d[pages_info + 9] as usize != h.gfx_pages.len() {
        return Err(UNSUPPORTED);
    }
    let list = sys_off(ptr(0x30), count * 8)?;
    let mut textures = Vec::with_capacity(count);
    for i in 0..count {
        let at = sys_off(ptr(list + i * 8), 0x90)?;
        let name_bytes: Vec<u8> = match sys_off(ptr(at + 0x28), 1) {
            Ok(o) => d[o..h.sys].iter().take(256).take_while(|&&b| b != 0).copied().collect(),
            Err(_) => Vec::new(),
        };
        let data = ptr(at + 0x70).filter(|&p| p >> 28 == 6).ok_or(UNSUPPORTED)?;
        let (w, ht, depth, stride) = (
            u16_at(d, at + 0x50) as usize,
            u16_at(d, at + 0x52) as usize,
            u16_at(d, at + 0x54),
            u16_at(d, at + 0x56) as usize,
        );
        let levels = d[at + 0x5D] as usize;
        let off = (data - GFX_BASE) as usize;
        if depth != 1 || w == 0 || ht == 0 || w > MAX_DIM || ht > MAX_DIM || stride == 0 || levels == 0 || levels > 16 || off >= h.gfx {
            return Err(UNSUPPORTED);
        }
        let len: usize = level_sizes(stride, ht, levels).sum();
        if off + len > h.gfx {
            return Err(UNSUPPORTED);
        }
        textures.push(Texture {
            at,
            name_len: name_bytes.len(),
            name: name_bytes.iter().map(|&b| b as char).collect(),
            w,
            h: ht,
            stride,
            code: u32_at(d, at + 0x58),
            levels,
            off,
            len,
        });
    }
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&i| textures[i].off);
    for (n, &i) in order.iter().enumerate() {
        let t = &textures[i];
        let overlaps = n > 0 && textures[order[n - 1]].off + textures[order[n - 1]].len > t.off;
        let paged = h.gfx_pages.iter().any(|p| t.off >= p.start && t.off + t.len <= p.start + p.size);
        if overlaps || !paged {
            return Err(UNSUPPORTED);
        }
    }
    Ok((textures, pages_info))
}

struct Output {
    w: usize,
    h: usize,
    stride: usize,
    levels: usize,
    code: u32,
    data: Vec<u8>,
    resized: bool,
    resampled: bool,
    alpha_removed: bool,
    skipped: bool,
}

/// Longest side becomes exactly `cap`, by halving when that gets there, otherwise by scaling.
fn target_size(f: Format, w: usize, h: usize, cap: usize) -> (usize, usize, Option<usize>) {
    let min = f.min_dim();
    let mut k = 0;
    while (w.max(h) >> k) > cap {
        k += 1;
    }
    let (nw, nh) = (w >> k, h >> k);
    if nw.max(nh) == cap && nw << k == w && nh << k == h && nw >= min && nh >= min && nw % min == 0 && nh % min == 0 {
        return (nw, nh, Some(k));
    }
    let fit = |v: usize| {
        let s = (v * cap + w.max(h) / 2) / w.max(h);
        (s / min * min).max(min)
    };
    (fit(w), fit(h), None)
}

fn shrink_texture(t: &Texture, gfx: &[u8], o: &Options) -> Output {
    let src = &gfx[t.off..t.off + t.len];
    let mut out = Output {
        w: t.w,
        h: t.h,
        stride: t.stride,
        levels: t.levels,
        code: t.code,
        data: Vec::new(),
        resized: false,
        resampled: false,
        alpha_removed: false,
        skipped: false,
    };
    let format = Format::from_code(t.code);
    let cap = cap_for(&t.name, t.w.max(t.h), o).map(|c| c as usize).filter(|&c| t.w.max(t.h) > c);
    let mut kept = src;
    if let Some(cap) = cap {
        match format {
            Some(f) if t.stride * t.h == f.level_bytes(t.w, t.h) && t.w.is_multiple_of(f.min_dim()) && t.h.is_multiple_of(f.min_dim()) => {
                let (nw, nh, halves) = target_size(f, t.w, t.h, cap);
                let shrinks = f.level_bytes(nw, nh) < f.level_bytes(t.w, t.h);
                match halves {
                    // A stored mip already is the wanted size: drop the bigger ones, losslessly.
                    Some(k) if k < t.levels && level_sizes(t.stride, t.h, t.levels).nth(k) == Some(f.level_bytes(nw, nh)) && t.stride.is_multiple_of(1 << k) => {
                        kept = &src[level_sizes(t.stride, t.h, k).sum()..];
                        out.levels = t.levels - k;
                        out.stride = t.stride >> k;
                        (out.w, out.h, out.resized) = (nw, nh, true);
                    }
                    _ if shrinks => {
                        let px = pixels::decode(src, f, t.w, t.h);
                        let cutout = f == Format::Dxt1;
                        let mut level = pixels::resize(&px, t.w, t.h, nw, nh, cutout);
                        let stride = f.level_bytes(nw, nh) / nh;
                        let (mut w, mut h, mut levels) = (nw, nh, 0);
                        loop {
                            out.data.extend(pixels::encode(&level, f, w, h));
                            levels += 1;
                            let (w2, h2) = (w / 2, h / 2);
                            if levels >= t.levels || w2 < f.min_dim() || h2 < f.min_dim() || f.level_bytes(w2, h2) != (stride * nh) >> (2 * levels) {
                                break;
                            }
                            level = pixels::resize(&level, w, h, w2, h2, cutout);
                            (w, h) = (w2, h2);
                        }
                        (out.w, out.h, out.stride, out.levels) = (nw, nh, stride, levels);
                        (out.resized, out.resampled) = (true, true);
                    }
                    _ => out.skipped = true,
                }
            }
            _ => out.skipped = true,
        }
    }
    if !out.resampled {
        out.data = kept.to_vec();
    }
    let min_alpha = match o.alpha {
        Alpha::Off => 0,
        Alpha::Exact => 255,
        Alpha::Near => 240,
    };
    if min_alpha > 0
        && matches!(format, Some(Format::Dxt3 | Format::Dxt5))
        && out.stride.is_multiple_of(2)
        && level_sizes(out.stride, out.h, out.levels).all(|n| n % 16 == 0)
        && let Some(data) = to_dxt1(&out.data, format == Some(Format::Dxt5), min_alpha)
    {
        out.data = data;
        out.stride /= 2;
        out.code = Format::Dxt1.code();
        out.alpha_removed = true;
    }
    out
}

/// DXT3/DXT5 to DXT1, only if alpha is unused and every colour pixel stays identical.
fn to_dxt1(data: &[u8], dxt5: bool, min_alpha: u8) -> Option<Vec<u8>> {
    if !data.len().is_multiple_of(16) {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 2);
    for b in data.as_chunks::<16>().0 {
        if dxt5 {
            let pal = pixels::bc4_palette(b[0], b[1]);
            let mut bits = 0u64;
            for i in 0..6 {
                bits |= (b[2 + i] as u64) << (8 * i);
            }
            if (0..16).any(|k| pal[((bits >> (3 * k)) & 7) as usize] < min_alpha) {
                return None;
            }
        } else if b[..8].iter().any(|&v| (v & 15) * 17 < min_alpha || (v >> 4) * 17 < min_alpha) {
            return None;
        }
        let (a0, a1, old) = (u16_at(b, 8), u16_at(b, 10), u32_at(b, 12));
        let (mut c0, mut c1, mut idx) = (a0, a1, old);
        if c0 == c1 {
            idx = 0;
        } else if c0 < c1 {
            std::mem::swap(&mut c0, &mut c1);
            idx ^= 0x5555_5555;
        }
        let was = pixels::color_palette(a0, a1, true);
        let now = pixels::color_palette(c0, c1, false);
        if (0..16).any(|p| was[((old >> (2 * p)) & 3) as usize] != now[((idx >> (2 * p)) & 3) as usize]) {
            return None;
        }
        out.extend(c0.to_le_bytes());
        out.extend(c1.to_le_bytes());
        out.extend(idx.to_le_bytes());
    }
    Some(out)
}

fn reach(n: usize) -> usize {
    n.div_ceil(4096) * 4096
}

struct Bin {
    class: usize,
    used: usize,
    start: usize,
    items: Vec<(usize, usize, usize)>, // texture, offset in page, size
}

struct Plan {
    bins: Vec<Bin>,
    total: usize,
    shift: u32,
}

fn pack_into(sizes: &[usize], s: &[usize; 5]) -> Option<Vec<Bin>> {
    let class_for = |n: usize| s.iter().position(|&x| x >= n);
    let need = |b: &Bin| b.items.iter().fold(b.used, |m, &(_, off, sz)| m.max(off + reach(sz)));
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(sizes[i]), i));
    let mut bins: Vec<Bin> = Vec::new();
    for i in order {
        let sz = sizes[i];
        let n = match bins.iter().position(|b| b.used + reach(sz) <= s[b.class]) {
            Some(n) => n,
            None => {
                bins.push(Bin {
                    class: class_for(reach(sz))?,
                    used: 0,
                    start: 0,
                    items: Vec::new(),
                });
                bins.len() - 1
            }
        };
        let b = &mut bins[n];
        b.items.push((i, b.used, sz));
        b.used += sz;
    }
    for b in &mut bins {
        b.class = class_for(need(b))?;
    }
    loop {
        let mut counts = [0; 5];
        bins.iter().for_each(|b| counts[b.class] += 1);
        let Some(bad) = (0..5).find(|&j| counts[j] > PAGE_LIMITS[j]) else { return Some(bins) };
        if bad == 4 {
            return None;
        }
        let mut same: Vec<usize> = (0..bins.len()).filter(|&n| bins[n].class == bad).collect();
        same.sort_by_key(|&n| bins[n].used);
        let moved = bins.remove(same[1]);
        let a = if same[0] > same[1] { same[0] - 1 } else { same[0] };
        let a = &mut bins[a];
        let base = a.used;
        a.items.extend(moved.items.into_iter().map(|(i, off, sz)| (i, off + base, sz)));
        a.used += moved.used;
        a.class = class_for(need(a))?;
    }
}

fn plan_pages(sizes: &[usize]) -> Option<Plan> {
    let biggest = *sizes.iter().max()?;
    let mut best: Option<Plan> = None;
    for shift in 0..=15u32 {
        let s: [usize; 5] = std::array::from_fn(|i| (0x200usize << shift) * (16 << i));
        if s[4] < reach(biggest) {
            continue;
        }
        let Some(bins) = pack_into(sizes, &s) else { continue };
        if bins.len() > MAX_GFX_PAGES {
            continue;
        }
        let total = bins.iter().map(|b| s[b.class]).sum();
        if best.as_ref().is_none_or(|p| total < p.total || (total == p.total && bins.len() < p.bins.len())) {
            best = Some(Plan { bins, total, shift });
        }
    }
    let mut plan = best?;
    plan.bins.sort_by_key(|b| std::cmp::Reverse(b.class));
    let unit = 0x200usize << plan.shift;
    let mut start = 0;
    for b in &mut plan.bins {
        b.start = start;
        start += unit * (16 << b.class);
    }
    Some(plan)
}

fn encode_flags(type_bits: u32, shift: u32, bins: &[Bin]) -> u32 {
    let mut c = [0u32; 5];
    bins.iter().for_each(|b| c[b.class] += 1);
    (type_bits & 0xF000_0000) | shift | (c[4] << 4) | (c[3] << 5) | (c[2] << 7) | (c[1] << 11) | (c[0] << 17)
}

fn size_units(n: usize) -> u32 {
    (n.div_ceil(ALIGN) * ALIGN).div_ceil(4096).min(0xFFFF) as u32
}

/// Shrinks one .ytd held in memory. The result is re-read and checked before it is returned.
pub fn shrink(buf: &[u8], opts: &Options, progress: &dyn Fn(u8)) -> Result<Shrunk, String> {
    let max_inflated = (GIB as u64).max(opts.max_input.saturating_mul(2));
    let h = parse_header(buf, max_inflated)?;
    let d = inflate(&buf[16..], h.sys + h.gfx)?;
    progress(10);
    let (textures, pages_info) = parse_body(&h, &d)?;
    let gfx = &d[h.sys..];
    let count = textures.len();

    let mut outs = Vec::with_capacity(count);
    for (i, t) in textures.iter().enumerate() {
        outs.push(shrink_texture(t, gfx, opts));
        progress((10 + 60 * (i + 1) / count) as u8);
    }
    let resized = outs.iter().filter(|o| o.resized).count();
    let resampled = outs.iter().filter(|o| o.resampled).count();
    let alpha = outs.iter().filter(|o| o.alpha_removed).count();
    let skipped = outs.iter().filter(|o| o.skipped).count();

    // The size field in each texture record must cover its data and should not exceed it.
    let old_units: Vec<u32> = textures.iter().map(|t| (u32_at(&d, t.at + 0x40) >> 12) & 0xFFFF).collect();
    let changed: Vec<bool> = textures.iter().zip(&outs).map(|(t, o)| o.data.len() != t.len || o.code != t.code).collect();
    let fix: Vec<bool> = (0..count).map(|i| changed[i] || old_units[i] > size_units(outs[i].data.len())).collect();
    let repaired = (0..count).filter(|&i| fix[i] && !changed[i]).count();
    if resized == 0 && alpha == 0 && repaired == 0 {
        let extra = if skipped > 0 { format!(", {skipped} could not be resized") } else { String::new() };
        return Err(format!("Nothing to change with these settings{extra}"));
    }

    let same_layout = !changed.contains(&true)
        && textures.iter().enumerate().all(|(i, t)| {
            let units = if fix[i] { size_units(outs[i].data.len()) } else { old_units[i] };
            h.gfx_pages
                .iter()
                .any(|p| t.off >= p.start && t.off < p.start + p.size && t.off + units as usize * 4096 <= p.start + p.size)
        });
    let mut offsets: Vec<usize> = textures.iter().map(|t| t.off).collect();
    let (total, page_count, gfx_flags) = if same_layout {
        (h.gfx, h.gfx_pages.len(), h.gfx_flags)
    } else {
        let sizes: Vec<usize> = outs.iter().map(|o| o.data.len().div_ceil(ALIGN) * ALIGN).collect();
        let plan = plan_pages(&sizes).ok_or(UNSUPPORTED)?;
        for b in &plan.bins {
            for &(i, off, _) in &b.items {
                offsets[i] = b.start + off;
            }
        }
        (plan.total, plan.bins.len(), encode_flags(h.gfx_flags, plan.shift, &plan.bins))
    };

    let mut new_gfx = vec![0u8; total];
    for (o, &at) in outs.iter().zip(&offsets) {
        new_gfx.get_mut(at..at + o.data.len()).ok_or(UNSUPPORTED)?.copy_from_slice(&o.data);
    }

    // Refuse files holding other pointers into texture data: moving it would break them.
    let own: HashSet<usize> = textures.iter().map(|t| t.at + 0x70).collect();
    let strings: Vec<(usize, usize)> = textures
        .iter()
        .filter_map(|t| {
            let p = u32_at(&d, t.at + 0x28) as u64;
            (p >> 28 == 5).then(|| (p - SYS_BASE) as usize).filter(|&s| s < h.sys).map(|s| (s, s + t.name_len + 1))
        })
        .collect();
    for o in (0..h.sys.saturating_sub(7)).step_by(8) {
        let lo = u32_at(&d, o) as u64;
        if own.contains(&o) || u32_at(&d, o + 4) != 0 || lo >> 28 != 6 {
            continue;
        }
        let rel = (lo - GFX_BASE) as usize;
        // Name strings live here too, and text such as "ch_a" can look like a pointer.
        if rel >= h.gfx || !rel.is_multiple_of(ALIGN) || strings.iter().any(|&(a, b)| o < b && o + 8 > a) {
            continue;
        }
        return Err("Has extra references to its texture data".into());
    }

    let mut sys = d[..h.sys].to_vec();
    for (i, (t, o)) in textures.iter().zip(&outs).enumerate() {
        put16(&mut sys, t.at + 0x50, o.w as u16);
        put16(&mut sys, t.at + 0x52, o.h as u16);
        put16(&mut sys, t.at + 0x56, o.stride as u16);
        put32(&mut sys, t.at + 0x58, o.code);
        sys[t.at + 0x5D] = o.levels as u8;
        put32(&mut sys, t.at + 0x70, (GFX_BASE as usize + offsets[i]) as u32);
        put32(&mut sys, t.at + 0x74, 0);
        if fix[i] {
            let v = (u32_at(&sys, t.at + 0x40) & 0xF000_0FFF) | (size_units(o.data.len()) << 12);
            put32(&mut sys, t.at + 0x40, v);
        }
    }
    sys[pages_info + 9] = page_count as u8;

    let mut head = b"RSC7".to_vec();
    head.extend(h.version.to_le_bytes());
    head.extend(h.sys_flags.to_le_bytes());
    head.extend(gfx_flags.to_le_bytes());
    progress(75);
    let bytes = deflate(&sys, &new_gfx, head)?;
    progress(90);
    if bytes.len() >= buf.len() {
        return Err("Already as small as it gets with these settings".into());
    }
    drop(new_gfx);

    // Re-read what was written and compare it with what was intended.
    let fail = |what: &str| format!("Could not be rebuilt safely ({what}), original kept");
    let h2 = parse_header(&bytes, max_inflated).map_err(|_| fail("header"))?;
    if h2.gfx_pages.len() != page_count || h2.gfx_flags >> 28 != h.gfx_flags >> 28 {
        return Err(fail("pages"));
    }
    let d2 = inflate(&bytes[16..], h2.sys + h2.gfx).map_err(|_| fail("inflate"))?;
    let (back, _) = parse_body(&h2, &d2).map_err(|_| fail("reparse"))?;
    if back.len() != count || h2.sys != h.sys {
        return Err(fail("texture count"));
    }
    let mut patched: HashSet<usize> = HashSet::from([pages_info + 9]);
    for (i, (t, o)) in textures.iter().zip(&outs).enumerate() {
        let r = &back[i];
        if r.name != t.name || r.code != o.code || r.w != o.w || r.h != o.h || r.stride != o.stride || r.levels != o.levels {
            return Err(fail("texture header"));
        }
        if r.off != offsets[i] || r.off % ALIGN != 0 || r.len != o.data.len() || d2[h2.sys + r.off..h2.sys + r.off + r.len] != o.data[..] {
            return Err(fail("pixel data"));
        }
        patched.extend((0x50..0x5E).chain(0x70..0x78).map(|x| t.at + x));
        if fix[i] {
            patched.extend((0x40..0x44).map(|x| t.at + x));
        }
    }
    if (0..h.sys).any(|i| d2[i] != d[i] && !patched.contains(&i)) {
        return Err(fail("unexpected change"));
    }
    progress(100);

    let mut parts = Vec::new();
    if resized > 0 {
        parts.push(format!("resized {resized} of {count}"));
    }
    if resampled > 0 {
        parts.push(format!("{resampled} re-encoded"));
    }
    if alpha > 0 {
        parts.push(format!("{alpha} alpha removed"));
    }
    if repaired > 0 {
        parts.push(format!("{repaired} size fields fixed"));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} could not be resized"));
    }
    let mb = |n: usize| format!("{:.1} MB", n as f64 / 1_048_576.0);
    parts.push(format!("texture memory {} to {}", mb(h.gfx), mb(total)));
    Ok(Shrunk { bytes, note: parts.join(", ") })
}
