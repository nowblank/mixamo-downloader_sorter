const { contextBridge, ipcRenderer, webFrame } = require('electron');

contextBridge.exposeInMainWorld('api', {
  appInfo: () => ipcRenderer.invoke('app-info'),
  selectFolder: (current) => ipcRenderer.invoke('select-folder', current),
  startDownload: (opts) => ipcRenderer.invoke('start-download', opts),
  downloadGifs: (opts) => ipcRenderer.invoke('download-gifs', opts),
  sortFolder: (opts) => ipcRenderer.invoke('sort-folder', opts),
  refreshList: () => ipcRenderer.invoke('refresh-list'),
  stopDownload: () => ipcRenderer.invoke('stop-download'),
  openFolder: (path) => ipcRenderer.invoke('open-folder', path),
  openLog: () => ipcRenderer.invoke('open-log'),
  openExternal: (url) => ipcRenderer.invoke('open-external', url),
  getCharacterId: () => ipcRenderer.invoke('get-character-id'),
  tokenChanged: (token) => ipcRenderer.invoke('token-changed', token),
  libraryScan: (opts) => ipcRenderer.invoke('library-scan', opts),
  libraryMoveAside: (opts) => ipcRenderer.invoke('library-move-aside', opts),
  libraryShow: (rel) => ipcRenderer.invoke('library-show', rel),
  libraryOpen: (rel) => ipcRenderer.invoke('library-open', rel),
  onLibraryProgress: (callback) => {
    ipcRenderer.on('library-progress', (_event, data) => callback(data));
  },
  // Interface size: scales the whole control window (text, buttons, layout)
  setUiScale: (factor) => webFrame.setZoomFactor(factor),
  onProgress: (callback) => {
    ipcRenderer.on('download-progress', (_event, data) => callback(data));
  },
  onCharacterDetected: (callback) => {
    ipcRenderer.on('character-detected', (_event, id) => callback(id));
  },
  onLoginWait: (callback) => {
    ipcRenderer.on('login-wait', (_event, data) => callback(data));
  },
  onZoomKey: (callback) => {
    ipcRenderer.on('zoom-key', (_event, data) => callback(data));
  },
});
