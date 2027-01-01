// "My library": what has been downloaded, and whether every file is OK.
//
// scanLibrary() reads animation-library-XX.json and looks at each file on disk.
// With deep: true it also reads the start of each file to make sure it really
// is an FBX / GIF (a cut-off or empty download fails this), and lists files in
// the folders that no library entry points to.

const fs   = require('fs');
const fsp  = fs.promises;
const path = require('path');

const yieldToUi = () => new Promise(r => setImmediate(r));
const toPosix = p => (p ? String(p).replace(/\\/g, '/') : p);

function libraryFiles(outputDir) {
  try {
    return fs.readdirSync(outputDir)
      .map(f => /^animation-library-(\d+)\.json$/.exec(f))
      .filter(Boolean)
      .map(m => ({ file: path.join(outputDir, m[0]), bones: parseInt(m[1], 10) }))
      .sort((a, b) => b.bones - a.bones);
  } catch { return []; }
}

function readEntries(file) {
  const data = JSON.parse(fs.readFileSync(file, 'utf8'));
  return Array.isArray(data.animations) ? data.animations : Object.values(data.animations || {});
}

// Where the animation sits, for grouping: its category folder, or its pack.
function groupOf(e, rigFolder) {
  const f = toPosix(e.fbx_file) || '';
  if (e.pack) return `Packs/${e.pack}`;
  const prefix = `${rigFolder}/Animations/`;
  if (f.startsWith(prefix)) {
    const dir = path.posix.dirname(f.slice(prefix.length));
    return dir === '.' ? 'Not sorted' : dir;
  }
  return e.category || 'Not sorted';
}

const FBX_BINARY = Buffer.from('Kaydara FBX Binary', 'latin1');
async function readHead(abs, n = 32) {
  const fh = await fsp.open(abs, 'r');
  try {
    const buf = Buffer.alloc(n);
    const { bytesRead } = await fh.read(buf, 0, n, 0);
    return buf.subarray(0, bytesRead);
  } finally { await fh.close(); }
}

// 'ok' | 'missing' | 'empty' | 'damaged'
async function checkFile(abs, kind, deep) {
  let st;
  try { st = await fsp.stat(abs); } catch { return { status: 'missing', size: 0 }; }
  if (!st.isFile()) return { status: 'missing', size: 0 };
  if (st.size === 0) return { status: 'empty', size: 0 };
  if (!deep) return { status: 'ok', size: st.size };
  try {
    const head = await readHead(abs);
    let good;
    if (kind === 'fbx') good = head.subarray(0, FBX_BINARY.length).equals(FBX_BINARY) || /^\s*;\s*FBX/i.test(head.toString('latin1'));
    else good = /^GIF8[79]a/.test(head.toString('latin1'));
    // A binary FBX that is cut off is still caught by its size: real ones are never this small
    if (good && kind === 'fbx' && st.size < 1024) good = false;
    return { status: good ? 'ok' : 'damaged', size: st.size };
  } catch {
    return { status: 'damaged', size: st.size };
  }
}

function walkFiles(dir, out, skip) {
  let items; try { items = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
  for (const it of items) {
    const f = path.join(dir, it.name);
    if (it.isDirectory()) { if (!skip?.(it.name)) walkFiles(f, out, skip); }
    else if (/\.(fbx|gif)$/i.test(it.name)) out.push(f);
  }
}

/**
 * @returns {Promise<{ rigs:number[], bones:number, items:object[], extras:string[], summary:object, deep:boolean }>}
 */
async function scanLibrary(outputDir, { bones, deep = false, onProgress, abortSignal } = {}) {
  outputDir = path.resolve(outputDir || '');
  const libs = libraryFiles(outputDir);
  if (!libs.length) {
    return { rigs: [], bones: null, items: [], extras: [], deep, summary: emptySummary(), noLibrary: true };
  }
  const lib = libs.find(l => l.bones === parseInt(bones, 10)) || libs[0];
  const rigFolder = `rig_${lib.bones}`;
  let entries;
  try { entries = readEntries(lib.file); }
  catch (err) { throw new Error(`${path.basename(lib.file)} could not be read (${err.message}).`); }

  const items = [];
  const known = new Set();
  for (let i = 0; i < entries.length; i++) {
    if (abortSignal?.aborted) break;
    if (i % 100 === 0) { await yieldToUi(); onProgress?.({ type: 'library-progress', done: i, total: entries.length }); }
    const e = entries[i];
    if (!e || !e.id) continue;
    const fbxRel = toPosix(e.fbx_file), gifRel = toPosix(e.gif_file);
    if (fbxRel) known.add(fbxRel.toLowerCase());
    if (gifRel) known.add(gifRel.toLowerCase());
    const fbx = fbxRel ? await checkFile(path.join(outputDir, ...fbxRel.split('/')), 'fbx', deep) : { status: 'missing', size: 0 };
    const gif = gifRel ? await checkFile(path.join(outputDir, ...gifRel.split('/')), 'gif', deep) : { status: 'missing', size: 0 };
    items.push({
      id: e.id,
      name: fbxRel ? path.posix.basename(fbxRel).replace(/\.fbx$/i, '') : (e.description || e.name || e.id),
      mixamoName: e.name || '',
      description: e.description || '',
      pack: e.pack || null,
      group: groupOf(e, rigFolder),
      fbx: fbxRel || null, gif: gifRel || null,
      fbxStatus: fbx.status, gifStatus: gif.status, size: fbx.size,
      updated: e.updated_at || null,
    });
  }

  // GIF previews are shared by all rigs, so every library counts for _GIF
  if (deep) {
    for (const other of libs) {
      if (other === lib) continue;
      try { for (const e of readEntries(other.file)) if (e?.gif_file) known.add(toPosix(e.gif_file).toLowerCase()); } catch { /* skip */ }
    }
  }

  const extras = [];
  if (deep && !abortSignal?.aborted) {
    const found = [];
    walkFiles(path.join(outputDir, rigFolder), found);
    walkFiles(path.join(outputDir, '_GIF'), found);
    for (const f of found) {
      const r = toPosix(path.relative(outputDir, f));
      if (!known.has(r.toLowerCase())) extras.push(r);
    }
    extras.sort();
  }

  const summary = summarize(items, extras);
  onProgress?.({ type: 'library-progress', done: entries.length, total: entries.length });
  return { rigs: libs.map(l => l.bones), bones: lib.bones, items, extras, deep, summary };
}

function emptySummary() {
  return { animations: 0, packs: 0, groups: 0, fbxOk: 0, fbxMissing: 0, fbxBad: 0, gifOk: 0, gifMissing: 0, gifBad: 0, extras: 0, bytes: 0 };
}

function summarize(items, extras) {
  const s = emptySummary();
  const packs = new Set(), groups = new Set();
  for (const it of items) {
    s.animations++;
    if (it.pack) packs.add(it.pack);
    groups.add(it.group);
    if (it.fbxStatus === 'ok') s.fbxOk++; else if (it.fbxStatus === 'missing') s.fbxMissing++; else s.fbxBad++;
    if (it.gifStatus === 'ok') s.gifOk++; else if (it.gifStatus === 'missing') s.gifMissing++; else s.gifBad++;
    s.bytes += it.size || 0;
  }
  s.packs = packs.size; s.groups = groups.size; s.extras = extras.length;
  return s;
}

// Moves empty or damaged files into "_Damaged files" (same sub-folders), so
// the next download fetches them again. Nothing is deleted.
function moveAside(outputDir, relPaths) {
  outputDir = path.resolve(outputDir || '');
  const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-');
  const target = path.join(outputDir, '_Damaged files', stamp);
  let moved = 0;
  const errors = [];
  for (const r of relPaths || []) {
    const rel = toPosix(r);
    if (!rel || rel.includes('..') || path.isAbsolute(rel) || !/\.(fbx|gif)$/i.test(rel)) continue;
    const from = path.join(outputDir, ...rel.split('/'));
    const to = path.join(target, ...rel.split('/'));
    try {
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.renameSync(from, to);
      moved++;
    } catch (err) { errors.push(`${rel}: ${err.message}`); }
  }
  return { moved, errors, folder: moved ? target : null };
}

module.exports = { scanLibrary, moveAside, libraryFiles, checkFile };
