'use strict';

const DXT1 = 0x31545844, DXT3 = 0x33545844, DXT5 = 0x35545844;
const SUPPORTED = new Set([DXT1, DXT3, DXT5]);

const x5 = v => (v << 3) | (v >> 2);
const x6 = v => (v << 2) | (v >> 4);
const pack565 = (r, g, b) => ((((r * 31 + 127) / 255) | 0) << 11) | ((((g * 63 + 127) / 255) | 0) << 5) | (((b * 31 + 127) / 255) | 0);

function unpack565(v, out, o) { out[o] = x5(v >> 11); out[o + 1] = x6((v >> 5) & 63); out[o + 2] = x5(v & 31); }

function decodeLevel(buf, off, w, h, fmt) {
  const out = new Uint8Array(w * h * 4);
  const bw = w >> 2, bh = h >> 2, bs = fmt === DXT1 ? 8 : 16;
  const pal = new Uint8Array(16), al = new Uint8Array(8);
  for (let by = 0; by < bh; by++) for (let bx = 0; bx < bw; bx++) {
    const o = off + (by * bw + bx) * bs, co = fmt === DXT1 ? o : o + 8;
    const c0 = buf.readUInt16LE(co), c1 = buf.readUInt16LE(co + 2), idx = buf.readUInt32LE(co + 4);
    unpack565(c0, pal, 0); unpack565(c1, pal, 4); pal[3] = pal[7] = 255;
    if (c0 > c1 || fmt !== DXT1) {
      for (let k = 0; k < 3; k++) { pal[8 + k] = ((2 * pal[k] + pal[4 + k]) / 3) | 0; pal[12 + k] = ((pal[k] + 2 * pal[4 + k]) / 3) | 0; }
      pal[11] = pal[15] = 255;
    } else {
      for (let k = 0; k < 3; k++) { pal[8 + k] = ((pal[k] + pal[4 + k]) / 2) | 0; pal[12 + k] = 0; }
      pal[11] = 255; pal[15] = 0;
    }
    let alpha5 = null;
    if (fmt === DXT5) {
      const a0 = buf[o], a1 = buf[o + 1];
      al[0] = a0; al[1] = a1;
      if (a0 > a1) for (let i = 2; i < 8; i++) al[i] = ((8 - i) * a0 + (i - 1) * a1) / 7 | 0;
      else { for (let i = 2; i < 6; i++) al[i] = ((6 - i) * a0 + (i - 1) * a1) / 5 | 0; al[6] = 0; al[7] = 255; }
      alpha5 = [buf[o + 2] | (buf[o + 3] << 8) | (buf[o + 4] << 16), buf[o + 5] | (buf[o + 6] << 8) | (buf[o + 7] << 16)];
    }
    for (let p = 0; p < 16; p++) {
      const c = (idx >>> (2 * p)) & 3, di = ((by * 4 + (p >> 2)) * w + bx * 4 + (p & 3)) * 4;
      out[di] = pal[c * 4]; out[di + 1] = pal[c * 4 + 1]; out[di + 2] = pal[c * 4 + 2];
      if (fmt === DXT1) out[di + 3] = pal[c * 4 + 3];
      else if (fmt === DXT3) { const nib = (buf[o + (p >> 1)] >> ((p & 1) * 4)) & 15; out[di + 3] = nib * 17; }
      else out[di + 3] = al[(alpha5[p >> 3] >> (3 * (p & 7))) & 7];
    }
  }
  return out;
}

function buildPalette(rgba, n) {
  const cnt = new Uint32Array(32768), sr = new Float64Array(32768), sg = new Float64Array(32768), sb = new Float64Array(32768);
  for (let i = 0; i < rgba.length; i += 4) {
    if (rgba[i + 3] < 128) continue;
    const k = ((rgba[i] >> 3) << 10) | ((rgba[i + 1] >> 3) << 5) | (rgba[i + 2] >> 3);
    cnt[k]++; sr[k] += rgba[i]; sg[k] += rgba[i + 1]; sb[k] += rgba[i + 2];
  }
  const bins = [];
  for (let k = 0; k < 32768; k++) if (cnt[k]) bins.push(k);
  if (!bins.length) return null;
  const chan = [k => k >> 10, k => (k >> 5) & 31, k => k & 31];
  const boxes = [bins];
  while (boxes.length < n) {
    let bi = -1, bAxis = 0, bRange = 0;
    for (let i = 0; i < boxes.length; i++) {
      const b = boxes[i]; if (b.length < 2) continue;
      for (let a = 0; a < 3; a++) {
        let lo = 31, hi = 0; for (const k of b) { const v = chan[a](k); if (v < lo) lo = v; if (v > hi) hi = v; }
        const range = (hi - lo) * (a === 1 ? 1.2 : 1);
        if (range > bRange) { bRange = range; bi = i; bAxis = a; }
      }
    }
    if (bi < 0) break;
    const b = boxes[bi]; b.sort((p, q) => chan[bAxis](p) - chan[bAxis](q) || p - q);
    let total = 0; for (const k of b) total += cnt[k];
    let acc = 0, cut = 0;
    for (; cut < b.length - 1; cut++) { acc += cnt[b[cut]]; if (acc * 2 >= total) break; }
    if (cut > b.length - 2) cut = b.length - 2;
    boxes.splice(bi, 1, b.slice(0, cut + 1), b.slice(cut + 1));
  }
  const pal = [];
  for (const b of boxes) {
    let c = 0, r = 0, g = 0, bl = 0;
    for (const k of b) { c += cnt[k]; r += sr[k]; g += sg[k]; bl += sb[k]; }
    if (c) pal.push([Math.round(r / c), Math.round(g / c), Math.round(bl / c)]);
  }
  return pal;
}
function makeMapper(pal) {
  const lut = new Int16Array(32768).fill(-1);
  return (r, g, b) => {
    const k = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
    let best = lut[k];
    if (best < 0) {
      const cr = (r & 0xF8) | 4, cg = (g & 0xF8) | 4, cb = (b & 0xF8) | 4;
      let bd = Infinity; best = 0;
      for (let i = 0; i < pal.length; i++) {
        const dr = pal[i][0] - cr, dg = pal[i][1] - cg, db = pal[i][2] - cb, d = dr * dr * 3 + dg * dg * 4 + db * db * 2;
        if (d < bd) { bd = d; best = i; }
      }
      lut[k] = best;
    }
    return pal[best];
  };
}

const px = new Uint8Array(64), pr = new Uint8Array(16);
function encodeColor(out, o, dxt1) {
  let transparent = false;
  if (dxt1) for (let p = 0; p < 16; p++) if (px[p * 4 + 3] < 128) { transparent = true; break; }
  let n = 0, mr = 0, mg = 0, mb = 0;
  for (let p = 0; p < 16; p++) { if (transparent && px[p * 4 + 3] < 128) continue; n++; mr += px[p * 4]; mg += px[p * 4 + 1]; mb += px[p * 4 + 2]; }
  if (!n) { out.writeUInt16LE(0, o); out.writeUInt16LE(0, o + 2); out.writeUInt32LE(0xFFFFFFFF, o + 4); return; }
  mr /= n; mg /= n; mb /= n;
  let cxx = 0, cxy = 0, cxz = 0, cyy = 0, cyz = 0, czz = 0;
  for (let p = 0; p < 16; p++) {
    if (transparent && px[p * 4 + 3] < 128) continue;
    const r = px[p * 4] - mr, g = px[p * 4 + 1] - mg, b = px[p * 4 + 2] - mb;
    cxx += r * r; cxy += r * g; cxz += r * b; cyy += g * g; cyz += g * b; czz += b * b;
  }
  let vr = 1, vg = 1, vb = 1;
  for (let it = 0; it < 6; it++) {
    const r = cxx * vr + cxy * vg + cxz * vb, g = cxy * vr + cyy * vg + cyz * vb, b = cxz * vr + cyz * vg + czz * vb;
    const m = Math.max(Math.abs(r), Math.abs(g), Math.abs(b)) || 1; vr = r / m; vg = g / m; vb = b / m;
  }
  let tmin = Infinity, tmax = -Infinity, imin = 0, imax = 0;
  for (let p = 0; p < 16; p++) {
    if (transparent && px[p * 4 + 3] < 128) continue;
    const t = (px[p * 4] - mr) * vr + (px[p * 4 + 1] - mg) * vg + (px[p * 4 + 2] - mb) * vb;
    if (t < tmin) { tmin = t; imin = p; } if (t > tmax) { tmax = t; imax = p; }
  }
  let c0 = pack565(px[imax * 4], px[imax * 4 + 1], px[imax * 4 + 2]), c1 = pack565(px[imin * 4], px[imin * 4 + 1], px[imin * 4 + 2]);
  if (transparent ? c0 > c1 : c0 < c1) { const t = c0; c0 = c1; c1 = t; }
  if (c0 === c1) {
    const all = transparent ? 0xFFFFFFFF : 0; let idx = 0;
    if (transparent) for (let p = 0; p < 16; p++) idx |= (px[p * 4 + 3] < 128 ? 3 : 0) << (2 * p);
    out.writeUInt16LE(c0, o); out.writeUInt16LE(c1, o + 2); out.writeUInt32LE((transparent ? idx : all) >>> 0, o + 4); return;
  }
  unpack565(c0, pr, 0); unpack565(c1, pr, 4);
  const four = !transparent;
  const pl = [[pr[0], pr[1], pr[2]], [pr[4], pr[5], pr[6]], null, null];
  if (four) { pl[2] = [0, 1, 2].map(k => ((2 * pr[k] + pr[4 + k]) / 3) | 0); pl[3] = [0, 1, 2].map(k => ((pr[k] + 2 * pr[4 + k]) / 3) | 0); }
  else pl[2] = [0, 1, 2].map(k => ((pr[k] + pr[4 + k]) / 2) | 0);
  let idx = 0;
  for (let p = 0; p < 16; p++) {
    let best = 3;
    if (!(transparent && px[p * 4 + 3] < 128)) {
      let bd = Infinity; best = 0;
      for (let i = 0; i < (four ? 4 : 3); i++) {
        const dr = px[p * 4] - pl[i][0], dg = px[p * 4 + 1] - pl[i][1], db = px[p * 4 + 2] - pl[i][2], d = dr * dr + dg * dg + db * db;
        if (d < bd) { bd = d; best = i; }
      }
    }
    idx |= best << (2 * p);
  }
  out.writeUInt16LE(c0, o); out.writeUInt16LE(c1, o + 2); out.writeUInt32LE(idx >>> 0, o + 4);
}
const apal = new Uint8Array(8);
function encodeAlpha5(out, o) {
  let mn = 255, mx = 0;
  for (let p = 0; p < 16; p++) { const a = px[p * 4 + 3]; if (a < mn) mn = a; if (a > mx) mx = a; }
  out[o] = mx; out[o + 1] = mn;
  if (mn === mx) { for (let i = 2; i < 8; i++) out[o + i] = 0; return; }
  apal[0] = mx; apal[1] = mn; for (let i = 2; i < 8; i++) apal[i] = ((8 - i) * mx + (i - 1) * mn) / 7 | 0;
  let lo = 0, hi = 0;
  for (let p = 0; p < 16; p++) {
    const a = px[p * 4 + 3]; let best = 0, bd = 999;
    for (let i = 0; i < 8; i++) { const d = Math.abs(apal[i] - a); if (d < bd) { bd = d; best = i; } }
    if (p < 8) lo |= best << (3 * p); else hi |= best << (3 * (p - 8));
  }
  out[o + 2] = lo & 255; out[o + 3] = (lo >> 8) & 255; out[o + 4] = (lo >> 16) & 255;
  out[o + 5] = hi & 255; out[o + 6] = (hi >> 8) & 255; out[o + 7] = (hi >> 16) & 255;
}
function encodeAlpha3(out, o) {
  for (let i = 0; i < 8; i++) {
    const a = ((px[(2 * i) * 4 + 3] * 15 + 127) / 255) | 0, b = ((px[(2 * i + 1) * 4 + 3] * 15 + 127) / 255) | 0;
    out[o + i] = a | (b << 4);
  }
}
function encodeLevel(rgba, w, h, fmt, out, off, map) {
  const bw = w >> 2, bh = h >> 2, bs = fmt === DXT1 ? 8 : 16;
  for (let by = 0; by < bh; by++) for (let bx = 0; bx < bw; bx++) {
    for (let p = 0; p < 16; p++) {
      const si = ((by * 4 + (p >> 2)) * w + bx * 4 + (p & 3)) * 4;
      if (map && rgba[si + 3] >= 128) { const c = map(rgba[si], rgba[si + 1], rgba[si + 2]); px[p * 4] = c[0]; px[p * 4 + 1] = c[1]; px[p * 4 + 2] = c[2]; }
      else { px[p * 4] = rgba[si]; px[p * 4 + 1] = rgba[si + 1]; px[p * 4 + 2] = rgba[si + 2]; }
      px[p * 4 + 3] = rgba[si + 3];
    }
    const o = off + (by * bw + bx) * bs;
    if (fmt === DXT1) encodeColor(out, o, true);
    else { if (fmt === DXT5) encodeAlpha5(out, o); else encodeAlpha3(out, o); encodeColor(out, o + 8, false); }
  }
}

function psnrRgb(a, b) {
  let se = 0, n = 0;
  for (let i = 0; i < a.length; i += 4) { if (a[i + 3] < 128) continue; for (let k = 0; k < 3; k++) { const d = a[i + k] - b[i + k]; se += d * d; } n += 3; }
  if (!n || !se) return 99;
  return 10 * Math.log10(255 * 255 / (se / n));
}

function recompressTexture(t, colors) {
  const fmt = t.nfmt;
  if (!SUPPORTED.has(fmt) || !colors || t.nw < 16 || t.nh < 16) return null;
  const bs = fmt === DXT1 ? 8 : 16;
  const levels = []; let off = 0, w = t.nw, h = t.nh, len = t.nstride * t.nh;
  for (let i = 0; i < t.nlevels; i++) {
    const enc = w >= 4 && h >= 4;
    if (enc && len !== (w >> 2) * (h >> 2) * bs) return null;
    levels.push({ off, len, w, h, enc }); off += len; len = Math.floor(len / 4); w = Math.max(1, w >> 1); h = Math.max(1, h >> 1);
  }
  if (off !== t.data.length) return null;
  const base = decodeLevel(t.data, 0, t.nw, t.nh, fmt);
  const pal = buildPalette(base, colors);
  if (!pal) return null;
  const map = makeMapper(pal), out = Buffer.from(t.data);
  for (let i = 0; i < levels.length; i++) {
    const L = levels[i]; if (!L.enc) continue;
    const rgba = i === 0 ? base : decodeLevel(t.data, L.off, L.w, L.h, fmt);
    encodeLevel(rgba, L.w, L.h, fmt, out, L.off, map);
  }
  const after = decodeLevel(out, 0, t.nw, t.nh, fmt);
  return { data: out, psnr: psnrRgb(base, after) };
}

module.exports = { recompressTexture, decodeLevel, buildPalette, SUPPORTED };
