const { contextBridge, ipcRenderer, webUtils } = require('electron');

contextBridge.exposeInMainWorld('squeezeNative', {
  pathFor: (file) => { try { return webUtils.getPathForFile(file); } catch (_) { return ''; } },
  compress: (job) => ipcRenderer.invoke('ytd-compress', job),
  onProgress: (cb) => ipcRenderer.on('ytd-progress', (_e, id, pct) => cb(id, pct)),
  discardTemp: (p) => ipcRenderer.invoke('ytd-discard', p),
  replaceOriginals: (items) => ipcRenderer.invoke('replace-originals', items),

  chooseDir: () => ipcRenderer.invoke('save-choose-dir'),
  saveTemp: (tmpPath, name) => ipcRenderer.invoke('save-temp', tmpPath, name),
  saveTempAs: (tmpPath, name) => ipcRenderer.invoke('save-temp-as', tmpPath, name),
  saveFinish: () => ipcRenderer.invoke('save-finish'),

  cpuUsage: () => ipcRenderer.invoke('cpu-usage'),
  fitHeight: (h) => ipcRenderer.send('fit-height', h),
  resizeTo: (w, h) => ipcRenderer.send('resize-to', w, h),
  minimizeApp: () => ipcRenderer.send('minimize-app'),
  closeApp: () => ipcRenderer.send('close-app')
});
