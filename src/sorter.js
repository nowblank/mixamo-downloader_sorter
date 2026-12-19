/**
 * Sort a folder that was downloaded flat (by the original app, or with
 * "Save into category folders" turned off) into category folders, or undo it.
 *
 *   rig_65/Animations/Weapons/Rifle/Reload/Reload Rifle While In Crouch Position.fbx
 *   _GIF/Weapons/Rifle/Reload/Reload Rifle While In Crouch Position.gif
 *
 * Pack animations (rig_XX/_Packs/...) stay where they are. The library files
 * (animation-library-XX.json) get the new paths and a "category" field, and a
 * backup of each library is saved before it changes. Safe to run again: files
 * already in the right folder are skipped.
 */

const fs   = require('fs');
const path = require('path');
const { categoryFor, categoryParts } = require('./categories');
const { libraryFolderBelow, wrongFolderMessage } = require('./folders');

const yieldToUi = () => new Promise(r => setImmediate(r));

function timestamp() {
  const d = new Date(), p = n => String(n).padStart(2, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

function removeEmptyFolders(dir) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory() || entry.name === '_Packs') continue;
    const sub = path.join(dir, entry.name);
    removeEmptyFolders(sub);
    try { if (fs.readdirSync(sub).length === 0) fs.rmdirSync(sub); } catch { /* leave it */ }
  }
}

/**
 * @param {string} root  the download folder (holds animation-library-XX.json, rig_XX/, _GIF/)
 * @param {{undo?: boolean, onProgress?: Function}} opts
 */
async function sortFolder(root, { undo = false, onProgress, abortSignal } = {}) {
  root = path.resolve(root || '');
  if (!fs.existsSync(root)) throw new Error(`Folder not found: ${root}`);
  const libFiles = fs.readdirSync(root).filter(f => /^animation-library-\d+\.json$/.test(f));
  if (libFiles.length === 0) {
    const below = libraryFolderBelow(root);
    if (below) throw new Error(wrongFolderMessage(root, below));
    throw new Error('This folder has no animation-library file. Pick the folder you download into (the one with rig_65 and _GIF).');
  }

  const abs = r => path.join(root, ...r.split('/'));
  const errors = [];
  const totals = { moved: 0, inPlace: 0, missing: 0, problems: 0 };

  function moveFile(fromRel, toRel) {
    if (!fromRel || fromRel === toRel) return 'same';
    const from = abs(fromRel), to = abs(toRel);
    const fromExists = fs.existsSync(from), toExists = fs.existsSync(to);
    if (!fromExists && toExists) return 'already';
    if (!fromExists) return 'missing';
    if (toExists) { errors.push(`Not moved, a file with this name is already there: ${fromRel} -> ${toRel}`); return 'conflict'; }
    try {
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.renameSync(from, to);
      return 'moved';
    } catch (err) {
      errors.push(`Failed: ${fromRel} -> ${toRel} (${err.message})`);
      return 'failed';
    }
  }

  for (const libName of libFiles) {
    if (abortSignal?.aborted) break;
    const libPath = path.join(root, libName);
    let library;
    try { library = JSON.parse(fs.readFileSync(libPath, 'utf8')); }
    catch (err) { throw new Error(`${libName} could not be read (${err.message}). Nothing was moved.`); }
    const entries = Array.isArray(library.animations) ? library.animations : Object.values(library.animations || {});
    let changed = false;

    for (let i = 0; i < entries.length; i++) {
      if (abortSignal?.aborted) break;   // what was moved so far is still saved below
      if (i % 200 === 0) { await yieldToUi(); onProgress?.({ type: 'sort-progress', done: i, total: entries.length, library: libName }); }
      const e = entries[i];
      if (e.pack || !e.fbx_file) continue;
      const m = /^(rig_\d+)\/Animations\/(.+)$/.exec(e.fbx_file.replace(/\\/g, '/'));
      if (!m) continue;
      const rigDir  = m[1];
      const fbxName = path.posix.basename(m[2]);
      const gifRel  = e.gif_file ? e.gif_file.replace(/\\/g, '/') : null;
      const gifName = gifRel ? path.posix.basename(gifRel) : null;

      const parts  = undo ? [] : categoryParts(categoryFor(e));
      const newFbx = [rigDir, 'Animations', ...parts, fbxName].join('/');
      const newGif = gifName ? ['_GIF', ...parts, gifName].join('/') : null;

      const r = moveFile(e.fbx_file.replace(/\\/g, '/'), newFbx);
      if (r === 'moved') totals.moved++;
      else if (r === 'same' || r === 'already') totals.inPlace++;
      else if (r === 'missing') totals.missing++;
      else totals.problems++;

      if (r === 'moved' || r === 'already' || r === 'same') {
        if (gifRel && newGif && gifRel !== newGif) {
          moveFile(gifRel, newGif);
          if (fs.existsSync(abs(newGif))) { e.gif_file = newGif; changed = true; }
        }
        if (e.fbx_file !== newFbx) { e.fbx_file = newFbx; changed = true; }
        if (undo) { if ('category' in e) { delete e.category; changed = true; } }
        else if (e.category !== parts.join('/')) { e.category = parts.join('/'); changed = true; }
      }
    }

    if (changed) {
      const backup = path.join(root, libName.replace(/\.json$/, `.backup-${timestamp()}.json`));
      fs.copyFileSync(libPath, backup);
      const tmp = libPath + '.tmp';
      fs.writeFileSync(tmp, JSON.stringify(library, null, 2), 'utf8');
      fs.renameSync(tmp, libPath);
      onProgress?.({ type: 'log', message: `Updated ${libName} (backup saved as ${path.basename(backup)}).` });
    }
  }

  for (const d of fs.readdirSync(root)) {
    if (/^rig_\d+$/.test(d)) removeEmptyFolders(path.join(root, d, 'Animations'));
  }
  removeEmptyFolders(path.join(root, '_GIF'));

  const errorFile = path.join(root, undo ? 'undo-sort-errors.txt' : 'sort-errors.txt');
  if (errors.length) fs.writeFileSync(errorFile, errors.join('\r\n') + '\r\n', 'utf8');
  else if (fs.existsSync(errorFile)) fs.unlinkSync(errorFile);

  return { ...totals, aborted: !!abortSignal?.aborted, errorFile: errors.length ? errorFile : null };
}

module.exports = { sortFolder };
