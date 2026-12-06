'use strict';
const zlib = require('zlib');
const fs = require('fs');
const { canResample, downscale, levelBytes } = require('./resample');
const { promisify } = require('util');
const inflateRawAsync = promisify(zlib.inflateRaw);
const deflateRawAsync = promisify(zlib.deflateRaw);

const SYS_BASE = 0x50000000;
const GFX_BASE = 0x60000000;
const ALIGN = 16;
const MAX_GFX_PAGES = 64;
const MAX_INPUT = 512 * 1048576;
const MAX_INFLATED = 1024 * 1048576;
const GB = 1073741824;
const INPUT_CHOICES = { '512mb': 512 * 1048576, '2gb': 2 * GB, '10gb': 10 * GB };

const PAGE_LIMITS = [127, 63, 15, 3, 1];

const FMT = {
  A8R8G8B8: 21, X8R8G8B8: 22, A1R5G5B5: 25, A8: 28, A8B8G8R8: 32, L8: 50,
  DXT1: 0x31545844, DXT3: 0x33545844, DXT5: 0x35545844, ATI1: 0x31495441, ATI2: 0x32495441, BC7: 0x20374342
};
const BLOCK_FORMATS = new Set([FMT.DXT1, FMT.DXT3, FMT.DXT5, FMT.ATI1, FMT.ATI2, FMT.BC7]);
const KNOWN_FORMATS = new Set(Object.values(FMT));

function decodeFlags(f) {
  const unit = 0x200 * 2 ** (f & 0xF);
  const counts = [(f >>> 4) & 1, (f >>> 5) & 3, (f >>> 7) & 15, (f >>> 11) & 63, (f >>> 17) & 127, (f >>> 24) & 1, (f >>> 25) & 1, (f >>> 26) & 1, (f >>> 27) & 1];
  const pages = []; let off = 0;
  for (let i = 0; i < 9; i++) {
    const size = unit * 2 ** (8 - i);
    for (let c = 0; c < counts[i]; c++) { pages.push({ start: off, size }); off += size; }
  }
  return { total: off, pages };
}
function encodeFlags(typeBits, ss, c) {
  return ((typeBits & 0xF0000000) | ss | (c[4] << 4) | (c[3] << 5) | (c[2] << 7) | (c[1] << 11) | (c[0] << 17)) >>> 0;
}

function readName(d, ptr) {
  if (!ptr || ptr >>> 28 !== 5) return '';
  let o = ptr - SYS_BASE, s = '';
  if (o < 0 || o >= d.length) return '';
  while (o < d.length && d[o] && s.length < 256) s += String.fromCharCode(d[o++]);
  return s;
}
const chain = (stride, height, levels) => { const out = []; let len = stride * height; for (let i = 0; i < levels; i++) { out.push(len); len = Math.floor(len / 4); } return out; };
const sum = a => a.reduce((x, y) => x + y, 0);

function parseHeader(buf, maxInflated) {
  if (buf.length < 32) return { reason: 'ytd unsupported' };
  const magic = buf.toString('latin1', 0, 4);
  if (magic === 'RSC8') return { reason: 'ytd gen9' };
  if (magic !== 'RSC7') return { reason: 'ytd unsupported' };
  const version = buf.readUInt32LE(4), sysFlags = buf.readUInt32LE(8), gfxFlags = buf.readUInt32LE(12);
  const sys = decodeFlags(sysFlags), gfx = decodeFlags(gfxFlags);
  if (!sys.total || !gfx.total || sys.total + gfx.total > (maxInflated || MAX_INFLATED)) return { reason: 'ytd unsupported' };
  return { version, sysFlags, gfxFlags, sys, gfx };
}

function parseBody(h, d) {
  const sysSize = h.sys.total, gfxSize = h.gfx.total;
  if (d.length !== sysSize + gfxSize) return { reason: 'ytd unsupported' };
  const u64 = o => d.readUInt32LE(o + 4) === 0 ? d.readUInt32LE(o) : -1;
  const sysOff = p => (p >>> 28 === 5 && p - SYS_BASE >= 0 && p - SYS_BASE < sysSize) ? p - SYS_BASE : -1;

  const pagesInfo = sysOff(u64(0x08));
  const texList = sysOff(u64(0x30)), count = d.readUInt16LE(0x38);
  if (pagesInfo < 0 || pagesInfo + 16 > sysSize || texList < 0 || !count || count > 4096) return { reason: 'ytd unsupported' };
  if (d[pagesInfo + 9] !== h.gfx.pages.length) return { reason: 'ytd unsupported' };
  if (texList + count * 8 > sysSize) return { reason: 'ytd unsupported' };

  const textures = [];
  for (let i = 0; i < count; i++) {
    const tp = sysOff(u64(texList + i * 8));
    if (tp < 0 || tp + 0x90 > sysSize) return { reason: 'ytd unsupported' };
    const t = {
      i, at: tp, name: readName(d, u64(tp + 0x28)),
      w: d.readUInt16LE(tp + 0x50), h: d.readUInt16LE(tp + 0x52), depth: d.readUInt16LE(tp + 0x54), stride: d.readUInt16LE(tp + 0x56),
      fmt: d.readUInt32LE(tp + 0x58), levels: d[tp + 0x5D]
    };
    const dp = u64(tp + 0x70);
    if (dp < 0 || dp >>> 28 !== 6) return { reason: 'ytd unsupported' };
    t.off = dp - GFX_BASE;
    if (t.depth !== 1 || !t.w || !t.h || !t.stride || !t.levels || t.levels > 16 || t.off < 0 || t.off >= gfxSize) return { reason: 'ytd unsupported' };
    t.sizes = chain(t.stride, t.h, t.levels);
    t.len = sum(t.sizes);
    if (t.off + t.len > gfxSize) return { reason: 'ytd unsupported' };
    textures.push(t);
  }
  const byOff = textures.slice().sort((a, b) => a.off - b.off);
  for (let i = 0; i < byOff.length; i++) {
    const t = byOff[i];
    if (i && byOff[i - 1].off + byOff[i - 1].len > t.off) return { reason: 'ytd unsupported' };
    const pg = h.gfx.pages.find(p => t.off >= p.start && t.off < p.start + p.size);
    if (!pg || t.off + t.len > pg.start + pg.size) return { reason: 'ytd unsupported' };
  }
  return { textures, pagesInfo };
}

const NORMAL_TOKENS = new Set(['n', 'nm', 'nrm', 'normal', 'nmap', 'bump']);
const SPEC_TOKENS = new Set(['s', 'sp', 'spec', 'specular']);
function isNormalOrSpec(name) {
  for (const tok of name.toLowerCase().split(/[^a-z0-9]+/)) {
    if (!tok) continue;
    if (NORMAL_TOKENS.has(tok) || SPEC_TOKENS.has(tok) || /^[ns]\d+$/.test(tok)) return true;
  }
  return false;
}
const CAPS = [64, 128, 256, 512, 1024, 2048, 4096];
const capOf = (v, dflt) => v === 'keep' ? Infinity : (CAPS.includes(Number(v)) ? Number(v) : dflt);
function normalizeTags(v) {
  const list = Array.isArray(v) ? v : String(v == null ? '' : v).split(',');
  const out = [];
  for (const t of list) {
    const tag = String(t).toLowerCase().trim().slice(0, 32);
    if (tag && !out.includes(tag) && out.length < 32) out.push(tag);
  }
  return out;
}
const RULE_SIZES = [4096, 2048, 1024, 512, 256, 128];
function normalizeRules(r) {
  const out = {};
  for (const s of RULE_SIZES) {
    const v = r && r[s];
    out[s] = CAPS.includes(Number(v)) && Number(v) < s ? Number(v) : 'keep';
  }
  return out;
}
function normalizeCustom(c) {
  const size = Math.round(Number(c && c.size)), target = Number(c && c.target);
  return size >= 16 && size <= 16384 && CAPS.includes(target) && target < size ? { size, target } : null;
}
function sizeRuleCap(o, dim) {
  let c = o.rules[dim] && o.rules[dim] !== 'keep' ? o.rules[dim] : Infinity;
  if (o.custom && o.custom.size === dim) c = Math.min(c, o.custom.target);
  return c;
}
function normalizeOptions(o) {
  o = o || {};
  const max = CAPS.includes(Number(o.max)) ? Number(o.max) : Infinity;
  const pick = v => (v === 'keep' || CAPS.includes(Number(v))) ? (v === 'keep' ? 'keep' : Number(v)) : 'main';
  return {
    max,
    rules: normalizeRules(o.rules),
    custom: normalizeCustom(o.custom),
    normal: pick(o.normal),
    liveries: pick(o.liveries),
    liveryTags: normalizeTags(o.liveryTags != null ? o.liveryTags : (o.liveryText == null ? ['sign'] : o.liveryText)),
    maxInput: INPUT_CHOICES[o.maxFile] || MAX_INPUT,
    maxInflated: Math.max(MAX_INFLATED, (INPUT_CHOICES[o.maxFile] || MAX_INPUT) * 2),
    alpha: o.alpha === 'exact' || o.alpha === 'near' ? o.alpha : 'off'
  };
}
function capFor(name, o, dim) {
  const lower = name.toLowerCase();
  let c = sizeRuleCap(o, dim || 0);
  if (o.liveryTags && o.liveryTags.some(t => lower.includes(t))) { if (o.liveries !== 'main') c = capOf(o.liveries, c); }
  else if (isNormalOrSpec(name) && o.normal !== 'main') c = Math.min(c, capOf(o.normal, c));
  return Math.min(c, o.max);
}

const rgb565 = c => [((c >> 11) & 31) * 255 / 31 | 0, ((c >> 5) & 63) * 255 / 63 | 0, (c & 31) * 255 / 31 | 0];
function blockColors(c0, c1, idx4, fourColour) {
  const a = rgb565(c0), b = rgb565(c1), pal = [a, b];
  if (fourColour) { pal.push(a.map((v, i) => ((2 * v + b[i]) / 3) | 0), a.map((v, i) => ((v + 2 * b[i]) / 3) | 0)); }
  else { pal.push(a.map((v, i) => ((v + b[i]) / 2) | 0), [0, 0, 0]); }
  const out = [];
  for (let p = 0; p < 16; p++) out.push(pal[(idx4 >>> (2 * p)) & 3].join());
  return out;
}
function toDxt1(data, fmt, minAlpha) {
  if (data.length % 16) return null;
  const n = data.length / 16, out = Buffer.alloc(n * 8), pal = new Array(8);
  for (let b = 0; b < n; b++) {
    const o = b * 16;
    if (fmt === FMT.DXT5) {
      const a0 = data[o], a1 = data[o + 1];
      if (a0 > a1) { pal[0] = a0; pal[1] = a1; for (let i = 2; i < 8; i++) pal[i] = ((8 - i) * a0 + (i - 1) * a1) / 7 | 0; }
      else { pal[0] = a0; pal[1] = a1; for (let i = 2; i < 6; i++) pal[i] = ((6 - i) * a0 + (i - 1) * a1) / 5 | 0; pal[6] = 0; pal[7] = 255; }
      for (const base of [o + 2, o + 5]) {
        const v = data[base] | (data[base + 1] << 8) | (data[base + 2] << 16);
        for (let k = 0; k < 8; k++) if (pal[(v >> (3 * k)) & 7] < minAlpha) return null;
      }
    } else {
      for (let k = 0; k < 8; k++) { const v = data[o + k]; if ((v & 15) * 17 < minAlpha || (v >> 4) * 17 < minAlpha) return null; }
    }
    let c0 = data.readUInt16LE(o + 8), c1 = data.readUInt16LE(o + 10), idx = data.readUInt32LE(o + 12);
    if (c0 === c1) idx = 0;
    else if (c0 < c1) { const t = c0; c0 = c1; c1 = t; idx = (idx ^ 0x55555555) >>> 0; }
    out.writeUInt16LE(c0, b * 8); out.writeUInt16LE(c1, b * 8 + 2); out.writeUInt32LE(idx, b * 8 + 4);
    const was = blockColors(data.readUInt16LE(o + 8), data.readUInt16LE(o + 10), data.readUInt32LE(o + 12), true);
    const now = blockColors(c0, c1, idx, c0 > c1);
    for (let p = 0; p < 16; p++) if (was[p] !== now[p]) return null;
  }
  return out;
}

const reachOf = sz => Math.ceil(sz / 4096) * 4096;
const pageNeed = p => p.items.reduce((m, it) => Math.max(m, it.off + reachOf(it.sz)), p.used);
function packInto(sizes, S) {
  const order = sizes.map((_, i) => i).sort((a, b) => sizes[b] - sizes[a] || a - b);
  const pages = [];
  for (const i of order) {
    const sz = sizes[i];
    const reach = reachOf(sz);
    let page = pages.find(p => p.used + reach <= p.cap);
    if (!page) {
      const j = S.findIndex(x => x >= reach);
      if (j < 0) return null;
      page = { cap: S[j], used: 0, items: [] }; pages.push(page);
    }
    page.items.push({ i, off: page.used, sz }); page.used += sz;
  }
  for (const p of pages) { p.j = S.findIndex(x => x >= pageNeed(p)); p.cap = S[p.j]; }
  for (;;) {
    const counts = [0, 0, 0, 0, 0]; for (const p of pages) counts[p.j]++;
    const bad = counts.findIndex((c, j) => c > PAGE_LIMITS[j]);
    if (bad < 0) break;
    if (bad === 4) return null;
    const same = pages.filter(p => p.j === bad).sort((a, b) => a.used - b.used), a = same[0], b = same[1];
    for (const it of b.items) a.items.push({ i: it.i, off: it.off + a.used, sz: it.sz });
    a.used += b.used; a.j = S.findIndex(x => x >= pageNeed(a)); a.cap = S[a.j];
    if (a.j < 0) return null;
    pages.splice(pages.indexOf(b), 1);
  }
  return { pages, total: sum(pages.map(p => p.cap)) };
}
function planPages(sizes) {
  const biggest = Math.max(...sizes);
  let best = null;
  for (let ss = 0; ss <= 15; ss++) {
    const unit = 0x200 * 2 ** ss, S = [16, 32, 64, 128, 256].map(m => unit * m);
    if (S[4] < reachOf(biggest)) continue;
    const r = packInto(sizes, S);
    if (!r || r.pages.length > MAX_GFX_PAGES) continue;
    if (!best || r.total < best.total || (r.total === best.total && r.pages.length < best.pages.length)) best = Object.assign(r, { ss, S });
  }
  if (!best) return null;
  best.pages.sort((a, b) => b.j - a.j);
  const counts = [0, 0, 0, 0, 0]; let start = 0;
  for (const p of best.pages) { counts[p.j]++; p.start = start; start += p.cap; }
  best.counts = counts;
  return best;
}

const alignUp = n => Math.ceil(n / ALIGN) * ALIGN;

async function shrinkBuffer(buf, rawOpts, onProgress) {
  const prog = p => { if (onProgress) onProgress(p); };
  const opts = normalizeOptions(rawOpts);
  const h = parseHeader(buf, opts.maxInflated);
  if (h.reason) return { ok: false, reason: h.reason };

  let d;
  try { d = await inflateRawAsync(buf.subarray(16)); } catch (_) { return { ok: false, reason: 'ytd unsupported' }; }
  prog(15);
  const body = parseBody(h, d);
  if (body.reason) return { ok: false, reason: body.reason };
  const { textures, pagesInfo } = body;
  const sysSize = h.sys.total, gfxOld = d.subarray(sysSize);

  let resized = 0, noMips = 0, converted = 0;
  const minAlpha = opts.alpha === 'exact' ? 255 : opts.alpha === 'near' ? 240 : 0;
  for (const t of textures) {
    t.nw = t.w; t.nh = t.h; t.nstride = t.stride; t.nlevels = t.levels; t.drop = 0; t.nfmt = t.fmt; t.resample = null;
    const cap = capFor(t.name, opts, Math.max(t.w, t.h)), block = BLOCK_FORMATS.has(t.fmt), minDim = block ? 4 : 1;
    if (KNOWN_FORMATS.has(t.fmt) && Math.max(t.w, t.h) > cap) {
      while (Math.max(t.nw, t.nh) > cap) {
        const w2 = t.nw / 2, h2 = t.nh / 2, s2 = t.nstride / 2;
        const okDims = Number.isInteger(w2) && Number.isInteger(h2) && Number.isInteger(s2) && w2 >= minDim && h2 >= minDim && (!block || (w2 % 4 === 0 && h2 % 4 === 0));
        if (t.nlevels < 2 || !okDims) break;
        t.nw = w2; t.nh = h2; t.nstride = s2; t.nlevels--; t.drop++;
      }
      // No spare mip levels left (e.g. a 1024x1024 texture with 1 mip): shrink the pixels themselves.
      if (t.nlevels === 1 && Math.max(t.nw, t.nh) > cap && canResample(t.fmt) && t.nstride * t.nh === levelBytes(t.fmt, t.nw, t.nh)) {
        let w2 = t.nw, h2 = t.nh, s2 = t.nstride, n = 0;
        while (Math.max(w2, h2) > cap) {
          const wn = w2 / 2, hn = h2 / 2, sn = s2 / 2;
          if (!(Number.isInteger(wn) && Number.isInteger(hn) && Number.isInteger(sn) && wn >= minDim && hn >= minDim && (!block || (wn % 4 === 0 && hn % 4 === 0)))) break;
          w2 = wn; h2 = hn; s2 = sn; n++;
        }
        if (n) { t.resample = { halves: n, w: t.nw, h: t.nh }; t.nw = w2; t.nh = h2; t.nstride = s2; }
      }
      if (t.drop || t.resample) resized++;
      else if (t.levels < 2) noMips++;
    }
    t.data = gfxOld.subarray(t.off + sum(t.sizes.slice(0, t.drop)), t.off + t.len);
    if (t.resample) t.data = downscale(t.data, t.fmt, t.resample.w, t.resample.h, t.resample.halves);
    if (minAlpha && (t.fmt === FMT.DXT5 || t.fmt === FMT.DXT3) && t.nstride % 2 === 0
        && chain(t.nstride, t.nh, t.nlevels).every(n => n % 16 === 0)) {
      const c = toDxt1(t.data, t.fmt, minAlpha);
      if (c) { t.data = c; t.nfmt = FMT.DXT1; t.nstride /= 2; converted++; }
    }
    if (t.data.length !== sum(chain(t.nstride, t.nh, t.nlevels))) return { ok: false, reason: 'ytd unsupported' };
    prog(15 + Math.round(15 * (t.i + 1) / textures.length));
  }
  let repaired = 0;
  for (const t of textures) {
    t.units = (d.readUInt32LE(t.at + 0x40) >>> 12) & 0xFFFF; t.newUnits = sizeUnits(t.data.length);
    const changed = t.data.length !== t.len || t.nfmt !== t.fmt;
    t.fixSize = changed || t.units > t.newUnits;
    if (t.fixSize && !changed) repaired++;
  }
  if (!resized && !converted && !repaired) return { ok: false, reason: 'ytd nothing to resize', detail: noMips ? noMips + ' without mip levels' : '' };
  prog(30);

  const sizes = textures.map(t => alignUp(t.data.length));
  let sameLayout = textures.every(t => t.data.length === t.len && t.nfmt === t.fmt && t.nw === t.w && t.nh === t.h && t.nlevels === t.levels);
  if (sameLayout) {
    for (const t of textures) {
      const pg = h.gfx.pages.find(p => t.off >= p.start && t.off < p.start + p.size);
      if (!pg || t.off + (t.fixSize ? t.newUnits : t.units) * 4096 > pg.start + pg.size) { sameLayout = false; break; }
    }
  }
  const plan = sameLayout ? { pages: h.gfx.pages, total: h.gfx.total } : planPages(sizes);
  if (!plan) return { ok: false, reason: 'ytd unsupported' };
  if (sameLayout) for (const t of textures) t.noff = t.off;
  else for (const p of plan.pages) for (const it of p.items) { textures[it.i].noff = p.start + it.off; }

  const gfxNew = Buffer.alloc(plan.total);
  for (const t of textures) t.data.copy(gfxNew, t.noff);
  const own = new Set(textures.map(t => t.at + 0x70));
  for (let o = 0; o + 8 <= sysSize; o += 8) {
    if (own.has(o) || d.readUInt32LE(o + 4) !== 0) continue;
    const lo = d.readUInt32LE(o);
    if (lo >>> 28 === 6 && lo - GFX_BASE < gfxOld.length) return { ok: false, reason: 'ytd stray pointer', detail: 'system offset 0x' + o.toString(16) };
  }
  const sysNew = Buffer.from(d.subarray(0, sysSize));
  for (const t of textures) {
    sysNew.writeUInt16LE(t.nw, t.at + 0x50); sysNew.writeUInt16LE(t.nh, t.at + 0x52);
    sysNew.writeUInt16LE(t.nstride, t.at + 0x56); sysNew.writeUInt32LE(t.nfmt, t.at + 0x58); sysNew[t.at + 0x5D] = t.nlevels;
    sysNew.writeUInt32LE(GFX_BASE + t.noff, t.at + 0x70); sysNew.writeUInt32LE(0, t.at + 0x74);
    if (t.fixSize) sysNew.writeUInt32LE(((sysNew.readUInt32LE(t.at + 0x40) & 0xF0000FFF) | (t.newUnits << 12)) >>> 0, t.at + 0x40);
  }
  sysNew[pagesInfo + 9] = plan.pages.length;
  const newGfxFlags = sameLayout ? h.gfxFlags : encodeFlags(h.gfxFlags, plan.ss, plan.counts);

  const packed = await deflateRawAsync(Buffer.concat([sysNew, gfxNew]), { level: 9, memLevel: 9 });
  prog(85);
  const head = Buffer.alloc(16);
  head.write('RSC7', 0, 'latin1'); head.writeUInt32LE(h.version, 4); head.writeUInt32LE(h.sysFlags, 8); head.writeUInt32LE(newGfxFlags, 12);
  const out = Buffer.concat([head, packed]);
  if (out.length >= buf.length) return { ok: false, reason: 'not smaller' };

  const bad = await verify(out, buf, textures, plan.pages.length, opts);
  if (bad) return { ok: false, reason: 'ytd verify failed', detail: bad };
  prog(95);

  const parts = [];
  if (resized) parts.push('resized ' + resized);
  if (converted) parts.push(converted + ' alpha removed');
  let note = parts.join(', ') + ' of ' + textures.length + ' textures';
  if (repaired) note += ', ' + repaired + ' size fields fixed';
  if (noMips) note += ', ' + noMips + ' unresizable kept';
  return { ok: true, buffer: out, note, stats: { textures: textures.length, resized, converted, noMips, gfxBefore: h.gfx.total, gfxAfter: plan.total, pages: plan.pages.length } };
}

async function verify(out, src, textures, pageCount, opts) {
  const h = parseHeader(out, opts && opts.maxInflated); if (h.reason) return 'header';
  if (h.sysFlags !== src.readUInt32LE(8) || h.version !== src.readUInt32LE(4)) return 'system flags changed';
  if (h.gfx.pages.length !== pageCount) return 'page count';
  if ((h.gfxFlags >>> 28) !== (src.readUInt32LE(12) >>> 28)) return 'resource type bits';
  let d; try { d = await inflateRawAsync(out.subarray(16)); } catch (_) { return 'inflate'; }
  const body = parseBody(h, d); if (body.reason) return 'reparse: ' + body.reason;
  if (body.textures.length !== textures.length) return 'texture count';
  const gfx = d.subarray(h.sys.total);
  const patched = new Set();
  for (const t of textures) {
    const r = body.textures[t.i];
    if (r.name !== t.name || r.fmt !== t.nfmt || r.w !== t.nw || r.h !== t.nh || r.stride !== t.nstride || r.levels !== t.nlevels) return 'header mismatch ' + t.name;
    if (r.len !== t.data.length || r.off !== t.noff) return 'size mismatch ' + t.name;
    if (!gfx.subarray(r.off, r.off + r.len).equals(t.data)) return 'pixel data mismatch ' + t.name;
    if (r.off % ALIGN) return 'alignment ' + t.name;
    for (let o = 0x50; o < 0x5E; o++) patched.add(t.at + o);
    for (let o = 0x70; o < 0x78; o++) patched.add(t.at + o);
    if (t.fixSize) {
      for (let o = 0x40; o < 0x44; o++) patched.add(t.at + o);
      if (((d.readUInt32LE(t.at + 0x40) >>> 12) & 0xFFFF) * 4096 < t.data.length) return 'size field ' + t.name;
    }
  }
  patched.add(body.pagesInfo + 9);
  const before = d.subarray(0, h.sys.total);
  const srcInfl = await inflateRawAsync(src.subarray(16)).catch(() => null);
  if (!srcInfl) return 'source inflate';
  for (let i = 0; i < before.length; i++) if (before[i] !== srcInfl[i] && !patched.has(i)) return 'unexpected system change at 0x' + i.toString(16);
  return '';
}

const sizeUnits = n => Math.min(0xFFFF, Math.ceil((Math.ceil(n / ALIGN) * ALIGN) / 4096));

function readBig(p, size) {
  if (size < 2 * GB - 1048576) return fs.readFileSync(p);
  const buf = Buffer.allocUnsafe(size), fd = fs.openSync(p, 'r');
  try {
    let got = 0;
    while (got < size) {
      const n = fs.readSync(fd, buf, got, Math.min(size - got, 256 * 1048576), got);
      if (!n) throw new Error('short read');
      got += n;
    }
  } finally { fs.closeSync(fd); }
  return buf;
}

async function shrinkFile(job, outPath) {
  const st = fs.statSync(job.inPath);
  const limit = normalizeOptions(job.ytd).maxInput;
  if (st.size > limit) return { ok: false, reason: 'too big' };
  const buf = readBig(job.inPath, st.size);
  const r = await shrinkBuffer(buf, job.ytd, job.onProgress);
  if (!r.ok) return r;
  fs.writeFileSync(outPath, r.buffer);
  return { ok: true, size: r.buffer.length, note: r.note, stats: r.stats };
}

module.exports = { encodeFlags, shrinkFile, shrinkBuffer, normalizeOptions, isNormalOrSpec, capFor, parseHeader, parseBody, decodeFlags, planPages };
