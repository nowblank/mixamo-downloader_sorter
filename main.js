// Mixamo Downloader Sorter
// Based on Mixamo Downloader by UnderFusion (MIT): https://github.com/UnderFusion/mixamo-downloader

const { app, BrowserWindow, ipcMain, dialog, session, shell, Menu, screen, powerSaveBlocker, Notification, protocol, net } = require('electron');
const { pathToFileURL } = require('url');
const path = require('path');
const fs = require('fs');
const downloader = require('./src/downloader.js');
const { sortFolder } = require('./src/sorter.js');
const library = require('./src/library.js');

// GIF previews in "My library" are shown through mixlib://gif/<path>, which only
// serves .gif files inside the animations folder being looked at.
protocol.registerSchemesAsPrivileged([{ scheme: 'mixlib', privileges: { standard: true, secure: true } }]);
let libraryRoot = null;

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
let jobDone = null;        // resolves when the running job has finished
let quitting = false;
let loginWaiter = null;    // pending "log in again" request: { resolve }

// Hosts allowed inside the app (Mixamo + Adobe login incl. social sign-in providers).
// Everything else opens in the system browser.
const ALLOWED_HOSTS = /(^|\.)(mixamo\.com|adobe\.com|adobelogin\.com|adobe\.io|behance\.net|google\.com|googleusercontent\.com|apple\.com|facebook\.com|live\.com|microsoftonline\.com|microsoft\.com)$/i;
function isAllowedUrl(url) {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && ALLOWED_HOSTS.test(u.hostname);
  } catch { return false; }
}
const isHttps = (url) => { try { return new URL(url).protocol === 'https:'; } catch { return false; } };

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

// A path relative to the animations folder, checked to stay inside it
function insideRoot(root, rel) {
  if (!root || typeof rel !== 'string' || !rel) return null;
  const abs = path.resolve(root, ...rel.replace(/\\/g, '/').split('/'));
  const r = path.relative(root, abs);
  if (!r || r.startsWith('..') || path.isAbsolute(r)) return null;
  return abs;
}

app.whenReady().then(() => {
  downloader.configure({ dataDir: userData() });
  protocol.handle('mixlib', (req) => {
    try {
      const u = new URL(req.url);
      const rel = decodeURIComponent(u.pathname.replace(/^\//, ''));
      const abs = u.hostname === 'gif' && /\.gif$/i.test(rel) ? insideRoot(libraryRoot, rel) : null;
      if (!abs) return new Response('Not found', { status: 404 });
      return net.fetch(pathToFileURL(abs).toString());
    } catch { return new Response('Not found', { status: 404 }); }
  });
  const mixamoSession = session.fromPartition('persist:mixamo');
  mixamoSession.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
  mixamoSession.setPermissionCheckHandler(() => false);

  // Only an Edit menu (for copy/paste in the login form). The bar itself is hidden.
  Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'editMenu' }]));

  const state = loadWindowState();
  mainWindow = new BrowserWindow({
    ...state,
    minWidth: 760,
    minHeight: 520,
    title: 'Mixamo Downloader Sorter',
    icon: path.join(__dirname, 'src', 'icon.png'),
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
  mainWindow.on('close', (e) => {
    saveWindowState();
    if (!running || quitting) return;
    // A download is running: ask first, then stop it cleanly so the library is saved
    e.preventDefault();
    const choice = dialog.showMessageBoxSync(mainWindow, {
      type: 'question', buttons: ['Stop and close', 'Keep going'], defaultId: 1, cancelId: 1,
      title: 'Mixamo Downloader Sorter',
      message: 'A download is still running.',
      detail: 'If you close now, it stops after saving what is done. Next time, it carries on where it stopped.',
    });
    if (choice !== 0) return;
    quitting = true;
    if (abortController) abortController.abort();
    if (loginWaiter) loginWaiter.resolve(null);
    const timeout = new Promise(r => setTimeout(r, 20000));
    Promise.race([jobDone, timeout]).finally(() => { if (!mainWindow.isDestroyed()) mainWindow.close(); });
  });
  // The window shows only the app's own page
  mainWindow.webContents.on('will-navigate', (e) => e.preventDefault());

  mainWindow.loadFile(path.join(__dirname, 'src', 'app.html'));
  handleZoomKeys(mainWindow.webContents);
  watchCharacterRequests();

  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (isAllowedUrl(url)) return { action: 'allow' };
    if (/^https?:/i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
});

// Harden the embedded Mixamo panel and the login popups it opens:
// - popups only for Mixamo/Adobe and the sign-in providers, the rest opens in your browser
// - pages may only go to https addresses
// - no camera, microphone, location or other permissions
app.on('web-contents-created', (_e, contents) => {
  if (mainWindow && contents === mainWindow.webContents) return;
  if (contents.getType() === 'webview') handleZoomKeys(contents);
  contents.setWindowOpenHandler(({ url }) => {
    if (isAllowedUrl(url)) {
      return { action: 'allow', overrideBrowserWindowOptions: {
        autoHideMenuBar: true,
        webPreferences: { nodeIntegration: false, contextIsolation: true, sandbox: true },
      } };
    }
    if (isHttps(url) || /^http:/i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  contents.on('will-navigate', (e, url) => { if (!isHttps(url)) e.preventDefault(); });
  contents.on('will-redirect', (e, url) => { if (!isHttps(url)) e.preventDefault(); });
});

// The page may only add the Mixamo panel, never one with extra powers
app.on('web-contents-created', (_e, contents) => {
  contents.on('will-attach-webview', (e, webPreferences, params) => {
    delete webPreferences.preload;
    webPreferences.nodeIntegration = false;
    webPreferences.contextIsolation = true;
    if (!isAllowedUrl(params.src) || params.partition !== 'persist:mixamo') e.preventDefault();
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

// Taskbar button progress, from the same events the window shows
function taskbarProgress(d) {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  let f = null;
  if (d.type === 'list' && d.totalPages) f = d.page / d.totalPages * 0.05;
  else if (d.type === 'checking' && d.total) f = 0.05 + d.done / d.total * 0.05;
  else if (d.type === 'statsUpdate' && d.queueTotal) f = 0.1 + d.queueDone / d.queueTotal * 0.9;
  else if ((d.type === 'gif-progress' || d.type === 'sort-progress') && d.total) f = d.done / d.total;
  if (f !== null) mainWindow.setProgressBar(Math.min(1, f));
}

// When the window isn't in front, say that the job ended
function notifyDone(title, body) {
  if (!mainWindow || mainWindow.isDestroyed() || mainWindow.isFocused()) return;
  mainWindow.flashFrame(true);
  try { if (Notification.isSupported()) new Notification({ title, body, silent: false }).show(); } catch { /* not available */ }
}

// Mixamo said the login ran out: ask the window to get a new one, and wait
function waitForNewLogin(oldToken) {
  if (loginWaiter) loginWaiter.resolve(null);
  return new Promise((resolve) => {
    const timer = setTimeout(() => finish(null), 30 * 60 * 1000);
    const onAbort = () => finish(null);
    abortController?.signal.addEventListener('abort', onAbort, { once: true });
    function finish(token) {
      clearTimeout(timer);
      abortController?.signal.removeEventListener('abort', onAbort);
      if (loginWaiter?.resolve === finish) loginWaiter = null;
      send('login-wait', { waiting: false, renewed: !!token });
      resolve(token);
    }
    loginWaiter = { resolve: finish, oldToken };
    send('login-wait', { waiting: true });
  });
}

// Shared runner: only one job at a time
async function runJob(fn, opts, label) {
  if (running) return { ok: false, error: 'Something is already running.' };
  running = true;
  abortController = new AbortController();
  let finished; jobDone = new Promise(r => { finished = r; });
  const blocker = powerSaveBlocker.start('prevent-app-suspension');   // the PC won't sleep mid-download
  try {
    const stats = await fn({
      bearer: opts.token,
      characterId: opts.characterId,
      outputDir: resolveOutputDir(opts.outputDir),
      forceRefresh: !!opts.forceRefresh,
      rigBones: parseInt(opts.rigBones, 10) || 65,
      sortIntoFolders: opts.sortIntoFolders !== false,
      abortSignal: abortController.signal,
      renewLogin: waitForNewLogin,
      onProgress: (data) => { send('download-progress', data); taskbarProgress(data); },
    });
    const aborted = abortController.signal.aborted;
    if (!aborted) notifyDone(`${label} finished`, `Downloaded ${stats.downloaded}${stats.failed ? `, ${stats.failed} failed` : ''}.`);
    return { ok: true, stats, aborted };
  } catch (err) {
    notifyDone(`${label} stopped`, err.message.slice(0, 120));
    return { ok: false, error: err.message };
  } finally {
    powerSaveBlocker.stop(blocker);
    if (mainWindow && !mainWindow.isDestroyed()) mainWindow.setProgressBar(-1);
    if (loginWaiter) loginWaiter.resolve(null);
    running = false;
    abortController = null;
    finished();
  }
}

// The window found a (new) Mixamo login token
ipcMain.handle('token-changed', (_e, token) => {
  if (typeof token !== 'string' || token.length < 20) return false;
  if (running) downloader.setToken(token);
  if (loginWaiter && token !== loginWaiter.oldToken) loginWaiter.resolve(token);
  return true;
});

ipcMain.handle('start-download', (_e, opts) => runJob(downloader.downloadAll, opts || {}, 'Download'));
ipcMain.handle('download-gifs', (_e, opts) => runJob(downloader.downloadAllGifs, opts || {}, 'GIF previews'));

ipcMain.handle('sort-folder', async (_e, { outputDir, undo } = {}) => {
  if (running) return { ok: false, error: 'Something is already running.' };
  running = true;
  abortController = new AbortController();
  let finished; jobDone = new Promise(r => { finished = r; });
  try {
    const stats = await sortFolder(resolveOutputDir(outputDir), { undo: !!undo, abortSignal: abortController.signal,
      onProgress: (d) => { send('download-progress', d); taskbarProgress(d); } });
    return { ok: true, stats };
  } catch (err) {
    return { ok: false, error: err.message };
  } finally {
    if (mainWindow && !mainWindow.isDestroyed()) mainWindow.setProgressBar(-1);
    running = false;
    abortController = null;
    finished();
  }
});

// ── My library ─────────────────────────────────────────────────────
let libraryCheck = null;   // AbortController of a running file check
ipcMain.handle('library-scan', async (_e, { outputDir, bones, deep } = {}) => {
  const root = path.resolve(resolveOutputDir(outputDir));
  if (libraryCheck) libraryCheck.abort();
  const ac = libraryCheck = new AbortController();
  try {
    const result = await library.scanLibrary(root, { bones, deep: !!deep, abortSignal: ac.signal,
      onProgress: (d) => send('library-progress', d) });
    libraryRoot = root;
    return { ok: true, root, aborted: ac.signal.aborted, ...result };
  } catch (err) {
    return { ok: false, error: err.message };
  } finally {
    if (libraryCheck === ac) libraryCheck = null;
  }
});

ipcMain.handle('library-move-aside', (_e, { outputDir, paths } = {}) => {
  if (running) return { ok: false, error: 'Wait until the download has finished.' };
  const root = path.resolve(resolveOutputDir(outputDir));
  return { ok: true, ...library.moveAside(root, (paths || []).filter(p => insideRoot(root, p))) };
});

ipcMain.handle('library-show', (_e, rel) => {
  const abs = insideRoot(libraryRoot, rel);
  if (!abs) return false;
  if (fs.existsSync(abs)) shell.showItemInFolder(abs);
  else if (fs.existsSync(path.dirname(abs))) shell.openPath(path.dirname(abs));
  return true;
});

ipcMain.handle('library-open', (_e, rel) => {
  const abs = insideRoot(libraryRoot, rel);
  if (!abs || !/\.(fbx|gif)$/i.test(abs) || !fs.existsSync(abs)) return 'File not found.';
  return shell.openPath(abs);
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
