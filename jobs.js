'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const ytd = require('./ytd');

const tmpRoot = () => path.join(os.tmpdir(), 'squeeze-textures-' + process.pid);

function runYtd(job, outPath) {
  if (!job.ytd || !job.ytd.colors) return ytd.shrinkFile(job, outPath);
  return new Promise(resolve => {
    let done = false;
    const finish = r => { if (!done) { done = true; resolve(r); } };
    const fail = e => finish({ ok: false, reason: String((e && e.message) || e).slice(0, 200) });
    let w;
    try {
      let file = path.join(__dirname, 'ytd-worker.js');
      const unpacked = file.replace('app.asar' + path.sep, 'app.asar.unpacked' + path.sep);
      if (unpacked !== file && fs.existsSync(unpacked)) file = unpacked;
      const { Worker } = require('worker_threads');
      w = new Worker(file, { workerData: { inPath: job.inPath, outPath, ytd: job.ytd } });
    } catch (e) { ytd.shrinkFile(job, outPath).then(finish, fail); return; }   // no worker available: do it here
    w.on('message', m => { if (m && m.progress != null) { if (job.onProgress) job.onProgress(m.progress); } else if (m && m.done) finish(m.done); });
    w.on('error', fail);
    w.on('exit', () => finish({ ok: false, reason: 'ytd unsupported' }));
  });
}

async function compress(job) {
  fs.mkdirSync(job.tmpDir, { recursive: true });
  const outPath = path.join(job.tmpDir, job.outName);
  let r;
  try { r = await runYtd(job, outPath); } catch (e) { r = { ok: false, reason: String((e && e.message) || e).slice(0, 200) }; }
  if (r.ok && r.size >= fs.statSync(job.inPath).size) r = { ok: false, reason: 'not smaller' };
  if (!r.ok) { try { fs.unlinkSync(outPath); } catch (_) { /* ignore */ } return r; }
  return { ok: true, path: outPath, size: r.size, note: r.note };
}

module.exports = { compress, tmpRoot };
