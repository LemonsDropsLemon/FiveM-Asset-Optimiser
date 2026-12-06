'use strict';

const FMT = {
  A8R8G8B8: 21, X8R8G8B8: 22, A1R5G5B5: 25, A8: 28, A8B8G8R8: 32, L8: 50,
  DXT1: 0x31545844, DXT3: 0x33545844, DXT5: 0x35545844, ATI1: 0x31495441, ATI2: 0x32495441, BC7: 0x20374342
};
const RAW_BPP = { [FMT.A8R8G8B8]: 4, [FMT.X8R8G8B8]: 4, [FMT.A8B8G8R8]: 4, [FMT.A8]: 1, [FMT.L8]: 1, [FMT.A1R5G5B5]: 2 };
const BLOCK_BYTES = { [FMT.DXT1]: 8, [FMT.DXT3]: 16, [FMT.DXT5]: 16, [FMT.ATI1]: 8, [FMT.ATI2]: 16 };

const canResample = fmt => fmt in RAW_BPP || fmt in BLOCK_BYTES;
const levelBytes = (fmt, w, h) => fmt in BLOCK_BYTES ? (w >> 2) * (h >> 2) * BLOCK_BYTES[fmt] : w * h * RAW_BPP[fmt];

const c565 = c => [((c >> 11) & 31) * 255 / 31 | 0, ((c >> 5) & 63) * 255 / 63 | 0, (c & 31) * 255 / 31 | 0];

function bc4Palette(a0, a1) {
  const p = [a0, a1];
  if (a0 > a1) for (let i = 2; i < 8; i++) p.push(((8 - i) * a0 + (i - 1) * a1) / 7 | 0);
  else { for (let i = 2; i < 6; i++) p.push(((6 - i) * a0 + (i - 1) * a1) / 5 | 0); p.push(0, 255); }
  return p;
}
function decodeBc4(d, o, px, w, bx, by, ch, nch) {
  const pal = bc4Palette(d[o], d[o + 1]);
  const lo = d[o + 2] | (d[o + 3] << 8) | (d[o + 4] << 16), hi = d[o + 5] | (d[o + 6] << 8) | (d[o + 7] << 16);
  for (let k = 0; k < 16; k++) {
    const idx = k < 8 ? (lo >> (3 * k)) & 7 : (hi >> (3 * (k - 8))) & 7;
    px[((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * nch + ch] = pal[idx];
  }
}
function decodeColor(d, o, px, w, bx, by, forceFour) {
  const c0 = d.readUInt16LE(o), c1 = d.readUInt16LE(o + 2), bits = d.readUInt32LE(o + 4);
  const a = c565(c0), b = c565(c1), four = forceFour || c0 > c1;
  const pal = [a, b];
  if (four) { pal.push(a.map((v, i) => (2 * v + b[i]) / 3 | 0), a.map((v, i) => (v + 2 * b[i]) / 3 | 0)); }
  else pal.push(a.map((v, i) => (v + b[i]) / 2 | 0), [0, 0, 0]);
  for (let k = 0; k < 16; k++) {
    const idx = (bits >>> (2 * k)) & 3, p = ((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * 4, c = pal[idx];
    px[p] = c[0]; px[p + 1] = c[1]; px[p + 2] = c[2];
    if (!forceFour) px[p + 3] = (!four && idx === 3) ? 0 : 255;
  }
}

function decode(data, fmt, w, h) {
  if (fmt in RAW_BPP) {
    if (fmt === FMT.A1R5G5B5) {
      const px = new Uint8Array(w * h * 4);
      for (let i = 0; i < w * h; i++) {
        const v = data.readUInt16LE(i * 2);
        px[i * 4] = (v & 31) * 255 / 31 | 0; px[i * 4 + 1] = ((v >> 5) & 31) * 255 / 31 | 0;
        px[i * 4 + 2] = ((v >> 10) & 31) * 255 / 31 | 0; px[i * 4 + 3] = v & 0x8000 ? 255 : 0;
      }
      return { px, nch: 4 };
    }
    return { px: Uint8Array.from(data.subarray(0, w * h * RAW_BPP[fmt])), nch: RAW_BPP[fmt] };
  }
  const bw = w >> 2, bh = h >> 2, bs = BLOCK_BYTES[fmt];
  const nch = fmt === FMT.ATI1 ? 1 : fmt === FMT.ATI2 ? 2 : 4;
  const px = new Uint8Array(w * h * nch);
  if (fmt === FMT.DXT1) px.fill(255);
  for (let by = 0; by < bh; by++) for (let bx = 0; bx < bw; bx++) {
    const o = (by * bw + bx) * bs;
    if (fmt === FMT.DXT1) decodeColor(data, o, px, w, bx, by, false);
    else if (fmt === FMT.DXT5) { decodeBc4(data, o, px, w, bx, by, 3, 4); decodeColor(data, o + 8, px, w, bx, by, true); }
    else if (fmt === FMT.DXT3) {
      decodeColor(data, o + 8, px, w, bx, by, true);
      for (let k = 0; k < 16; k++) {
        const v = (data[o + (k >> 1)] >> ((k & 1) * 4)) & 15;
        px[((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * 4 + 3] = v * 17;
      }
    }
    else if (fmt === FMT.ATI1) decodeBc4(data, o, px, w, bx, by, 0, 1);
    else { decodeBc4(data, o, px, w, bx, by, 0, 2); decodeBc4(data, o + 8, px, w, bx, by, 1, 2); }
  }
  return { px, nch };
}

function halve(px, w, h, nch, weighted) {
  const w2 = w >> 1, h2 = h >> 1, out = new Uint8Array(w2 * h2 * nch);
  for (let y = 0; y < h2; y++) for (let x = 0; x < w2; x++) {
    const i = [(2 * y * w + 2 * x) * nch, (2 * y * w + 2 * x + 1) * nch, ((2 * y + 1) * w + 2 * x) * nch, ((2 * y + 1) * w + 2 * x + 1) * nch];
    const o = (y * w2 + x) * nch;
    if (weighted) {
      let n = 0, r = 0, g = 0, b = 0;
      for (const j of i) if (px[j + 3] >= 128) { n++; r += px[j]; g += px[j + 1]; b += px[j + 2]; }
      if (n) { out[o] = (r + n / 2) / n | 0; out[o + 1] = (g + n / 2) / n | 0; out[o + 2] = (b + n / 2) / n | 0; }
      out[o + 3] = n >= 2 ? 255 : 0;
    } else {
      for (let c = 0; c < nch; c++) out[o + c] = (px[i[0] + c] + px[i[1] + c] + px[i[2] + c] + px[i[3] + c] + 2) >> 2;
    }
  }
  return out;
}

const q565 = (r, g, b) => ((Math.round(r * 31 / 255) << 11) | (Math.round(g * 63 / 255) << 5) | Math.round(b * 31 / 255));

function encodeBc4(px, w, bx, by, ch, nch, out, o) {
  let mn = 255, mx = 0; const v = new Array(16);
  for (let k = 0; k < 16; k++) {
    v[k] = px[((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * nch + ch];
    if (v[k] < mn) mn = v[k]; if (v[k] > mx) mx = v[k];
  }
  const a0 = mx, a1 = mn, pal = bc4Palette(a0, a1);
  out[o] = a0; out[o + 1] = a1;
  let lo = 0, hi = 0;
  for (let k = 0; k < 16; k++) {
    let best = 0, be = 1e9;
    for (let i = 0; i < pal.length; i++) { const e = Math.abs(pal[i] - v[k]); if (e < be) { be = e; best = i; } }
    if (k < 8) lo |= best << (3 * k); else hi |= best << (3 * (k - 8));
  }
  out[o + 2] = lo & 255; out[o + 3] = (lo >> 8) & 255; out[o + 4] = (lo >> 16) & 255;
  out[o + 5] = hi & 255; out[o + 6] = (hi >> 8) & 255; out[o + 7] = (hi >> 16) & 255;
}

function fit(pix, used, e0, e1, three) {
  let q0 = q565(e0[0], e0[1], e0[2]), q1 = q565(e1[0], e1[1], e1[2]);
  if (three) { if (q0 > q1) { const t = q0; q0 = q1; q1 = t; } }
  else if (q0 < q1) { const t = q0; q0 = q1; q1 = t; }
  const a = c565(q0), b = c565(q1), pal = [a, b];
  const four = !three && q0 > q1;
  if (four) pal.push(a.map((x, i) => (2 * x + b[i]) / 3 | 0), a.map((x, i) => (x + 2 * b[i]) / 3 | 0));
  else pal.push(a.map((x, i) => (x + b[i]) / 2 | 0));
  let bits = 0, err = 0;
  for (let k = 0; k < 16; k++) {
    if (!used[k]) { bits |= 3 << (2 * k); continue; }
    let best = 0, be = 1e18;
    for (let i = 0; i < pal.length; i++) {
      const dr = pal[i][0] - pix[k][0], dg = pal[i][1] - pix[k][1], db = pal[i][2] - pix[k][2], e = dr * dr + dg * dg + db * db;
      if (e < be) { be = e; best = i; }
    }
    bits |= best << (2 * k); err += be;
  }
  return { c0: q0, c1: q1, bits: bits >>> 0, err };
}

function encodeColor(px, w, bx, by, out, o, allowPunch) {
  const pix = [], used = []; let punch = false;
  for (let k = 0; k < 16; k++) {
    const p = ((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * 4;
    pix.push([px[p], px[p + 1], px[p + 2]]);
    const opaque = !allowPunch || px[p + 3] >= 128;
    used.push(opaque); if (!opaque) punch = true;
  }
  const pts = pix.filter((_, k) => used[k]);
  let c0 = [0, 0, 0], c1 = [0, 0, 0];
  if (pts.length) {
    const mean = [0, 1, 2].map(c => pts.reduce((s, p) => s + p[c], 0) / pts.length);
    const mn = [255, 255, 255], mx = [0, 0, 0];
    const cov = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
    for (const p of pts) for (let i = 0; i < 3; i++) {
      if (p[i] < mn[i]) mn[i] = p[i]; if (p[i] > mx[i]) mx[i] = p[i];
      for (let j = 0; j < 3; j++) cov[i][j] += (p[i] - mean[i]) * (p[j] - mean[j]);
    }
    let axis = [1, 1, 1];
    for (let it = 0; it < 6; it++) {
      const n = [0, 1, 2].map(i => cov[i][0] * axis[0] + cov[i][1] * axis[1] + cov[i][2] * axis[2]);
      const len = Math.hypot(n[0], n[1], n[2]); if (!len) break; axis = n.map(x => x / len);
    }
    let tmin = 1e9, tmax = -1e9;
    for (const p of pts) { const t = (p[0] - mean[0]) * axis[0] + (p[1] - mean[1]) * axis[1] + (p[2] - mean[2]) * axis[2]; if (t < tmin) tmin = t; if (t > tmax) tmax = t; }
    const clamp = v => Math.max(0, Math.min(255, v));
    const pa = [0, 1, 2].map(i => clamp(mean[i] + axis[i] * tmin)), pb = [0, 1, 2].map(i => clamp(mean[i] + axis[i] * tmax));
    const cands = [fit(pix, used, pa, pb, punch), fit(pix, used, pb, pa, punch), fit(pix, used, mn, mx, punch), fit(pix, used, mx, mn, punch)];
    let best = cands[0]; for (const c of cands) if (c.err < best.err) best = c;
    out.writeUInt16LE(best.c0, o); out.writeUInt16LE(best.c1, o + 2); out.writeUInt32LE(best.bits, o + 4);
    return;
  }
  out.writeUInt16LE(0, o); out.writeUInt16LE(0, o + 2); out.writeUInt32LE(0xFFFFFFFF, o + 4);
}

function encode(px, fmt, w, h, nch) {
  if (fmt in RAW_BPP) {
    if (fmt === FMT.A1R5G5B5) {
      const out = Buffer.alloc(w * h * 2);
      for (let i = 0; i < w * h; i++) {
        const r = Math.round(px[i * 4] * 31 / 255), g = Math.round(px[i * 4 + 1] * 31 / 255), b = Math.round(px[i * 4 + 2] * 31 / 255);
        out.writeUInt16LE((px[i * 4 + 3] >= 128 ? 0x8000 : 0) | (b << 10) | (g << 5) | r, i * 2);
      }
      return out;
    }
    return Buffer.from(px.buffer, px.byteOffset, px.length);
  }
  const bw = w >> 2, bh = h >> 2, bs = BLOCK_BYTES[fmt], out = Buffer.alloc(bw * bh * bs);
  for (let by = 0; by < bh; by++) for (let bx = 0; bx < bw; bx++) {
    const o = (by * bw + bx) * bs;
    if (fmt === FMT.DXT1) encodeColor(px, w, bx, by, out, o, true);
    else if (fmt === FMT.DXT5) { encodeBc4(px, w, bx, by, 3, 4, out, o); encodeColor(px, w, bx, by, out, o + 8, false); }
    else if (fmt === FMT.DXT3) {
      for (let k = 0; k < 16; k++) {
        const v = Math.round(px[((by * 4 + (k >> 2)) * w + bx * 4 + (k & 3)) * 4 + 3] / 17);
        out[o + (k >> 1)] |= v << ((k & 1) * 4);
      }
      encodeColor(px, w, bx, by, out, o + 8, false);
    }
    else if (fmt === FMT.ATI1) encodeBc4(px, w, bx, by, 0, 1, out, o);
    else { encodeBc4(px, w, bx, by, 0, 2, out, o); encodeBc4(px, w, bx, by, 1, 2, out, o + 8); }
  }
  return out;
}

function downscale(data, fmt, w, h, halves) {
  let { px, nch } = decode(data, fmt, w, h);
  for (let i = 0; i < halves; i++) { px = halve(px, w, h, nch, fmt === FMT.DXT1); w >>= 1; h >>= 1; }
  return encode(px, fmt, w, h, nch);
}

module.exports = { canResample, downscale, levelBytes };
