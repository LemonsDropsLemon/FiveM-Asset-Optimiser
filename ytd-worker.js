'use strict';
const { parentPort, workerData } = require('worker_threads');
const ytd = require('./ytd');
ytd.shrinkFile({ inPath: workerData.inPath, ytd: workerData.ytd, onProgress: p => parentPort.postMessage({ progress: p }) }, workerData.outPath)
  .then(r => parentPort.postMessage({ done: r }), e => parentPort.postMessage({ done: { ok: false, reason: String((e && e.message) || e).slice(0, 200) } }));
