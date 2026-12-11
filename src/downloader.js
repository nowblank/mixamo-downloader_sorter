/**
 * Mixamo download engine.
 *
 * Based on the downloader in UnderFusion's mixamo-downloader (MIT license):
 * https://github.com/UnderFusion/mixamo-downloader
 *
 * What is different here:
 *  - Standalone animations are saved straight into category folders
 *    (rig_65/Animations/Weapons/Rifle/Reload/...), GIFs mirrored under _GIF/.
 *  - Mixamo only runs one export at a time per character, so exports stay one
 *    after another. Everything around them runs in parallel: product details
 *    for the next animations are fetched ahead, and finished FBX and GIF files
 *    download in the background while the next export is already running.
 *  - Animations that are already on disk are found before any network call,
 *    so a run over a complete folder takes seconds.
 *  - If Mixamo answers "too many requests", every request slows down and then
 *    speeds up again gradually.
 *  - Files are written without blocking the window, and the library file is
 *    saved every few seconds instead of every 20 animations.
 */

const fs   = require('fs');
const fsp  = fs.promises;
const path = require('path');
const { categoryFor, categoryParts } = require('./categories');

const API_BASE           = 'https://www.mixamo.com/api/v1';
const PAGE_LIMIT         = 96;
const POLL_FIRST_MS      = 300;
const POLL_INTERVAL_MS   = 500;
const MAX_POLL_MS        = 120000;  // give up on one export after 2 minutes
const MIN_EXPORT_GAP_MS  = 500;     // never start exports closer together than this
const REQUEST_TIMEOUT_MS = 30000;
const DOWNLOAD_TIMEOUT_MS = 120000;
const MAX_RETRIES        = 4;
const MAX_CONSECUTIVE_FAILS = 25;   // stop the run if this many items fail in a row
const DOWNLOAD_WORKERS   = 4;       // FBX/GIF files downloaded at the same time
const GIF_WORKERS        = 6;       // GIF-only mode
const PREFETCH_AHEAD     = 2;       // product details fetched ahead of the export
const LIBRARY_SAVE_MS    = 5000;
const CACHE_MAX_AGE_MS   = 24 * 60 * 60 * 1000; // 24h
const UUID_RE            = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

// Where the list cache and download.log live. The app sets this to its
// user-data folder, because the program folder may be read-only.
let dataDir = path.join(__dirname, '..');
function configure(opts = {}) {
  if (opts.dataDir) {
    dataDir = opts.dataDir;
    try { fs.mkdirSync(dataDir, { recursive: true }); } catch { /* ignore */ }
  }
}
const cacheFile = () => path.join(dataDir, 'animations-cache.json');
const logFile   = () => path.join(dataDir, 'download.log');

function writeLog(msg) {
  const line = `[${new Date().toISOString()}] ${msg}\n`;
  fsp.appendFile(logFile(), line).catch(() => { /* non-critical */ });
}

function makeHeaders(bearer) {
  return {
    'Accept': 'application/json',
    'Content-Type': 'application/json',
    'Authorization': `Bearer ${bearer}`,
    'X-Api-Key': 'mixamo2'
  };
}

// Swap special characters for plain ones: Mixamo's export job fails on names like
// "Here'S The Windup…And The Pitch…BOOM", and plain names are safer for Windows/Unreal.
function simplifyName(name) {
  return String(name ?? '')
    .replace(/[…]/g, ' ')                   // … ellipsis -> space
    .replace(/[‘’‛′]/g, "'")   // curly single quotes -> '
    .replace(/[“”‟″]/g, '"')   // curly double quotes -> "
    .replace(/[‐-―]/g, '-')            // dashes -> -
    .normalize('NFKD').replace(/[^\x20-\x7E]/g, '') // drop accents / anything else non-ASCII
    .replace(/\s+/g, ' ').trim();
}

function sanitize(name) {
  return simplifyName(name ?? 'unnamed')
    .replace(/[<>:"/\\|?*\x00-\x1f]+/g, '_')
    .replace(/\s+/g, ' ')
    .trim()
    || 'unnamed';
}

// Unique file names for standalone animations. Mixamo reuses descriptions
// (e.g. "Rifle Turn" and "Rifle Crouch Turn" are both "135 Degree Left Turn"),
// which made later downloads overwrite earlier ones. Unique descriptions keep
// their plain name; shared ones get "(short name)" and, if still shared, a number.
function buildStandaloneNames(allAnims) {
  const seen = new Set();
  const regular = allAnims.filter(a => {
    if (!a || !a.id || seen.has(a.id)) return false;
    seen.add(a.id);
    return a.type !== 'MotionPack';
  });
  const byDesc = {};
  for (const a of regular) (byDesc[sanitize(a.description || a.name).toLowerCase()] ||= []).push(a);
  const names = {};
  for (const group of Object.values(byDesc)) {
    if (group.length === 1) { names[group[0].id] = sanitize(group[0].description || group[0].name); continue; }
    group.sort((x, y) => String(x.id).localeCompare(String(y.id)));  // stable order across runs
    const used = {};
    for (const a of group) {
      const base = sanitize(`${a.description || a.name} (${a.name})`);
      const key  = base.toLowerCase();
      used[key] = (used[key] || 0) + 1;
      names[a.id] = used[key] === 1 ? base : `${base} ${used[key]}`;
    }
  }
  return names;
}

// Mixamo's paged list is unstable: some animations repeat and others are skipped
// on each fetch. Drop repeats and add back standalone animations the library
// already knows, so every run sees the full set.
function mergeKnownAnims(allAnims, libraryEntries) {
  const out = [], seen = new Set();
  for (const a of allAnims) { if (a && a.id && !seen.has(a.id)) { seen.add(a.id); out.push(a); } }
  let added = 0;
  for (const e of Object.values(libraryEntries || {})) {
    if (!e || !e.id || e.pack || seen.has(e.id) || e.type === 'MotionPack') continue;
    seen.add(e.id); added++;
    out.push({ id: e.id, motion_id: e.motion_id, type: e.type || 'Motion', name: e.name,
      description: e.description, character_type: e.character_type,
      thumbnail: e.thumbnail, thumbnail_animated: e.thumbnail_animated });
  }
  return { anims: out, added, removed: allAnims.length - (out.length - added) };
}

// Forward-slash relative path (portable across systems)
function rel(...parts) {
  return path.join(...parts).replace(/\\/g, '/');
}
const toPosix = p => (p ? String(p).replace(/\\/g, '/') : p);
const absOf   = (outputDir, relPath) => path.join(outputDir, ...toPosix(relPath).split('/'));

// ── Rig helpers ───────────────────────────────────────────────────────

const LEGACY_BONES = 25; // bone count assumed for pre-migration (no-finger) animations

function getRigDir(outputDir, rigBones) {
  return path.join(outputDir, `rig_${rigBones}`);
}

function getLibraryFile(outputDir, rigBones) {
  return path.join(outputDir, `animation-library-${rigBones}.json`);
}

// Returns all animation-library-{N}.json files in outputDir
function getAllLibraryFiles(outputDir) {
  if (!fs.existsSync(outputDir)) return [];
  return fs.readdirSync(outputDir)
    .filter(f => /^animation-library-\d+\.json$/.test(f))
    .map(f => path.join(outputDir, f));
}

function sleep(ms) {
  return new Promise(r => setTimeout(r, ms));
}
const yieldToUi = () => new Promise(r => setImmediate(r));

// Create each folder once per run instead of checking before every file.
const madeDirs = new Set();
function ensureDir(dir) {
  if (madeDirs.has(dir)) return;
  fs.mkdirSync(dir, { recursive: true });
  madeDirs.add(dir);
}

// ── Errors ───────────────────────────────────────────────────────────

class HttpError extends Error {
  constructor(label, status) {
    super(`${label}: ${status}`);
    this.status = status;
  }
}

// Fatal errors stop the whole run instead of failing every item one by one.
class FatalError extends Error {}

const AUTH_MSG = 'Mixamo rejected the login token (401/403). Your session probably expired. Reload Mixamo in the left panel, log in again and start the download again.';
const CHARACTER_MSG = (id) =>
  `Export returned 404 for character ${id}. This character ID does not belong to your Mixamo account. ` +
  'Open any animation in the Mixamo panel (so the app can detect your character) or paste your own character ID, then try again.';

// ── Pacing: one shared brake for all Mixamo API calls ─────────────────
// After a 429 ("too many requests") every Mixamo call waits, and the gap
// between calls grows. Each success shrinks the gap again.

const pace = {
  gapMs: 0,
  until: 0,
  onSlow: null,
  reset() { this.gapMs = 0; this.until = 0; },
  async wait() {
    const now = Date.now();
    if (this.until > now) await sleep(this.until - now);
  },
  slowDown(retryAfterMs) {
    this.gapMs = Math.min(Math.max(this.gapMs * 2, 1000), 20000);
    const waitMs = Math.max(retryAfterMs || 0, this.gapMs);
    this.until = Math.max(this.until, Date.now() + waitMs);
    this.onSlow?.(waitMs);
  },
  ok() { if (this.gapMs) this.gapMs = Math.floor(this.gapMs * 0.9); },
};

// ── HTTP helper: timeout + retry on 429 / 5xx / network errors ───────

async function apiFetch(url, init = {}, { label = 'Request', timeout = REQUEST_TIMEOUT_MS, retries = MAX_RETRIES, auth = true, mixamo = true } = {}) {
  let lastErr;
  for (let attempt = 1; attempt <= retries; attempt++) {
    if (mixamo) await pace.wait();
    let res;
    try {
      res = await fetch(url, { ...init, signal: AbortSignal.timeout(timeout) });
    } catch (err) {
      lastErr = new Error(`${label}: ${err.name === 'TimeoutError' ? 'timeout' : err.message}`);
      await sleep(attempt * 1500);
      continue;
    }
    if (auth && (res.status === 401 || res.status === 403)) throw new FatalError(AUTH_MSG);
    if (res.status === 429 || res.status >= 500) {
      lastErr = new HttpError(label, res.status);
      const retryAfter = parseInt(res.headers.get('retry-after') || '', 10);
      const waitMs = Number.isFinite(retryAfter) ? retryAfter * 1000 : attempt * 3000;
      try { await res.arrayBuffer(); } catch { /* drain */ }
      if (res.status === 429 && mixamo) pace.slowDown(waitMs);
      else await sleep(waitMs);
      continue;
    }
    if (mixamo && res.ok) pace.ok();
    return res;
  }
  throw lastErr;
}

async function apiJson(url, init, opts) {
  const res = await apiFetch(url, init, opts);
  if (!res.ok) throw new HttpError(opts.label, res.status);
  return res.json();
}

// ── API calls ────────────────────────────────────────────────────────

async function getAnimationList(bearer, page) {
  const url = `${API_BASE}/products?page=${page}&limit=${PAGE_LIMIT}&order=&type=Motion%2CMotionPack&query=`;
  return apiJson(url, { headers: makeHeaders(bearer) }, { label: 'List failed' });
}

async function getProduct(bearer, animId, characterId) {
  const url = `${API_BASE}/products/${encodeURIComponent(animId)}?similar=0&character_id=${encodeURIComponent(characterId)}`;
  return apiJson(url, { headers: makeHeaders(bearer) }, { label: 'Product failed' });
}

// Best-effort lookup of the account's currently selected character.
async function getPrimaryCharacterId(bearer) {
  try {
    const data = await apiJson(`${API_BASE}/characters/primary`,
      { headers: makeHeaders(bearer) }, { label: 'Primary character', retries: 2 });
    const id = data?.primary_character_id || data?.character_id || data?.id || null;
    return id && UUID_RE.test(id) ? id : null;
  } catch (err) {
    if (err instanceof FatalError) throw err;
    return null;
  }
}

async function resolveCharacterId(bearer, characterId, onProgress) {
  const given = (characterId || '').trim();
  if (given) {
    if (!UUID_RE.test(given)) throw new FatalError(`Invalid character ID "${given}". It should look like xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx.`);
    return given;
  }
  const primary = await getPrimaryCharacterId(bearer);
  if (!primary) {
    throw new FatalError('No character ID. Open any animation in the Mixamo panel so the app can detect your character, or paste your character ID.');
  }
  onProgress?.({ type: 'character', characterId: primary });
  onProgress?.({ type: 'log', message: `Using your Mixamo primary character: ${primary}` });
  return primary;
}

async function exportAnim(bearer, characterId, gmsHashArray, productName) {
  const body = {
    character_id: characterId,
    gms_hash: gmsHashArray,
    preferences: { format: 'fbx7', skin: 'false', fps: '30', reducekf: '0' },
    product_name: simplifyName(productName),
    type: 'Motion'
  };
  return apiJson(`${API_BASE}/animations/export`, {
    method: 'POST',
    headers: { ...makeHeaders(bearer), 'X-Requested-With': 'XMLHttpRequest' },
    body: JSON.stringify(body)
  }, { label: 'Export failed' });
}

async function monitor(bearer, characterId, abortSignal) {
  const url = `${API_BASE}/characters/${encodeURIComponent(characterId)}/monitor`;
  const started = Date.now();
  await sleep(POLL_FIRST_MS);
  while (Date.now() - started < MAX_POLL_MS) {
    if (abortSignal?.aborted) throw new Error('Aborted');
    const res = await apiFetch(url, { headers: makeHeaders(bearer) }, { label: 'Monitor' });
    if (!res.ok && res.status !== 202) throw new HttpError('Monitor', res.status);
    const data = await res.json();
    if (data.status === 'completed') return data.job_result;
    if (data.status === 'failed') throw new Error(`Export job failed: ${data.message || 'unknown reason'}`);
    await sleep(POLL_INTERVAL_MS);
  }
  throw new Error('Export job timeout');
}

// Write to a temp file then rename, so an interrupted download never leaves a
// truncated .fbx that the "already exists" check would treat as complete.
async function writeFileAtomic(filepath, buf) {
  ensureDir(path.dirname(filepath));
  const tmp = filepath + '.part';
  await fsp.writeFile(tmp, buf);
  await fsp.rename(tmp, filepath);
}

async function downloadFile(url, filepath) {
  const res = await apiFetch(url, {}, { label: 'Download', timeout: DOWNLOAD_TIMEOUT_MS, auth: false, mixamo: false });
  if (!res.ok) throw new HttpError('Download', res.status);
  const buf = Buffer.from(await res.arrayBuffer());
  if (buf.length === 0) throw new Error('Download: empty file');
  await writeFileAtomic(filepath, buf);
  return buf.length;
}

// Start one export and wait for Mixamo's file link. Only one runs at a time.
let lastExportAt = 0;
async function exportToUrl(bearer, characterId, gms, productName, abortSignal) {
  if (!gms) throw new Error('No gms_hash in product details');
  const gap = Math.max(MIN_EXPORT_GAP_MS, pace.gapMs) - (Date.now() - lastExportAt);
  if (gap > 0) await sleep(gap);
  lastExportAt = Date.now();
  const pvals = Array.isArray(gms.params) ? gms.params.map(p => p[1]).join(',') : gms.params;
  await exportAnim(bearer, characterId, [{ ...gms, params: pvals }], productName);
  return monitor(bearer, characterId, abortSignal);
}

// ── GIF download (failure doesn't stop the FBX) ──────────────────────

async function downloadGif(gifUrl, gifPath) {
  if (!gifUrl) return false;
  try {
    const res = await apiFetch(gifUrl, {}, { label: 'GIF', retries: 2, auth: false, mixamo: false });
    if (!res.ok) return false;
    const buf = Buffer.from(await res.arrayBuffer());
    if (buf.length === 0) return false;
    await writeFileAtomic(gifPath, buf);
    return true;
  } catch {
    return false;
  }
}

// ── Background worker pool ───────────────────────────────────────────

function createPool(limit) {
  const running = new Set();
  const errors = [];
  return {
    async add(task) {
      while (running.size >= limit) await Promise.race(running);
      const p = Promise.resolve()
        .then(task)
        .catch(err => { errors.push(err); })
        .finally(() => running.delete(p));
      running.add(p);
    },
    // A fatal error from a background task (e.g. login expired) stops the run.
    throwIfFatal() {
      const i = errors.findIndex(e => e instanceof FatalError);
      if (i >= 0) throw errors.splice(i, 1)[0];
    },
    async drain() {
      while (running.size) await Promise.race(running);
    },
    get size() { return running.size; },
  };
}

// ── Run health tracker ───────────────────────────────────────────────
// Detects systemic failures (wrong character, dead API) early instead of
// logging 2000+ identical errors.

function createHealth(characterId) {
  let successes = 0, consecutive = 0, export404 = 0;
  return {
    ok() { successes++; consecutive = 0; },
    fail(err) {
      if (err instanceof FatalError) throw err;
      consecutive++;
      if (err instanceof HttpError && err.status === 404 && err.message.startsWith('Export')) {
        export404++;
        if (successes === 0 && export404 >= 3) throw new FatalError(CHARACTER_MSG(characterId));
      }
      if (consecutive >= MAX_CONSECUTIVE_FAILS) {
        throw new FatalError(`${consecutive} downloads failed in a row (last: ${err.message}). Stopping. Check the log and try again later.`);
      }
    },
  };
}

// ── Cache ────────────────────────────────────────────────────────────

function loadCache() {
  try {
    if (!fs.existsSync(cacheFile())) return null;
    const { timestamp, anims } = JSON.parse(fs.readFileSync(cacheFile(), 'utf8'));
    if (Date.now() - timestamp > CACHE_MAX_AGE_MS) return null;
    return anims;
  } catch { return null; }
}

function saveCache(anims) {
  try {
    fs.writeFileSync(cacheFile(), JSON.stringify({ timestamp: Date.now(), anims }));
  } catch { /* non-critical */ }
}

function clearCache() {
  try { fs.unlinkSync(cacheFile()); } catch { /* not there */ }
}

// ── Live Library ─────────────────────────────────────────────────────

function loadLibrary(libraryFile) {
  try {
    if (!fs.existsSync(libraryFile)) return {};
    const data = JSON.parse(fs.readFileSync(libraryFile, 'utf8'));
    // Support both old array format and new object format
    if (Array.isArray(data.animations)) {
      const obj = {};
      data.animations.forEach(e => { if (e.id) obj[e.id] = e; });
      return obj;
    }
    return data.animations || {};
  } catch { return {}; }
}

function libraryJson(entries) {
  const animations = Object.values(entries).sort((a, b) => {
    // Sort: regular first (no pack), then by pack name, then by description
    if (!a.pack && b.pack) return -1;
    if (a.pack && !b.pack) return 1;
    if (a.pack !== b.pack) return (a.pack || '').localeCompare(b.pack || '');
    return (a.description || '').localeCompare(b.description || '');
  });
  return JSON.stringify({
    summary: {
      generated_at:     new Date().toISOString(),
      total_animations: animations.length,
      from_packs:       animations.filter(e => e.pack).length,
      fbx_downloaded:   animations.filter(e => e.fbx_downloaded).length,
      gif_downloaded:   animations.filter(e => e.gif_downloaded).length,
    },
    animations
  }, null, 2);
}

// Written to a temp file first, so a crash mid-save never breaks the library.
function saveLibrary(entries, libraryFile) {
  try {
    const tmp = libraryFile + '.tmp';
    fs.writeFileSync(tmp, libraryJson(entries), 'utf8');
    fs.renameSync(tmp, libraryFile);
  } catch (err) { writeLog(`LIBRARY SAVE ERR: ${err.message}`); }
}

// Saves at most every few seconds while a run is going.
function createLibrarySaver(entries, libraryFile) {
  let dirty = false, last = Date.now();
  return {
    touch() {
      dirty = true;
      if (Date.now() - last >= LIBRARY_SAVE_MS) this.flush();
    },
    flush() {
      if (!dirty) return;
      saveLibrary(entries, libraryFile);
      dirty = false; last = Date.now();
    },
  };
}

function upsertLibraryEntry(entries, entry) {
  entries[entry.id] = { ...(entries[entry.id] || {}), ...entry, updated_at: new Date().toISOString() };
}

// ── README generator ─────────────────────────────────────────────────

function getUniquePacks(allAnims) {
  const seen = new Set();
  return allAnims.filter(a => {
    if (a.type !== 'MotionPack' || !Array.isArray(a.motions)) return false;
    const key = a.name + '|' + a.motions.length;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

function generateReadmeContent(allAnims, allLibraryEntries, rigStats) {
  const uniquePacks  = getUniquePacks(allAnims);
  const regularAnims = allAnims.filter(a => a.type !== 'MotionPack');
  const animations   = Object.values(allLibraryEntries);

  const regularIdSet = new Set(regularAnims.map(a => a.id));
  let dupCount = 0, uniquePackCount = 0;
  for (const pack of uniquePacks) {
    for (const motion of pack.motions) {
      if (motion.product_id && regularIdSet.has(motion.product_id)) dupCount++;
      else uniquePackCount++;
    }
  }
  const packAnimCount   = uniquePacks.reduce((s, p) => s + p.motions.length, 0);
  const fbxCount        = animations.filter(e => e.fbx_downloaded).length;
  const gifCount        = animations.filter(e => e.gif_downloaded).length;
  const packCount       = animations.filter(e => e.pack).length;
  const standaloneCount = animations.length - packCount;
  const generatedAt     = new Date().toISOString();

  const packRows = uniquePacks.map(p => {
    const mc   = p.motions.length;
    const dups = p.motions.filter(m => m.product_id && regularIdSet.has(m.product_id)).length;
    return `| ${p.name.padEnd(38)} | ${String(mc).padStart(3)} | ${String(dups).padStart(3)} dup + ${String(mc - dups).padStart(3)} unique |`;
  }).sort();

  // Rig variant summary rows
  const rigRows = rigStats.map(r =>
    `| ${String(r.bones).padStart(6)} | ${r.label.padEnd(30)} | ${String(r.fbx).padStart(6)} | animation-library-${r.bones}.json |`
  );

  // Rig-based folder tree lines
  const rigTreeLines = rigStats.map(r =>
    `├── rig_${r.bones}/                   ← ${r.fbx} FBX files (${r.bones} bones${r.bones <= 26 ? ', no fingers' : ', full rig'})\n│   ├── Animations/   (category folders)\n│   └── _Packs/`
  ).join('\n│\n');

  return `# Mixamo Animation Library

Generated: ${generatedAt}
Source: Mixamo (mixamo.com)

---

## Rig Variants

This library contains animations downloaded for multiple character rigs.
Each rig gets its own subfolder and library file.

| Bones | Description                    | FBX files | Library file |
|-------|--------------------------------|-----------|--------------|
${rigRows.join('\n')}

---

## Folder Structure

All paths are relative to this file's location (the animations root folder).

\`\`\`
[this folder]/
│
├── LIBRARY_README.md
│
${rigTreeLines}
│
└── _GIF/                       ← shared animated preview GIFs (all rigs)
    ├── [Category]/*.gif        ← standalone animation previews
    └── _Packs/
        └── [Pack Name]/*.gif
\`\`\`

---

## Statistics (all rigs combined)

| Category                   | Count  |
|----------------------------|--------|
| Total animations           | ${String(animations.length).padStart(6)} |
| Standalone                 | ${String(standaloneCount).padStart(6)} |
| Pack animations            | ${String(packAnimCount).padStart(6)} |
| — duplicates of standalone | ${String(dupCount).padStart(6)} |
| — unique to packs only     | ${String(uniquePackCount).padStart(6)} |
| FBX files on disk          | ${String(fbxCount).padStart(6)} |
| GIF files on disk          | ${String(gifCount).padStart(6)} |

---

## Duplicate Animations Explained

**${dupCount} animations appear BOTH as standalone AND inside a pack.**

Mixamo packs are themed bundles — most of their content is a curated selection
of animations that also exist individually in the catalog.
They share the **same Mixamo product_id** — it is literally the same file.

---

## Library JSON Fields

| Field                  | Type        | Description |
|------------------------|-------------|-------------|
| \`id\`                   | string      | Mixamo product UUID (primary key) |
| \`motion_id\`            | string      | Mixamo motion UUID |
| \`source\`               | string      | Always \`"mixamo"\` |
| \`type\`                 | string      | Always \`"Motion"\` |
| \`name\`                 | string      | Short display name |
| \`description\`          | string      | Full name used as filename |
| \`character_type\`       | string      | Rig type, e.g. \`"human"\` |
| \`rig_bones\`            | number      | Number of bones in the downloaded rig |
| \`character_id\`         | string      | Mixamo character UUID used for download |
| \`pack\`                 | string/null | Pack name, or \`null\` for standalone |
| \`pack_description\`     | string/null | All motion names in the pack, comma-separated |
| \`fbx_file\`             | string      | Relative path to .fbx from this file |
| \`gif_file\`             | string      | Relative path to .gif preview from this file |
| \`fbx_downloaded\`       | boolean     | \`true\` if .fbx exists on disk |
| \`gif_downloaded\`       | boolean     | \`true\` if .gif exists on disk |
| \`also_in_packs\`        | string[]    | *(standalone only)* pack names that include this animation |
| \`standalone_duplicate\` | object/null | *(pack only)* reference to standalone version if exists |
| \`thumbnail\`            | string      | CDN URL to static PNG preview |
| \`thumbnail_animated\`   | string      | CDN URL to animated GIF preview |
| \`updated_at\`           | string      | ISO 8601 timestamp |

---

## Packs

| Pack Name                              | Motions | Content |
|----------------------------------------|---------|---------|
${packRows.join('\n')}

---

## Using This Library

### Load all standalone animations for a specific rig
\`\`\`js
const lib = JSON.parse(fs.readFileSync('animation-library-65.json'));
const standalone = lib.animations.filter(a => !a.pack && a.fbx_downloaded);
\`\`\`

### Find animations from a specific pack
\`\`\`js
const pack = lib.animations.filter(a => a.pack === 'Breakdance Pack');
\`\`\`

### Avoid loading duplicate files
\`\`\`js
const unique = lib.animations.filter(a => !a.pack || !a.standalone_duplicate);
\`\`\`
`;
}

function saveReadme(allAnims, outputDir) {
  try {
    // Load all rig libraries and compute per-rig stats
    const libFiles = getAllLibraryFiles(outputDir);
    const allEntries = {};
    const rigStats = [];

    for (const libFile of libFiles) {
      const entries = loadLibrary(libFile);
      const anims   = Object.values(entries);
      const bones   = parseInt(path.basename(libFile).match(/\d+/)?.[0] || '0', 10);
      const fbx     = anims.filter(e => e.fbx_downloaded).length;
      rigStats.push({
        bones,
        label: bones <= 26 ? 'No fingers (simplified)' : 'Full rig (with fingers)',
        fbx,
      });
      Object.assign(allEntries, entries);
    }

    rigStats.sort((a, b) => a.bones - b.bones);

    const content = generateReadmeContent(allAnims, allEntries, rigStats);
    fs.writeFileSync(path.join(outputDir, 'LIBRARY_README.md'), content, 'utf8');
  } catch { /* non-critical */ }
}

// ── Pack map builder ─────────────────────────────────────────────────
// Returns:
//   regularSet — Set of filenames for standalone (non-pack) animations
//   packMap    — Map<filename, packName> for files in EXACTLY one pack only

function buildPackMap(allAnims) {
  const regularSet = new Set();
  const claims = {}; // filename -> [packName, ...]
  const seenPacks = new Set();

  for (const anim of allAnims) {
    if (anim.type === 'MotionPack' && Array.isArray(anim.motions) && anim.motions.length > 0) {
      const key = anim.name + '|' + anim.motions.length;
      if (seenPacks.has(key)) continue;
      seenPacks.add(key);
      for (const motion of anim.motions) {
        const fn = sanitize(motion.name) + '.fbx';
        if (!claims[fn]) claims[fn] = [];
        claims[fn].push(sanitize(anim.name));
      }
    } else {
      regularSet.add(sanitize(anim.description) + '.fbx');
    }
  }

  const packMap = {};
  for (const [fn, packs] of Object.entries(claims)) {
    if (packs.length === 1 && !regularSet.has(fn)) packMap[fn] = packs[0];
  }
  return { regularSet, packMap };
}

// ── Auto-reorganize flat folder ───────────────────────────────────────

function autoReorganize(outputDir, packMap, onProgress, rigDir) {
  if (!fs.existsSync(outputDir)) return;
  const targetDir = rigDir || outputDir;
  const files     = fs.readdirSync(outputDir).filter(f => f.endsWith('.fbx'));
  const animDir   = path.join(targetDir, 'Animations');
  let movedPacks = 0, movedAnims = 0;

  for (const file of files) {
    const fromPath = path.join(outputDir, file);
    const packName = packMap[file];

    if (packName) {
      // Move to {rigDir}/_Packs/{pack}/
      const toDir  = path.join(targetDir, '_Packs', packName);
      const toPath = path.join(toDir, file);
      try {
        if (!fs.existsSync(toDir)) fs.mkdirSync(toDir, { recursive: true });
        if (fs.existsSync(toPath)) fs.unlinkSync(fromPath);
        else fs.renameSync(fromPath, toPath);
        movedPacks++;
      } catch (err) { writeLog(`REORGANIZE ERR (pack): "${file}" — ${err.message}`); }
    } else {
      // Move regular animation to {rigDir}/Animations/
      const toPath = path.join(animDir, file);
      try {
        if (!fs.existsSync(animDir)) fs.mkdirSync(animDir, { recursive: true });
        if (fs.existsSync(toPath)) fs.unlinkSync(fromPath);
        else fs.renameSync(fromPath, toPath);
        movedAnims++;
      } catch (err) { writeLog(`REORGANIZE ERR (anim): "${file}" — ${err.message}`); }
    }
  }

  if (movedPacks > 0 || movedAnims > 0) {
    const rigLabel = rigDir ? path.basename(rigDir) + '/' : '';
    const msg = `Auto-reorganize: ${movedAnims} files → ${rigLabel}Animations/, ${movedPacks} pack files → ${rigLabel}_Packs/.`;
    writeLog(msg);
    onProgress?.({ type: 'log', message: msg });
  }
}

// ── One-time migration: flat structure → rig_XX/ subfolders ──────────
// Runs automatically on first download after this update.
// Moves existing Animations/ and _Packs/ into rig_25/ (legacy bone count).

function migrateToRigFolders(outputDir, onProgress) {
  const rigDir      = path.join(outputDir, `rig_${LEGACY_BONES}`);
  const oldAnimDir  = path.join(outputDir, 'Animations');
  const newAnimDir  = path.join(rigDir, 'Animations');
  const oldPacksDir = path.join(outputDir, '_Packs');
  const newPacksDir = path.join(rigDir, '_Packs');
  const oldLibFile  = path.join(outputDir, 'animation-library.json');
  const newLibFile  = getLibraryFile(outputDir, LEGACY_BONES);
  let migrated = false;

  if (fs.existsSync(oldAnimDir) && !fs.existsSync(newAnimDir)) {
    try {
      if (!fs.existsSync(rigDir)) fs.mkdirSync(rigDir, { recursive: true });
      fs.renameSync(oldAnimDir, newAnimDir);
      migrated = true;
      writeLog(`MIGRATE: Animations/ → rig_${LEGACY_BONES}/Animations/`);
    } catch (err) { writeLog(`MIGRATE ERR Animations: ${err.message}`); }
  }

  if (fs.existsSync(oldPacksDir) && !fs.existsSync(newPacksDir)) {
    try {
      if (!fs.existsSync(rigDir)) fs.mkdirSync(rigDir, { recursive: true });
      fs.renameSync(oldPacksDir, newPacksDir);
      migrated = true;
      writeLog(`MIGRATE: _Packs/ → rig_${LEGACY_BONES}/_Packs/`);
    } catch (err) { writeLog(`MIGRATE ERR _Packs: ${err.message}`); }
  }

  if (fs.existsSync(oldLibFile) && !fs.existsSync(newLibFile)) {
    try {
      const entries = loadLibrary(oldLibFile);
      for (const e of Object.values(entries)) {
        if (e.fbx_file && !e.fbx_file.startsWith('rig_')) {
          e.fbx_file = `rig_${LEGACY_BONES}/${e.fbx_file}`;
        }
        if (!e.rig_bones) e.rig_bones = LEGACY_BONES;
      }
      saveLibrary(entries, newLibFile);
      fs.unlinkSync(oldLibFile);
      migrated = true;
      writeLog(`MIGRATE: animation-library.json → animation-library-${LEGACY_BONES}.json`);
    } catch (err) { writeLog(`MIGRATE ERR library: ${err.message}`); }
  }

  if (migrated) {
    const msg = `Migrated existing animations to rig_${LEGACY_BONES}/ folder (${LEGACY_BONES} bones).`;
    writeLog(msg);
    onProgress?.({ type: 'log', message: msg });
  }
}

// ── Where a standalone animation lives ───────────────────────────────
// Order: where the library says it is (if the file is there), the category
// folder, then the old flat Animations/ folder (moved into its category when
// sorting is on). Returns paths relative to the output folder.

function resolveStandalone(ctx, anim) {
  const { outputDir, rigBones, sortIntoFolders, standaloneNames, libraryEntries } = ctx;
  const baseName = standaloneNames[anim.id] || sanitize(anim.description || anim.name || anim.id);
  const fbxName  = baseName + '.fbx';
  const gifName  = baseName + '.gif';
  const parts    = sortIntoFolders ? categoryParts(categoryFor(anim)) : [];
  const rigAnims = `rig_${rigBones}/Animations`;

  const target  = { fbx: [rigAnims, ...parts, fbxName].join('/'), gif: ['_GIF', ...parts, gifName].join('/') };
  const flat    = { fbx: `${rigAnims}/${fbxName}`, gif: `_GIF/${gifName}` };
  const entry   = libraryEntries[anim.id];
  const libFbx  = toPosix(entry?.fbx_file);
  const libGif  = toPosix(entry?.gif_file);
  const exists  = r => !!r && fs.existsSync(absOf(outputDir, r));

  const out = { baseName, category: parts.join('/'), fbxRel: target.fbx, gifRel: target.gif,
    fbxExists: false, gifExists: false, movedFbx: false, movedGif: false };

  // FBX
  if (libFbx && !entry.pack && libFbx.startsWith(`${rigAnims}/`) && path.posix.basename(libFbx) === fbxName
      && libFbx !== flat.fbx && exists(libFbx)) {
    out.fbxRel = libFbx; out.fbxExists = true;              // kept where it is (sorted earlier or moved by hand)
  } else if (exists(target.fbx)) {
    out.fbxExists = true;
  } else if (exists(flat.fbx)) {
    out.fbxExists = true;
    if (target.fbx !== flat.fbx && moveInto(outputDir, flat.fbx, target.fbx)) out.movedFbx = true;
    else out.fbxRel = flat.fbx;
  }
  if (out.fbxRel !== target.fbx) {
    const dir = path.posix.dirname(out.fbxRel).slice(rigAnims.length + 1);
    out.category = dir;                                      // follow the FBX's folder for the GIF
    out.gifRel = ['_GIF', ...(dir ? dir.split('/') : []), gifName].join('/');
  }

  // GIF
  if (libGif && path.posix.basename(libGif) === gifName && libGif !== flat.gif && exists(libGif)) {
    out.gifRel = libGif; out.gifExists = true;
  } else if (exists(out.gifRel)) {
    out.gifExists = true;
  } else if (out.gifRel !== flat.gif && exists(flat.gif)) {
    if (moveInto(outputDir, flat.gif, out.gifRel)) { out.gifExists = true; out.movedGif = true; }
    else { out.gifRel = flat.gif; out.gifExists = true; }
  }
  return out;
}

function moveInto(outputDir, fromRel, toRel) {
  try {
    const to = absOf(outputDir, toRel);
    ensureDir(path.dirname(to));
    fs.renameSync(absOf(outputDir, fromRel), to);
    return true;
  } catch (err) {
    writeLog(`MOVE ERR "${fromRel}" -> "${toRel}": ${err.message}`);
    return false;
  }
}

function standaloneEntry(anim, r, rigBones, characterId, extra = {}) {
  return {
    id: anim.id, motion_id: anim.motion_id, source: 'mixamo', type: anim.type,
    name: anim.name, description: anim.description || anim.name || anim.id,
    character_type: anim.character_type, pack: null, pack_description: null,
    category: r.category || null,
    fbx_file: r.fbxRel, gif_file: r.gifRel,
    thumbnail: anim.thumbnail, thumbnail_animated: anim.thumbnail_animated || null,
    ...extra,
  };
}

// A pack whose files and library entries are all there needs no network call.
function packComplete(ctx, anim) {
  if (!Array.isArray(anim.motions) || anim.motions.length === 0) return false;
  const label = sanitize(anim.name);
  for (const m of anim.motions) {
    const id = m.product_id || `${anim.id}_${sanitize(m.name)}`;
    const e  = ctx.libraryEntries[id];
    if (!e || !e.fbx_downloaded) return false;
    const fbx = rel(`rig_${ctx.rigBones}`, '_Packs', label, sanitize(m.name) + '.fbx');
    const gif = rel('_GIF', '_Packs', label, sanitize(m.name) + '.gif');
    if (!fs.existsSync(absOf(ctx.outputDir, fbx)) || !fs.existsSync(absOf(ctx.outputDir, gif))) return false;
  }
  return true;
}

// ── Pack handler ─────────────────────────────────────────────────────

async function downloadPack(ctx, anim, index) {
  const { bearer, characterId, rigBones, rigDir, gifDir, packMap, libraryEntries, onProgress, health, abortSignal, pool, total, stats } = ctx;
  const packDesc = anim.description || anim.name || anim.id;

  const product = await getProduct(bearer, anim.id, characterId);
  const details = product.details || {};

  if (details.motions && Array.isArray(details.motions) && details.motions.length > 0) {
    const packName    = product.name || anim.name;
    const packLabel   = sanitize(product.name || packDesc.substring(0, 40));
    const packFbxDir  = path.join(rigDir, '_Packs', packLabel);
    const packGifDir  = path.join(gifDir, '_Packs', packLabel);
    ensureDir(packFbxDir);
    ensureDir(packGifDir);

    onProgress?.({ type: 'log', message: `[${index}/${total}] Pack "${packLabel}": ${details.motions.length} animations` });
    writeLog(`PACK [${index}/${total}] "${packLabel}": ${details.motions.length} animations`);

    const packThumb    = product.thumbnail          || anim.thumbnail          || null;
    const packThumbGif = product.thumbnail_animated || anim.thumbnail_animated || null;

    // motionName -> product_id (from the list), for individual GIF previews
    const motionProductIds = {};
    if (Array.isArray(anim.motions)) anim.motions.forEach(m => { if (m.product_id) motionProductIds[m.name] = m.product_id; });

    async function motionGifUrl(motionName) {
      const pid = motionProductIds[motionName];
      if (pid && ctx.thumbById[pid]) return ctx.thumbById[pid];
      if (pid) {
        try {
          const mp = await getProduct(bearer, pid, characterId);
          return mp.thumbnail_animated || mp.thumbnail || packThumbGif;
        } catch { /* fall back to pack thumbnail */ }
      }
      return packThumbGif;
    }

    for (const motion of details.motions) {
      if (abortSignal?.aborted) break;
      pool.throwIfFatal();
      const motionName = motion.name;
      const filename   = sanitize(motionName) + '.fbx';
      const gifName    = sanitize(motionName) + '.gif';
      const fbxPath    = path.join(packFbxDir, filename);
      const gifPath    = path.join(packGifDir, gifName);
      const entryId    = motion.product_id || `${anim.id}_${sanitize(motionName)}`;
      const entryBase  = {
        id: entryId, motion_id: motion.motion_id || null, source: 'mixamo', type: 'Motion',
        name: motionName, description: motionName, character_type: anim.character_type || 'human',
        pack: packName, pack_description: anim.description || null,
        fbx_file: rel(`rig_${rigBones}`, '_Packs', packLabel, filename),
        gif_file: rel('_GIF', '_Packs', packLabel, gifName),
        thumbnail: packThumb, thumbnail_animated: packThumbGif,
      };

      // Loose file in the rig folder that clearly belongs to this pack: move it in
      const flatPath = path.join(rigDir, filename);
      if (!fs.existsSync(fbxPath) && fs.existsSync(flatPath) && packMap[filename] === packLabel) {
        try { fs.renameSync(flatPath, fbxPath); writeLog(`MOVED "${filename}" -> _Packs/${packLabel}/`); } catch { /* will re-download */ }
      }

      if (fs.existsSync(fbxPath)) {
        stats.exists++;
        onProgress?.({ type: 'exists', index, total, name: `${packLabel}/${filename}` });
        const gifThere = fs.existsSync(gifPath);
        upsertLibraryEntry(libraryEntries, { ...entryBase, fbx_downloaded: true, gif_downloaded: gifThere,
          ...(!libraryEntries[entryId]?.rig_bones ? { rig_bones: rigBones, character_id: characterId } : {}) });
        ctx.saver.touch();
        if (!gifThere) {
          await pool.add(async () => {
            const ok = await downloadGif(await motionGifUrl(motionName), gifPath);
            if (ok) { libraryEntries[entryId].gif_downloaded = true; ctx.saver.touch(); }
          });
        }
        continue;
      }

      try {
        onProgress?.({ type: 'exporting', index, total, name: `${motionName} (${packLabel})` });
        const url = await exportToUrl(bearer, characterId, motion.gms_hash, motionName, abortSignal);
        await pool.add(async () => {
          try {
            const bytes = await downloadFile(url, fbxPath);
            health.ok();
            const gifOk = await downloadGif(await motionGifUrl(motionName), gifPath);
            stats.downloaded++;
            writeLog(`OK [${index}/${total}] pack_motion ${(bytes / 1024 / 1024).toFixed(2)}MB "_Packs/${packLabel}/${filename}"`);
            onProgress?.({ type: 'done', index, total, name: `${packLabel}/${filename}`, bytes });
            upsertLibraryEntry(libraryEntries, { ...entryBase, fbx_downloaded: true, gif_downloaded: gifOk, rig_bones: rigBones, character_id: characterId });
            ctx.saver.touch();
          } catch (err) {
            failItem(ctx, index, motionName, err);
          }
        });
      } catch (err) {
        if (err instanceof FatalError) throw err;
        failItem(ctx, index, motionName, err);
      }
    }
  } else if (details.gms_hash) {
    // Not really a pack: treat it as a single animation
    await downloadStandalone(ctx, { ...anim, type: 'Motion' }, index, details);
  } else {
    throw new Error('No motions/gms_hash found in pack');
  }
}

function failItem(ctx, index, name, err) {
  ctx.stats.failed++;
  writeLog(`ERR [${index}/${ctx.total}] "${name}": ${err.message}`);
  ctx.onProgress?.({ type: 'error', index, total: ctx.total, name, error: err.message });
  ctx.health.fail(err); // may throw FatalError, which stops the run
}

// ── One standalone animation: export now, download in the background ──

async function downloadStandalone(ctx, anim, index, knownDetails) {
  const { bearer, characterId, rigBones, outputDir, libraryEntries, onProgress, abortSignal, pool, total, stats } = ctx;
  const r    = ctx.plan.get(anim.id) || resolveStandalone(ctx, anim);
  const name = anim.description || anim.name || anim.id;
  if (r.fbxExists) {
    stats.exists++;
    onProgress?.({ type: 'exists', index, total, name: r.fbxRel });
    upsertLibraryEntry(libraryEntries, standaloneEntry(anim, r, rigBones, characterId, { fbx_downloaded: true, gif_downloaded: r.gifExists }));
    ctx.saver.touch();
    return;
  }
  onProgress?.({ type: 'exporting', index, total, name });

  const details = knownDetails || (await ctx.productFor(anim.id))?.details;
  const url = await exportToUrl(bearer, characterId, details?.gms_hash, name, abortSignal);

  await pool.add(async () => {
    try {
      const bytes = await downloadFile(url, absOf(outputDir, r.fbxRel));
      ctx.health.ok();
      const gifOk = r.gifExists || await downloadGif(anim.thumbnail_animated, absOf(outputDir, r.gifRel));
      stats.downloaded++;
      writeLog(`OK [${index}/${total}] ${(bytes / 1024 / 1024).toFixed(2)}MB "${r.fbxRel}" gif:${gifOk}`);
      onProgress?.({ type: 'done', index, total, name: r.fbxRel.split('/').slice(2).join('/'), bytes });
      upsertLibraryEntry(libraryEntries, standaloneEntry(anim, r, rigBones, characterId,
        { fbx_downloaded: true, gif_downloaded: gifOk, rig_bones: rigBones, character_id: characterId }));
      ctx.saver.touch();
    } catch (err) {
      failItem(ctx, index, name, err);
    }
  });
}

// ── Main download run ────────────────────────────────────────────────

/**
 * Downloads all Mixamo animations for a character.
 * @param {Object} opts
 * @param {string} opts.bearer
 * @param {string} opts.characterId
 * @param {string} opts.outputDir         folder that holds rig_XX/, _GIF/ and the library files
 * @param {boolean} [opts.sortIntoFolders] save standalone animations into category folders (default true)
 * @param {AbortSignal} opts.abortSignal
 * @param {Function} opts.onProgress
 * @param {boolean} opts.forceRefresh
 * @param {number} [opts.rigBones]        65 = with fingers, 25 = no fingers, ...
 */
async function downloadAll({ bearer, characterId, outputDir, abortSignal, onProgress, forceRefresh, rigBones, sortIntoFolders = true }) {
  rigBones = parseInt(rigBones, 10) || 65;
  if (!outputDir) throw new Error('No output folder selected.');
  outputDir = path.resolve(outputDir);
  madeDirs.clear();
  pace.reset();
  pace.onSlow = (ms) => onProgress?.({ type: 'log', message: `Mixamo asked to slow down. Waiting ${Math.ceil(ms / 1000)} s, then continuing more slowly.` });
  characterId = await resolveCharacterId(bearer, characterId, onProgress);
  writeLog(`RUN START character=${characterId} rig=${rigBones} sort=${sortIntoFolders} out="${outputDir}"`);
  const rigDir      = getRigDir(outputDir, rigBones);
  const gifDir      = path.join(outputDir, '_GIF');
  const libraryFile = getLibraryFile(outputDir, rigBones);

  // Animation list (cached for a day)
  let allAnims = forceRefresh ? null : loadCache();
  if (allAnims) {
    onProgress?.({ type: 'log', message: `Using the saved animation list (${allAnims.length} items). Use "Refresh animation list" to fetch a new one.` });
    onProgress?.({ type: 'list', page: 1, totalPages: 1, count: allAnims.length });
  } else {
    allAnims = [];
    let page = 1, totalPages = 1;
    while (page <= totalPages) {
      if (abortSignal?.aborted) break;
      const data = await getAnimationList(bearer, page);
      totalPages = data?.pagination?.num_pages || 1;
      allAnims.push(...(data?.results || []));
      onProgress?.({ type: 'list', page, totalPages, count: allAnims.length });
      page++;
    }
    // Never cache a partial list: it would hide animations for 24h
    if (abortSignal?.aborted) return { downloaded: 0, sorted: 0, exists: 0, failed: 0 };
    saveCache(allAnims);
  }

  migrateToRigFolders(outputDir, onProgress);
  ensureDir(outputDir); ensureDir(rigDir); ensureDir(path.join(rigDir, 'Animations')); ensureDir(gifDir);

  const { packMap } = buildPackMap(allAnims);
  autoReorganize(outputDir, packMap, onProgress, rigDir);

  const libraryEntries = loadLibrary(libraryFile);
  const merged = mergeKnownAnims(allAnims, libraryEntries);
  allAnims = merged.anims;
  onProgress?.({ type: 'log', message: `Animation list: ${allAnims.length} items (removed ${merged.removed} repeats, added ${merged.added} from your library).` });

  const stats  = { downloaded: 0, sorted: 0, exists: 0, failed: 0 };
  const total  = allAnims.length;
  const thumbById = {};
  for (const a of allAnims) if (a.type !== 'MotionPack' && a.thumbnail_animated) thumbById[a.id] = a.thumbnail_animated;

  const ctx = {
    bearer, characterId, outputDir, rigBones, rigDir, gifDir, sortIntoFolders, packMap,
    libraryEntries, onProgress, abortSignal, stats, total, thumbById,
    standaloneNames: buildStandaloneNames(allAnims),
    health: createHealth(characterId),
    pool: createPool(DOWNLOAD_WORKERS),
    saver: createLibrarySaver(libraryEntries, libraryFile),
    plan: new Map(),
  };

  // Product details, fetched a little ahead of the export that needs them
  const products = new Map();
  ctx.productFor = (id) => {
    if (!products.has(id)) {
      const p = getProduct(bearer, id, characterId);
      p.catch(() => {});
      products.set(id, p);
    }
    const p = products.get(id);
    return p.finally(() => products.delete(id));
  };
  const prefetch = (id) => {
    if (products.has(id)) return;
    const p = getProduct(bearer, id, characterId);
    p.catch(() => {});
    products.set(id, p);
  };

  try {
    // ── Pass 1: what is already on disk (no network) ──────────────────
    onProgress?.({ type: 'phase', phase: 'checking', total });
    const queue = [];
    for (let i = 0; i < total; i++) {
      if (abortSignal?.aborted) break;
      if (i % 200 === 0) { await yieldToUi(); onProgress?.({ type: 'checking', done: i, total }); }
      const anim = allAnims[i];

      if (anim.type === 'MotionPack') {
        if (packComplete(ctx, anim)) {
          stats.exists += anim.motions.length;
        } else {
          queue.push({ anim, index: i + 1 });
        }
        continue;
      }

      const r = resolveStandalone(ctx, anim);
      if (!r.fbxExists) { ctx.plan.set(anim.id, r); queue.push({ anim, index: i + 1 }); continue; }

      stats.exists++;
      if (r.movedFbx) stats.sorted++;
      const prev = libraryEntries[anim.id];
      upsertLibraryEntry(libraryEntries, standaloneEntry(anim, r, rigBones, characterId, {
        fbx_downloaded: true, gif_downloaded: r.gifExists,
        ...(!prev?.rig_bones ? { rig_bones: rigBones, character_id: characterId } : {}),
      }));
      ctx.saver.touch();
      if (!r.gifExists && anim.thumbnail_animated) {
        await ctx.pool.add(async () => {
          if (await downloadGif(anim.thumbnail_animated, absOf(outputDir, r.gifRel))) {
            libraryEntries[anim.id].gif_downloaded = true; ctx.saver.touch();
          }
        });
      }
    }
    onProgress?.({ type: 'checked', exists: stats.exists, sorted: stats.sorted, queued: queue.length, total, stats: { ...stats } });
    if (stats.sorted) onProgress?.({ type: 'log', message: `Moved ${stats.sorted} animations you already had into their category folders.` });
    onProgress?.({ type: 'log', message: queue.length
      ? `${stats.exists} already on disk. ${queue.length} to download.`
      : `All ${stats.exists} animations are already on disk. Nothing to download.` });

    // ── Pass 2: export one at a time, download in the background ─────
    onProgress?.({ type: 'phase', phase: 'downloading', total: queue.length });
    for (let q = 0; q < queue.length; q++) {
      if (abortSignal?.aborted) { onProgress?.({ type: 'aborted' }); break; }
      ctx.pool.throwIfFatal();
      const { anim, index } = queue[q];

      // Fetch details for the next standalone animations while this one exports
      for (let k = q + 1, n = 0; k < queue.length && n < PREFETCH_AHEAD; k++) {
        if (queue[k].anim.type === 'MotionPack') continue;
        prefetch(queue[k].anim.id); n++;
      }

      try {
        if (anim.type === 'MotionPack') await downloadPack(ctx, anim, index);
        else await downloadStandalone(ctx, anim, index);
      } catch (err) {
        if (err instanceof FatalError) throw err;
        if (abortSignal?.aborted) break;
        failItem(ctx, index, anim.description || anim.name || anim.id, err);
        await sleep(1000);
      }
      onProgress?.({ type: 'statsUpdate', stats: { ...stats }, queueDone: q + 1, queueTotal: queue.length });
    }

    await ctx.pool.drain();
    ctx.pool.throwIfFatal();
  } catch (err) {
    writeLog(`FATAL: ${err.message}`);
    await ctx.pool.drain().catch(() => {});
    throw err;
  } finally {
    // Always keep progress, even when the run stops on an error
    ctx.saver.flush();
    saveLibrary(libraryEntries, libraryFile);
    saveReadme(allAnims, outputDir);
    onProgress?.({ type: 'statsUpdate', stats: { ...stats } });
    onProgress?.({ type: 'log', message: `Library saved: ${libraryFile}` });
    pace.onSlow = null;
  }

  writeLog(`RUN END downloaded=${stats.downloaded} sorted=${stats.sorted} exists=${stats.exists} failed=${stats.failed}`);
  return stats;
}

// ── Download / fix all GIF previews ──────────────────────────────────
// Standalone GIFs are only downloaded when missing (into the category folder
// next to their FBX). Pack GIFs are re-downloaded with each animation's own
// preview, which is what "fix" means for packs.

async function downloadAllGifs({ bearer, characterId, outputDir, abortSignal, onProgress, rigBones, sortIntoFolders = true }) {
  rigBones = parseInt(rigBones, 10) || 65;
  if (!outputDir) throw new Error('No output folder selected.');
  outputDir = path.resolve(outputDir);
  madeDirs.clear();
  if (characterId && !UUID_RE.test(characterId.trim())) characterId = '';
  characterId = (characterId || '').trim() || (bearer ? await getPrimaryCharacterId(bearer) : null) || '';
  const gifDir = path.join(outputDir, '_GIF');

  const allAnims = loadCache();
  if (!allAnims) throw new Error('No saved animation list yet. Run "Download all animations" once first.');
  ensureDir(gifDir);

  const libFiles = getAllLibraryFiles(outputDir);
  if (libFiles.length === 0) libFiles.push(getLibraryFile(outputDir, rigBones));
  const allLibraries = {};
  for (const lf of libFiles) allLibraries[lf] = loadLibrary(lf);
  const libraryEntries = {};
  for (const entries of Object.values(allLibraries)) Object.assign(libraryEntries, entries);
  // Entries of the rig being shown, for working out where its files are
  const rigEntries = allLibraries[getLibraryFile(outputDir, rigBones)] || libraryEntries;

  function updateGifInAllLibs(id, gifOk, gifFile, gifUrl) {
    for (const entries of Object.values(allLibraries)) {
      if (entries[id]) {
        entries[id].gif_downloaded = gifOk;
        entries[id].gif_file = gifFile;
        if (gifUrl) entries[id].thumbnail_animated = gifUrl;
      }
    }
  }

  const thumbCache = {};
  allAnims.filter(a => a.type !== 'MotionPack' && a.thumbnail_animated).forEach(a => { thumbCache[a.id] = a.thumbnail_animated; });

  const seenPacks = new Set(), uniquePacks = [], regularAnims = [];
  for (const anim of allAnims) {
    if (anim.type === 'MotionPack' && Array.isArray(anim.motions) && anim.motions.length > 0) {
      const key = anim.name + '|' + anim.motions.length;
      if (!seenPacks.has(key)) { seenPacks.add(key); uniquePacks.push(anim); }
    } else if (anim.type !== 'MotionPack') {
      regularAnims.push(anim);
    }
  }

  const total = regularAnims.length + uniquePacks.reduce((s, p) => s + p.motions.length, 0);
  let done = 0, downloaded = 0, skipped = 0, failed = 0;
  const progress = (name, isNew, ok = true) => {
    done++;
    if (!ok) failed++; else if (isNew) downloaded++; else skipped++;
    onProgress?.({ type: 'gif-progress', done, total, downloaded, skipped, failed, name });
  };
  const pool = createPool(GIF_WORKERS);

  const ctx = { outputDir, rigBones, sortIntoFolders, libraryEntries: rigEntries,
    standaloneNames: buildStandaloneNames(mergeKnownAnims(allAnims, libraryEntries).anims) };

  for (let i = 0; i < regularAnims.length; i++) {
    if (abortSignal?.aborted) break;
    if (i % 200 === 0) await yieldToUi();
    const anim = regularAnims[i];
    const r = resolveStandalone(ctx, anim);
    if (r.gifExists) {
      if (r.movedGif) updateGifInAllLibs(anim.id, true, r.gifRel, null);
      progress(r.baseName, false); continue;
    }
    await pool.add(async () => {
      const ok = anim.thumbnail_animated ? await downloadGif(anim.thumbnail_animated, absOf(outputDir, r.gifRel)) : false;
      progress(r.baseName, ok, ok);
      updateGifInAllLibs(anim.id, ok, r.gifRel, null);
    });
  }

  for (const pack of uniquePacks) {
    if (abortSignal?.aborted) break;
    const packLabel  = sanitize(pack.name);
    const packGifDir = path.join(gifDir, '_Packs', packLabel);
    ensureDir(packGifDir);

    for (const motion of pack.motions) {
      if (abortSignal?.aborted) break;
      const baseName = sanitize(motion.name);
      const gifPath  = path.join(packGifDir, baseName + '.gif');
      const entryId  = motion.product_id || `${pack.id}_${baseName}`; // must match downloadPack ids
      await pool.add(async () => {
        let gifUrl = thumbCache[motion.product_id] || null;
        if (!gifUrl && motion.product_id && bearer && characterId) {
          try {
            const mp = await getProduct(bearer, motion.product_id, characterId);
            gifUrl = mp.thumbnail_animated || mp.thumbnail || null;
            if (gifUrl) thumbCache[motion.product_id] = gifUrl;
          } catch { /* ignore */ }
        }
        if (!gifUrl) gifUrl = pack.thumbnail_animated || null;
        const ok = gifUrl ? await downloadGif(gifUrl, gifPath) : false;
        progress(`${packLabel}/${baseName}`, ok, ok);
        updateGifInAllLibs(entryId, ok, rel('_GIF', '_Packs', packLabel, baseName + '.gif'), gifUrl || null);
      });
    }
  }

  await pool.drain();
  for (const [lf, entries] of Object.entries(allLibraries)) saveLibrary(entries, lf);
  saveReadme(allAnims, outputDir);
  return { downloaded, skipped, failed, total };
}

module.exports = {
  downloadAll, downloadAllGifs, configure, clearCache,
  sanitize, simplifyName, buildStandaloneNames, resolveStandalone, loadLibrary, saveLibrary,
  UUID_RE,
};
