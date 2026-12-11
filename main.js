// Mixamo Downloader Sorter
// Based on Mixamo Downloader by UnderFusion (MIT): https://github.com/UnderFusion/mixamo-downloader

const { app, BrowserWindow, ipcMain, dialog, session, shell, Menu, screen } = require('electron');
const path = require('path');
const fs = require('fs');
const downloader = require('./src/downloader.js');
const { sortFolder } = require('./src/sorter.js');

app.setName('Mixamo Downloader Sorter');
// Keep using the old app's data folder, so the Mixamo login and the chosen
// folder carry over from Mixamo Downloader 1.x.
app.setPath('userData', path.join(app.getPath('appData'), 'mixamo-downloader'));
// Only one copy at a time (two copies would fight over the same files)
if (!app.requestSingleInstanceLock()) app.quit();
app.on('second-instance', () => {
  if (mainWindow) { if (mainWindow.isMinimized()) mainWindow.restore(); mainWindow.focus(); }
});

let mainWindow;
let abortController = null;
let running = false;

// Hosts allowed inside the app (Mixamo + Adobe login incl. social sign-in providers).
// Everything else opens in the system browser.
const ALLOWED_HOSTS = /(^|\.)(mixamo\.com|adobe\.com|adobelogin\.com|adobe\.io|behance\.net|google\.com|googleusercontent\.com|apple\.com|facebook\.com|live\.com|microsoftonline\.com|microsoft\.com)$/i;
function isAllowedUrl(url) {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && ALLOWED_HOSTS.test(u.hostname);
  } catch { return false; }
}

// Links the app itself may open in the system browser (credits, project page)
const EXTERNAL_LINKS = new Set([
  'https://github.com/UnderFusion/mixamo-downloader',
  'https://github.com/nowblank/mixamo-downloader_sorter',
]);

const userData = () => app.getPath('userData');
const defaultOutputDir = () => path.join(app.getPath('documents'), 'Mixamo Animations');

function resolveOutputDir(dir) {
  const d = (dir || '').trim();
  if (!d) return defaultOutputDir();
  return path.isAbsolute(d) ? d : path.join(app.getPath('documents'), d);
}

function send(channel, data) {
  if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send(channel, data);
}

// ── Window size and position are remembered ─────────────────────────
const stateFile = () => path.join(userData(), 'window-state.json');
function loadWindowState() {
  try {
    const s = JSON.parse(fs.readFileSync(stateFile(), 'utf8'));
    // Only reuse the position if it is still on a connected screen
    const visible = screen.getAllDisplays().some(d => {
      const a = d.workArea;
      return s.x < a.x + a.width - 100 && s.x + s.width > a.x + 100 && s.y >= a.y - 20 && s.y < a.y + a.height - 100;
    });
    return visible ? s : { width: s.width, height: s.height, maximized: s.maximized };
  } catch {
    const a = screen.getPrimaryDisplay().workAreaSize;
    return { width: Math.min(1400, Math.round(a.width * 0.85)), height: Math.min(920, Math.round(a.height * 0.85)) };
  }
}
function saveWindowState() {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  try {
    const b = mainWindow.getNormalBounds();
    fs.writeFileSync(stateFile(), JSON.stringify({ ...b, maximized: mainWindow.isMaximized() }));
  } catch { /* not important */ }
}

// ── Character ID auto-detection ─────────────────────────────────────
// The Mixamo web app calls /api/v1/products/{id}?character_id=<uuid> and
// /api/v1/characters/<uuid>/... for whichever character the user has loaded.
const UUID = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
const CHAR_PATTERNS = [
  new RegExp(`[?&]character_id=(${UUID})`, 'i'),
  new RegExp(`/api/v1/characters/(${UUID})(?:/|$|\\?)`, 'i'),
];
let lastCharacterId = null;

function watchCharacterRequests() {
  const ses = session.fromPartition('persist:mixamo');
  ses.webRequest.onCompleted({ urls: ['https://www.mixamo.com/api/*'] }, (details) => {
    if (details.statusCode < 200 || details.statusCode >= 300) return;
    for (const re of CHAR_PATTERNS) {
      const m = details.url.match(re);
      if (m && m[1].toLowerCase() !== lastCharacterId) {
        lastCharacterId = m[1].toLowerCase();
        send('character-detected', lastCharacterId);
        break;
      }
    }
  });
}

// Ctrl + / Ctrl - / Ctrl 0 change the interface size, wherever the focus is.
// With Shift held inside the Mixamo panel they zoom the Mixamo page instead.
function handleZoomKeys(contents) {
  contents.on('before-input-event', (event, input) => {
    if (input.type !== 'keyDown' || !(input.control || input.meta) || input.alt) return;
    const k = input.key;
    let dir = null;
    if (k === '=' || k === '+' || input.code === 'NumpadAdd') dir = 'in';
    else if (k === '-' || k === '_' || input.code === 'NumpadSubtract') dir = 'out';
    else if (k === '0' || k === ')' || input.code === 'Numpad0') dir = 'reset';
    if (!dir) return;
    event.preventDefault();
    send('zoom-key', { dir, mixamo: contents.getType() === 'webview' && input.shift });
  });
}

app.whenReady().then(() => {
  downloader.configure({ dataDir: userData() });

  // Only an Edit menu (for copy/paste in the login form). The bar itself is hidden.
  Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'editMenu' }]));

  const state = loadWindowState();
  mainWindow = new BrowserWindow({
    ...state,
    minWidth: 760,
    minHeight: 520,
    title: 'Mixamo Downloader Sorter',
    backgroundColor: '#0d1117',
    autoHideMenuBar: true,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'src', 'preload.js'),
      webviewTag: true,
      nodeIntegration: false,
      contextIsolation: true,
    }
  });
  if (state.maximized) mainWindow.maximize();
  mainWindow.once('ready-to-show', () => mainWindow.show());
  mainWindow.on('close', saveWindowState);

  mainWindow.loadFile(path.join(__dirname, 'src', 'app.html'));
  handleZoomKeys(mainWindow.webContents);
  watchCharacterRequests();

  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (isAllowedUrl(url)) return { action: 'allow' };
    if (/^https?:/i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
});

// Harden the embedded <webview>: popups only for Mixamo/Adobe (login), the rest goes to the system browser
app.on('web-contents-created', (_e, contents) => {
  if (contents.getType() !== 'webview') return;
  handleZoomKeys(contents);
  contents.setWindowOpenHandler(({ url }) => {
    if (isAllowedUrl(url)) return { action: 'allow' };
    if (/^https?:/i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
});

app.on('window-all-closed', () => {
  if (abortController) abortController.abort();
  app.quit();
});

// ── IPC Handlers ────────────────────────────────────────────────────

ipcMain.handle('app-info', () => ({
  version: app.getVersion(),
  defaultOutputDir: defaultOutputDir(),
}));

ipcMain.handle('select-folder', async (_e, current) => {
  const result = await dialog.showOpenDialog(mainWindow, {
    title: 'Choose your animations folder',
    properties: ['openDirectory', 'createDirectory'],
    defaultPath: resolveOutputDir(current)
  });
  return result.canceled ? null : (result.filePaths[0] || null);
});

ipcMain.handle('get-character-id', () => lastCharacterId);

// Shared runner: only one job at a time
async function runJob(fn, opts) {
  if (running) return { ok: false, error: 'Something is already running.' };
  running = true;
  abortController = new AbortController();
  try {
    const stats = await fn({
      bearer: opts.token,
      characterId: opts.characterId,
      outputDir: resolveOutputDir(opts.outputDir),
      forceRefresh: !!opts.forceRefresh,
      rigBones: parseInt(opts.rigBones, 10) || 65,
      sortIntoFolders: opts.sortIntoFolders !== false,
      abortSignal: abortController.signal,
      onProgress: (data) => send('download-progress', data),
    });
    return { ok: true, stats, aborted: abortController.signal.aborted };
  } catch (err) {
    return { ok: false, error: err.message };
  } finally {
    running = false;
    abortController = null;
  }
}

ipcMain.handle('start-download', (_e, opts) => runJob(downloader.downloadAll, opts || {}));
ipcMain.handle('download-gifs', (_e, opts) => runJob(downloader.downloadAllGifs, opts || {}));

ipcMain.handle('sort-folder', async (_e, { outputDir, undo } = {}) => {
  if (running) return { ok: false, error: 'Something is already running.' };
  running = true;
  try {
    const stats = await sortFolder(resolveOutputDir(outputDir), { undo: !!undo, onProgress: (d) => send('download-progress', d) });
    return { ok: true, stats };
  } catch (err) {
    return { ok: false, error: err.message };
  } finally {
    running = false;
  }
});

ipcMain.handle('refresh-list', () => { downloader.clearCache(); return true; });

ipcMain.handle('stop-download', () => {
  if (abortController) abortController.abort();
  return true;
});

ipcMain.handle('open-folder', async (_e, folderPath) => {
  const absPath = resolveOutputDir(folderPath);
  if (!fs.existsSync(absPath)) return 'That folder does not exist yet. It is made when the first download starts.';
  return shell.openPath(absPath);
});

ipcMain.handle('open-log', () => {
  const f = path.join(userData(), 'download.log');
  if (!fs.existsSync(f)) return 'No log yet.';
  return shell.openPath(f);
});

ipcMain.handle('open-external', (_e, url) => {
  if (EXTERNAL_LINKS.has(url)) shell.openExternal(url);
  return true;
});
