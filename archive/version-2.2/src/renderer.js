// Window logic for Mixamo Downloader Sorter
const $ = (id) => document.getElementById(id);
const webview = $('mixamo');
const store = {
  get: (k, d = null) => { const v = localStorage.getItem(k); return v === null ? d : v; },
  set: (k, v) => localStorage.setItem(k, String(v)),
};

// ── Interface size ──────────────────────────────────────────────
const SCALES = [0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
const uiScaleSel = $('uiScale');
function setUiScale(f) {
  f = SCALES.reduce((a, b) => Math.abs(b - f) < Math.abs(a - f) ? b : a);
  window.api.setUiScale(f);
  uiScaleSel.value = String(f);
  store.set('uiScale', f);
}
function stepUiScale(dir) {
  const cur = parseFloat(uiScaleSel.value) || 1;
  const i = SCALES.indexOf(cur);
  if (dir === 'reset') setUiScale(1);
  else setUiScale(SCALES[Math.max(0, Math.min(SCALES.length - 1, i + (dir === 'in' ? 1 : -1)))]);
}
uiScaleSel.addEventListener('change', () => setUiScale(parseFloat(uiScaleSel.value)));
setUiScale(parseFloat(store.get('uiScale', '1')));

// ── Mixamo page zoom (separate from the interface size) ─────────
let webZoom = parseFloat(store.get('webZoom', '1'));
function applyWebZoom() {
  $('webZoomLabel').textContent = Math.round(webZoom * 100) + '%';
  try { webview.setZoomFactor(webZoom); } catch { /* not ready yet */ }
}
function stepWebZoom(dir) {
  webZoom = dir === 'reset' ? 1 : Math.max(0.5, Math.min(2, Math.round((webZoom + (dir === 'in' ? 0.1 : -0.1)) * 10) / 10));
  store.set('webZoom', webZoom);
  applyWebZoom();
}
$('btnWebZoomIn').addEventListener('click', () => stepWebZoom('in'));
$('btnWebZoomOut').addEventListener('click', () => stepWebZoom('out'));

window.api.onZoomKey(({ dir, mixamo }) => (mixamo ? stepWebZoom(dir) : stepUiScale(dir)));
window.addEventListener('wheel', (e) => {
  if (!e.ctrlKey) return;
  e.preventDefault();
  stepUiScale(e.deltaY < 0 ? 'in' : 'out');
}, { passive: false });

// ── Resizable sidebar ───────────────────────────────────────────
const splitter = $('splitter');
const savedWidth = parseInt(store.get('sidebarWidth', '0'), 10);
if (savedWidth) document.documentElement.style.setProperty('--sidebar-w', savedWidth + 'px');
splitter.addEventListener('pointerdown', (e) => {
  splitter.setPointerCapture(e.pointerId);
  splitter.classList.add('dragging');
  webview.style.pointerEvents = 'none'; // keep receiving moves over the Mixamo panel
});
splitter.addEventListener('pointermove', (e) => {
  if (!splitter.classList.contains('dragging')) return;
  const w = Math.max(280, Math.min(window.innerWidth * 0.7, window.innerWidth - e.clientX));
  document.documentElement.style.setProperty('--sidebar-w', Math.round(w) + 'px');
});
splitter.addEventListener('pointerup', (e) => {
  splitter.releasePointerCapture(e.pointerId);
  splitter.classList.remove('dragging');
  webview.style.pointerEvents = '';
  store.set('sidebarWidth', parseInt(getComputedStyle(document.documentElement).getPropertyValue('--sidebar-w'), 10));
});

// ── About ───────────────────────────────────────────────────────
$('btnAbout').addEventListener('click', () => $('aboutDialog').showModal());
$('btnCloseAbout').addEventListener('click', () => $('aboutDialog').close());
document.querySelectorAll('a.link[data-href]').forEach(a =>
  a.addEventListener('click', () => window.api.openExternal(a.dataset.href)));

// ── Mixamo panel navigation ─────────────────────────────────────
$('btnBack').addEventListener('click', () => webview.canGoBack() && webview.goBack());
$('btnForward').addEventListener('click', () => webview.canGoForward() && webview.goForward());
$('btnRefresh').addEventListener('click', () => webview.reload());
webview.addEventListener('did-navigate', (e) => { $('urlBar').textContent = e.url; });
webview.addEventListener('did-navigate-in-page', (e) => { $('urlBar').textContent = e.url; });

// ── Login detection ─────────────────────────────────────────────
let currentToken = null;
let busy = false;
let tokenTimer = null;
webview.addEventListener('dom-ready', () => {
  applyWebZoom();
  if (tokenTimer) clearInterval(tokenTimer);
  tokenTimer = setInterval(checkForToken, 3000);
  checkForToken();
});

function setStatus(cls, text) {
  $('statusDot').className = 'dot' + (cls ? ' ' + cls : '');
  $('statusText').textContent = text;
}

let lastToken = null;
async function checkForToken() {
  try {
    const token = await webview.executeJavaScript('(() => { try { return localStorage.getItem("access_token") || ""; } catch { return ""; } })()');
    currentToken = token && token.length > 20 ? token : null;
    // A new login (or one Mixamo refreshed by itself) is passed on to a running download
    if (currentToken && currentToken !== lastToken) { lastToken = currentToken; window.api.tokenChanged(currentToken); }
    if (!busy) {
      setStatus(currentToken ? 'ok' : '', currentToken ? 'Logged in' : 'Not logged in. Log in to Mixamo on the left.');
      updateButtons();
    }
  } catch { /* page not ready */ }
}

// ── Login ran out during a download ─────────────────────────────
window.api.onLoginWait(({ waiting, renewed }) => {
  $('loginBanner').classList.toggle('hidden', !waiting);
  if (waiting) {
    setStatus('working', 'Waiting for you to log in again');
    addLog('Your Mixamo login ran out. Log in again on the left; the download carries on by itself.', 'skip');
    try { webview.reload(); } catch { /* not ready */ }
  } else if (busy) {
    setStatus('working', 'Downloading...');
    if (renewed) addLog('Logged in again. Carrying on.', 'ok');
  }
});

// ── Character ID ────────────────────────────────────────────────
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const characterInput = $('characterId');
let characterTyped = false;
function validateCharacter() {
  const v = characterInput.value.trim();
  const bad = v !== '' && !UUID_RE.test(v);
  characterInput.classList.toggle('invalid', bad);
  return !bad;
}
function applyDetectedCharacter(id) {
  if (!id || !UUID_RE.test(id) || busy) return;
  if (characterTyped && characterInput.value.trim()) return;
  if (characterInput.value.trim().toLowerCase() === id.toLowerCase()) return;
  characterInput.value = id;
  store.set('characterId', id);
  validateCharacter();
  $('characterHint').textContent = 'Detected from the character loaded in Mixamo.';
  $('characterHint').className = 'field-hint ok';
}
characterInput.value = store.get('characterId', '');
validateCharacter();
characterInput.addEventListener('input', () => {
  characterTyped = true;
  if (validateCharacter()) store.set('characterId', characterInput.value.trim());
});
window.api.onCharacterDetected(applyDetectedCharacter);
window.api.getCharacterId().then(applyDetectedCharacter);

// ── Rig, folder, options ────────────────────────────────────────
const rigSel = $('rigBones'), rigCustom = $('rigBonesCustom');
rigSel.value = store.get('rigBones', '65');
rigCustom.value = store.get('rigBonesCustom', '65');
rigCustom.classList.toggle('hidden', rigSel.value !== 'custom');
rigSel.addEventListener('change', () => {
  store.set('rigBones', rigSel.value);
  rigCustom.classList.toggle('hidden', rigSel.value !== 'custom');
});
rigCustom.addEventListener('input', () => store.set('rigBonesCustom', rigCustom.value));
const rigBones = () => rigSel.value === 'custom' ? (parseInt(rigCustom.value, 10) || 65) : parseInt(rigSel.value, 10);

const outputInput = $('outputDir');
window.api.appInfo().then(info => {
  $('appVersion').textContent = 'v' + info.version;
  if (!outputInput.value) outputInput.value = info.defaultOutputDir;
});
// The old app's setting is reused, so the same folder comes back
outputInput.value = store.get('outputDir', '');
$('btnFolder').addEventListener('click', async () => {
  const folder = await window.api.selectFolder(outputInput.value);
  if (folder) { outputInput.value = folder; store.set('outputDir', folder); outputInput.dispatchEvent(new Event('change')); }
});
$('btnOpenFolder').addEventListener('click', async () => {
  const err = await window.api.openFolder(outputInput.value);
  if (err) addLog(err, 'skip');
});
$('btnOpenLog').addEventListener('click', async () => {
  const err = await window.api.openLog();
  if (err) addLog(err, 'skip');
});

const sortBox = $('sortIntoFolders');
sortBox.checked = store.get('sortIntoFolders', 'true') === 'true';
sortBox.addEventListener('change', () => store.set('sortIntoFolders', sortBox.checked));

// ── Log (kept short so a 3,000-item run doesn't slow the window) ─
const MAX_LOG_LINES = 400;
const logArea = $('logArea');
function addLog(msg, cls = '') {
  const atBottom = logArea.scrollTop + logArea.clientHeight >= logArea.scrollHeight - 20;
  const line = document.createElement('div');
  line.className = 'log-line ' + cls;
  line.textContent = msg;
  logArea.appendChild(line);
  while (logArea.childElementCount > MAX_LOG_LINES) logArea.firstElementChild.remove();
  if (atBottom) logArea.scrollTop = logArea.scrollHeight;
}

// ── Progress display ────────────────────────────────────────────
const stats = { downloaded: 0, exists: 0, sorted: 0, failed: 0 };
let queueTotal = 0, queueDone = 0, startedAt = 0;
let renderPending = false;
function render() {
  if (renderPending) return;
  renderPending = true;
  requestAnimationFrame(() => {
    renderPending = false;
    $('statDownloaded').textContent = stats.downloaded;
    $('statExists').textContent = stats.exists;
    $('statSorted').textContent = stats.sorted;
    $('statFailed').textContent = stats.failed;
  });
}
function setBar(done, total) {
  $('progressBarFill').style.width = (total > 0 ? Math.min(100, done / total * 100) : 0).toFixed(1) + '%';
}
function eta(done, total) {
  if (!startedAt || done < 3 || total <= done) return '';
  const perItem = (Date.now() - startedAt) / done;
  const mins = Math.round(perItem * (total - done) / 60000);
  return mins >= 60 ? ` About ${Math.floor(mins / 60)} h ${mins % 60} min left.` : ` About ${Math.max(1, mins)} min left.`;
}
function showProblems(items) {
  const box = $('problemsBox'), list = $('problemsList');
  list.textContent = '';
  if (!items || !items.length) { box.classList.add('hidden'); return; }
  for (const t of items.slice(0, 500)) { const d = document.createElement('div'); d.textContent = t; list.appendChild(d); }
  $('problemsTitle').textContent = `Problems (${items.length})`;
  box.classList.remove('hidden');
}

function resetProgress() {
  showProblems([]);
  Object.keys(stats).forEach(k => { stats[k] = 0; });
  queueTotal = 0; queueDone = 0; startedAt = 0;
  $('phaseText').textContent = '';
  $('currentItem').textContent = '';
  setBar(0, 1);
  render();
  $('progressBox').classList.remove('hidden');
}

window.api.onProgress((d) => {
  switch (d.type) {
    case 'list':
      $('phaseText').textContent = `Getting Mixamo's animation list: page ${d.page} of ${d.totalPages} (${d.count} items)`;
      setBar(d.page, d.totalPages);
      break;
    case 'checking':
      $('phaseText').textContent = `Checking what you already have: ${d.done} of ${d.total}`;
      setBar(d.done, d.total);
      break;
    case 'checked':
      Object.assign(stats, d.stats);
      queueTotal = d.queued; queueDone = 0;
      render();
      break;
    case 'phase':
      if (d.phase === 'retrying') {
        startedAt = Date.now(); queueTotal = d.total;
        $('phaseText').textContent = `Trying ${d.total} failed item${d.total === 1 ? '' : 's'} once more`;
        setBar(0, d.total);
      }
      if (d.phase === 'downloading') {
        startedAt = Date.now();
        $('phaseText').textContent = queueTotal ? `Downloading ${queueTotal} items` : 'Nothing new to download';
        setBar(queueTotal ? 0 : 1, queueTotal || 1);
      }
      break;
    case 'exporting':
      $('currentItem').textContent = `Exporting: ${d.name}`;
      break;
    case 'done':
      addLog(`OK: ${d.name} (${(d.bytes / 1024 / 1024).toFixed(2)} MB)`, 'ok');
      break;
    case 'error':
      addLog(`Error: ${d.name}: ${d.error}${d.retrying ? ' (tried again at the end)' : ''}`, 'err');
      break;
    case 'statsUpdate':
      Object.assign(stats, d.stats); render();
      if (d.queueTotal) {
        queueDone = d.queueDone;
        setBar(queueDone, queueTotal);
        $('phaseText').textContent = `Downloading: ${queueDone} of ${queueTotal}.${eta(queueDone, queueTotal)}`;
      }
      break;
    case 'gif-progress':
      if (!startedAt) startedAt = Date.now();
      stats.downloaded = d.downloaded; stats.exists = d.skipped; stats.failed = d.failed; render();
      setBar(d.done, d.total);
      $('phaseText').textContent = `GIF previews: ${d.done} of ${d.total}.${eta(d.done, d.total)}`;
      break;
    case 'sort-progress':
      $('phaseText').textContent = `Sorting ${d.library}: ${d.done} of ${d.total}`;
      setBar(d.done, d.total);
      break;
    case 'character':
      applyDetectedCharacter(d.characterId);
      break;
    case 'log':
      addLog(d.message, 'info');
      break;
    case 'aborted':
      addLog('Stopped.', 'skip');
      break;
  }
});

// ── Buttons ─────────────────────────────────────────────────────
function updateButtons() {
  $('btnDownload').classList.toggle('hidden', busy);
  $('btnStop').classList.toggle('hidden', !busy);
  $('btnDownload').disabled = !currentToken;
  $('btnRefreshList').disabled = busy;
  $('btnDownloadGifs').disabled = busy || !currentToken;
  $('btnSort').disabled = busy;
  $('btnUnsort').disabled = busy;
  $('btnFolder').disabled = busy;
  characterInput.disabled = busy;
  rigSel.disabled = busy;
  sortBox.disabled = busy;
}

function setBusy(on, label) {
  busy = on;
  if (on) setStatus('working', label);
  else setStatus(currentToken ? 'ok' : '', currentToken ? 'Logged in' : 'Not logged in');
  $('btnStop').disabled = false;
  $('btnStop').textContent = 'Stop';
  updateButtons();
}

function readCharacter() {
  if (!validateCharacter()) { addLog('The character ID is not valid. Fix it or leave it empty.', 'err'); return null; }
  return characterInput.value.trim();
}

function jobOptions() {
  return { token: currentToken, characterId: characterInput.value.trim(), outputDir: outputInput.value,
    rigBones: rigBones(), sortIntoFolders: sortBox.checked };
}

function finish(result, doneLabel) {
  setBusy(false);
  $('loginBanner').classList.add('hidden');
  if (result.ok) {
    const s = result.stats;
    showProblems(s.failedItems);
    if (s.downloaded !== undefined) {
      addLog(`${result.aborted ? 'Stopped' : doneLabel}. Downloaded ${s.downloaded}, already had ${s.exists ?? s.skipped ?? 0}${s.sorted ? `, moved ${s.sorted} into folders` : ''}, errors ${s.failed}.`, 'ok');
    }
    setStatus('ok', result.aborted ? 'Stopped' : doneLabel);
    if (!result.aborted) setBar(1, 1);
  } else {
    addLog('Error: ' + result.error, 'err');
    setStatus('', 'Error, see the activity log');
  }
  $('currentItem').textContent = '';
  window.dispatchEvent(new Event('job-finished'));
}

$('btnDownload').addEventListener('click', async () => {
  if (!currentToken) return addLog('Log in to Mixamo on the left first.', 'err');
  if (readCharacter() === null) return;
  resetProgress();
  setBusy(true, 'Downloading...');
  addLog(`Folder: ${outputInput.value}`, 'info');
  addLog(`Rig: ${rigSel.options[rigSel.selectedIndex].text}. Category folders: ${sortBox.checked ? 'on' : 'off'}.`, 'info');
  const result = await window.api.startDownload(jobOptions());
  finish(result, 'Done');
});

$('btnDownloadGifs').addEventListener('click', async () => {
  if (!currentToken) return addLog('Log in to Mixamo on the left first.', 'err');
  if (readCharacter() === null) return;
  resetProgress();
  setBusy(true, 'GIF previews...');
  const result = await window.api.downloadGifs(jobOptions());
  finish(result, 'GIF previews done');
});

$('btnStop').addEventListener('click', async () => {
  $('btnStop').disabled = true;
  $('btnStop').textContent = 'Stopping...';
  addLog('Stopping after the files already on their way...', 'skip');
  await window.api.stopDownload();
});

$('btnRefreshList').addEventListener('click', async () => {
  await window.api.refreshList();
  addLog('The next download will fetch a fresh animation list from Mixamo.', 'info');
});

async function runSort(undo) {
  const msg = undo
    ? 'Move all standalone animations back into one Animations folder? Packs stay where they are.'
    : 'Sort the standalone animations in this folder into category folders? Packs stay where they are.';
  if (!confirm(msg)) return;
  resetProgress();
  setBusy(true, undo ? 'Undoing sorting...' : 'Sorting...');
  const r = await window.api.sortFolder({ outputDir: outputInput.value, undo });
  setBusy(false);
  window.dispatchEvent(new Event('job-finished'));
  if (r.ok) {
    const s = r.stats;
    $('phaseText').textContent = `Moved ${s.moved}. Already in place ${s.inPlace}.`;
    setBar(1, 1);
    addLog(`${undo ? 'Undo' : 'Sorting'} ${s.aborted ? 'stopped' : 'done'}. Moved ${s.moved}, already in place ${s.inPlace}, missing ${s.missing}, problems ${s.problems}.`, 'ok');
    if (s.errorFile) addLog(`Problems are listed in ${s.errorFile}`, 'skip');
  } else {
    addLog('Error: ' + r.error, 'err');
  }
}
$('btnSort').addEventListener('click', () => runSort(false));
$('btnUnsort').addEventListener('click', () => runSort(true));

updateButtons();
