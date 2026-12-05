const {
  app,
  BrowserWindow,
  Menu,
  ipcMain,
  dialog,
  shell
} = require('electron');

const path = require('path');
const fs = require('fs');
const os = require('os');
const jobs = require('./jobs');

app.commandLine.appendSwitch('disable-renderer-backgrounding');
app.commandLine.appendSwitch('disable-background-timer-throttling');
app.commandLine.appendSwitch('disable-backgrounding-occluded-windows');

const WIN_WIDTH = 760;
const MIN_W = 440, MIN_H = 260;

function createWindow() {
  const win = new BrowserWindow({
    width: WIN_WIDTH,
    height: 640,
    useContentSize: true,
    minWidth: MIN_W,
    minHeight: MIN_H,
    title: 'Squeeze Textures',
    icon: path.join(__dirname, 'squeeze.ico'),

    frame: false,
    transparent: true,
    backgroundColor: '#00000000',
    hasShadow: false,
    resizable: false,
    show: false,

    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      backgroundThrottling: false
    }
  });

  const reveal = () => { if (!win.isDestroyed() && !win.isVisible()) win.show(); };
  setTimeout(reveal, 1500);

  win.loadFile('index.html');
}

ipcMain.on('fit-height', (event, height) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  if (!win || !Number.isFinite(height)) return;

  const area = require('electron').screen.getDisplayMatching(win.getBounds()).workArea;
  const h = Math.max(200, Math.min(Math.round(height), area.height));

  win.setContentSize(win.getContentSize()[0], h);

  const b = win.getBounds();
  if (b.y + b.height > area.y + area.height) {
    win.setPosition(b.x, Math.max(area.y, area.y + area.height - b.height));
  }
  if (!win.isVisible()) win.show();
});

ipcMain.on('resize-to', (event, w, h) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  if (!win || win.isMinimized() || !Number.isFinite(w) || !Number.isFinite(h)) return;
  const area = require('electron').screen.getDisplayMatching(win.getBounds()).workArea;
  win.setContentSize(Math.max(MIN_W, Math.min(Math.round(w), area.width)), Math.max(MIN_H, Math.min(Math.round(h), area.height)));
});

ipcMain.on('minimize-app', (event) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  if (win) win.minimize();
});

ipcMain.on('close-app', (event) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  if (win) win.close();
});

let lastCpu = null;
function cpuTimes() {
  let idle = 0, total = 0;
  for (const c of os.cpus()) {
    const t = c.times;
    idle += t.idle;
    total += t.user + t.nice + t.sys + t.idle + t.irq;
  }
  return { idle, total };
}
ipcMain.handle('cpu-usage', () => {
  const now = cpuTimes();
  const prev = lastCpu;
  lastCpu = now;
  if (!prev || now.total <= prev.total) return 0;
  const busy = 1 - (now.idle - prev.idle) / (now.total - prev.total);
  return Math.max(0, Math.min(100, Math.round(busy * 100)));
});

const saveTargets = new Map();

ipcMain.handle('save-choose-dir', async (event) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  const pick = await dialog.showOpenDialog(win, {
    title: 'Choose where to save the files',
    properties: ['openDirectory', 'createDirectory']
  });
  if (pick.canceled || !pick.filePaths[0]) return { canceled: true };
  saveTargets.set(event.sender.id, { dir: pick.filePaths[0], used: new Set(), first: null, count: 0 });
  return { dir: pick.filePaths[0] };
});

function uniqueName(target, rawName) {
  const parsed = path.parse(path.basename(String(rawName || 'file')));
  const baseName = parsed.name || 'file';
  const extension = parsed.ext;

  let name = `${baseName}${extension}`;
  let n = 1;
  while (target.used.has(name.toLowerCase()) || fs.existsSync(path.join(target.dir, name))) {
    name = `${baseName} (${n++})${extension}`;
  }
  target.used.add(name.toLowerCase());
  return name;
}

ipcMain.handle('save-finish', async (event) => {
  const target = saveTargets.get(event.sender.id);
  if (!target) return { dir: '', count: 0 };
  saveTargets.delete(event.sender.id);
  if (target.first) shell.showItemInFolder(target.first);
  return { dir: target.dir, count: target.count };
});

const nativeTmp = new Set();
const nativeSrc = new Map();

ipcMain.handle('ytd-compress', async (event, job) => {
  if (!job || typeof job.path !== 'string' || path.extname(job.path).toLowerCase() !== '.ytd' || !fs.existsSync(job.path)) {
    return { ok: false, reason: 'bad request' };
  }
  const id = Number(job.id) || 0;
  const r = await jobs.compress({
    inPath: job.path,
    ytd: job.ytd && typeof job.ytd === 'object' ? job.ytd : undefined,
    tmpDir: jobs.tmpRoot(),
    outName: `${id}-${path.basename(job.path)}`,
    onProgress: (pct) => { if (!event.sender.isDestroyed()) event.sender.send('ytd-progress', id, pct); }
  });
  if (r.ok) {
    nativeTmp.add(r.path);
    try { const st = fs.statSync(job.path); nativeSrc.set(r.path, { src: job.path, size: st.size, mtimeMs: st.mtimeMs }); } catch (_) { /* can't be replaced later */ }
  }
  return r;
});

ipcMain.handle('ytd-discard', async (event, p) => {
  nativeSrc.delete(p);
  if (nativeTmp.delete(p)) await fs.promises.unlink(p).catch(() => {});
});

function backupTarget(src, rel, stamp) {
  const parts = String(rel || '').split('/').filter(Boolean);
  const relNative = parts.join(path.sep);
  if (parts.length > 1 && src.toLowerCase().endsWith((path.sep + relNative).toLowerCase())) {
    const rootParent = src.slice(0, src.length - relNative.length - 1);
    return path.join(rootParent, parts[0] + ' - original ytds ' + stamp, ...parts.slice(1)) + '.bak';
  }
  return path.join(path.dirname(src), 'Squeeze original ytds ' + stamp, path.basename(src) + '.bak');
}

ipcMain.handle('replace-originals', async (event, items) => {
  const win = BrowserWindow.fromWebContents(event.sender);
  const jobs = [];
  for (const it of Array.isArray(items) ? items : []) {
    const tmp = it && it.tmp, info = nativeSrc.get(tmp);
    if (info && nativeTmp.has(tmp) && path.extname(info.src).toLowerCase() === '.ytd') jobs.push({ tmp, info, rel: String((it && it.rel) || '') });
  }
  if (!jobs.length) return { canceled: false, results: [], backupDir: '' };

  const box = await dialog.showMessageBox(win, {
    type: 'warning',
    buttons: ['Replace originals', 'Cancel'],
    defaultId: 1,
    cancelId: 1,
    title: 'Replace original files',
    message: 'Replace ' + jobs.length + (jobs.length === 1 ? ' original .ytd file' : ' original .ytd files') + ' with the compressed ' + (jobs.length === 1 ? 'version?' : 'versions?'),
    detail: 'The compressed files overwrite the originals where they are.\n\nWith the box ticked, each original is first copied to a separate folder next to the one you added, as a .bak file, so FiveM never loads it and you can always go back.',
    checkboxLabel: 'Keep a backup of the originals',
    checkboxChecked: true
  });
  if (box.response !== 0) return { canceled: true, results: [], backupDir: '' };

  const d = new Date(), p2 = n => String(n).padStart(2, '0');
  const stamp = d.getFullYear() + '-' + p2(d.getMonth() + 1) + '-' + p2(d.getDate()) + ' ' + p2(d.getHours()) + '.' + p2(d.getMinutes());
  const results = [];
  let backupDir = '', firstDone = null;
  for (const j of jobs) {
    const src = j.info.src;
    try {
      const st = await fs.promises.stat(src);
      if (st.size !== j.info.size || Math.abs(st.mtimeMs - j.info.mtimeMs) > 1) throw new Error('changed since it was compressed');
      if (box.checkboxChecked) {
        const bak = backupTarget(src, j.rel, stamp);
        await fs.promises.mkdir(path.dirname(bak), { recursive: true });
        await fs.promises.copyFile(src, bak, fs.constants.COPYFILE_EXCL);
        if (!backupDir) backupDir = path.dirname(bak);
      }
      const staged = src + '.squeeze-new';
      try {
        await fs.promises.copyFile(j.tmp, staged);
        await fs.promises.rename(staged, src);
      } catch (e) { await fs.promises.unlink(staged).catch(() => {}); throw e; }
      nativeSrc.delete(j.tmp);
      firstDone = firstDone || src;
      results.push({ tmp: j.tmp, ok: true });
    } catch (e) {
      results.push({ tmp: j.tmp, ok: false, error: String((e && e.message) || e).slice(0, 160) });
    }
  }
  if (firstDone) shell.showItemInFolder(firstDone);
  return { canceled: false, results, backupDir };
});

ipcMain.handle('save-temp', async (event, tmpPath, rawName) => {
  const target = saveTargets.get(event.sender.id);
  if (!target) throw new Error('No folder was chosen.');
  if (!nativeTmp.has(tmpPath)) throw new Error('Unknown file.');
  const name = uniqueName(target, rawName);
  const dest = path.join(target.dir, name);
  await fs.promises.copyFile(tmpPath, dest, fs.constants.COPYFILE_EXCL);
  target.first = target.first || dest;
  target.count++;
  return { name };
});

ipcMain.handle('save-temp-as', async (event, tmpPath, rawName) => {
  if (!nativeTmp.has(tmpPath)) throw new Error('Unknown file.');
  const win = BrowserWindow.fromWebContents(event.sender);
  const pick = await dialog.showSaveDialog(win, { defaultPath: path.basename(String(rawName || 'file')) });
  if (pick.canceled || !pick.filePath) return { canceled: true };
  await fs.promises.copyFile(tmpPath, pick.filePath);
  shell.showItemInFolder(pick.filePath);
  return { saved: true };
});

app.on('will-quit', () => {
  try { fs.rmSync(jobs.tmpRoot(), { recursive: true, force: true }); } catch (_) { /* ignore */ }
});

app.setName('Squeeze Textures');
if (process.platform === 'win32') app.setAppUserModelId('com.example.squeeze.textures');

app.whenReady().then(() => {
  Menu.setApplicationMenu(null);

  createWindow();

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) {
      createWindow();
    }
  });
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') {
    app.quit();
  }
});
