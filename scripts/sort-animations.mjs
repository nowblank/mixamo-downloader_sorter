/**
 * Mixamo Animation Sorter
 *
 * Sorts downloaded standalone animations into category folders, weapon first:
 *
 *   rig_65/Animations/Weapons/Rifle/Reload/Reload Rifle While In Crouch Position.fbx
 *   _GIF/Weapons/Rifle/Reload/Reload Rifle While In Crouch Position.gif
 *
 * Pack animations (rig_XX/_Packs/...) are left where they are.
 * The library file (animation-library-XX.json) is updated with the new paths,
 * and each entry gets a "category" field. A backup of the library is saved first.
 *
 * Usage:
 *   node scripts/sort-animations.mjs <output folder>            sort
 *   node scripts/sort-animations.mjs <output folder> --preview  write sort-preview.csv only, move nothing
 *   node scripts/sort-animations.mjs <output folder> --undo     move everything back to rig_XX/Animations/
 *
 * <output folder> is the folder you download into: the one that holds
 * animation-library-XX.json, rig_XX/ and _GIF/. It defaults to ./Animations.
 *
 * Safe to run again: files that are already in the right folder are skipped,
 * so after a later download only the new animations are moved.
 */

import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { classify } from './sort-rules.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const CATEGORY_FILE = path.join(__dirname, 'sort-categories.json');

const args    = process.argv.slice(2);
const UNDO    = args.includes('--undo');
const PREVIEW = args.includes('--preview');
const rootArg = args.find(a => !a.startsWith('--'));
const ROOT    = path.resolve(rootArg || path.join(__dirname, '..', 'Animations'));

const ERROR_FILE   = path.join(ROOT, UNDO ? 'undo-sort-errors.txt' : 'sort-errors.txt');
const PREVIEW_FILE = path.join(ROOT, 'sort-preview.csv');

function loadKnownCategories() {
  try {
    return JSON.parse(fs.readFileSync(CATEGORY_FILE, 'utf8')).categories || {};
  } catch (err) {
    console.warn(`Could not read ${path.basename(CATEGORY_FILE)} (${err.message}); using keyword rules only.`);
    return {};
  }
}

// Turn a category like "Weapons/Rifle/Reload" into safe folder parts.
function categoryParts(category) {
  return String(category || 'Other')
    .split('/')
    .map(p => p.replace(/[<>:"\\|?*\x00-\x1f]+/g, '_').replace(/[. ]+$/, '').trim())
    .filter(p => p && p !== '.' && p !== '..');
}

const posix = (...parts) => parts.filter(Boolean).join('/');
const abs   = rel => path.join(ROOT, ...rel.split('/'));

function moveFile(fromRel, toRel, errors) {
  if (!fromRel || fromRel === toRel) return 'same';
  const from = abs(fromRel), to = abs(toRel);
  const fromExists = fs.existsSync(from);
  const toExists   = fs.existsSync(to);
  if (!fromExists && toExists) return 'already';      // moved earlier, library was behind
  if (!fromExists)             return 'missing';
  if (toExists) {
    errors.push(`NOT MOVED (a file with this name is already there): ${fromRel} -> ${toRel}`);
    return 'conflict';
  }
  try {
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.renameSync(from, to);
    return 'moved';
  } catch (err) {
    errors.push(`FAILED: ${fromRel} -> ${toRel} (${err.message})`);
    return 'failed';
  }
}

// Remove empty folders left behind under dir (not dir itself).
function removeEmptyFolders(dir) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory() || entry.name === '_Packs') continue;
    const sub = path.join(dir, entry.name);
    removeEmptyFolders(sub);
    try { if (fs.readdirSync(sub).length === 0) fs.rmdirSync(sub); } catch { /* leave it */ }
  }
}

function saveJsonAtomic(file, data) {
  const tmp = file + '.tmp';
  fs.writeFileSync(tmp, JSON.stringify(data, null, 2), 'utf8');
  fs.renameSync(tmp, file);
}

function timestamp() {
  const d = new Date(), p = n => String(n).padStart(2, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

const csvCell = v => /[",\r\n]/.test(String(v)) ? `"${String(v).replace(/"/g, '""')}"` : String(v);

function main() {
  if (!fs.existsSync(ROOT)) {
    console.error(`Folder not found: ${ROOT}`);
    process.exit(1);
  }
  const libFiles = fs.readdirSync(ROOT).filter(f => /^animation-library-\d+\.json$/.test(f));
  if (libFiles.length === 0) {
    console.error(`No animation-library-XX.json in ${ROOT}.\nPoint this at the folder you download into (the one with rig_XX and _GIF).`);
    process.exit(1);
  }

  const known  = loadKnownCategories();
  const errors = [];
  const preview = [['Category', 'Mixamo name', 'Description', 'New FBX path']];
  const totals = { moved: 0, already: 0, same: 0, missing: 0, conflict: 0, failed: 0, fromRules: 0 };

  console.log(UNDO ? 'Moving animations back...' : PREVIEW ? 'Building preview (nothing is moved)...' : 'Sorting animations...');

  for (const libName of libFiles) {
    const libPath = path.join(ROOT, libName);
    const library = JSON.parse(fs.readFileSync(libPath, 'utf8'));
    const entries = Array.isArray(library.animations) ? library.animations : [];
    let changed = false;

    for (const e of entries) {
      if (e.pack || !e.fbx_file) continue;                       // packs stay as they are
      const m = /^(rig_\d+)\/Animations\/(.+)$/.exec(e.fbx_file.replace(/\\/g, '/'));
      if (!m) continue;
      const rigDir  = m[1];
      const fbxName = path.posix.basename(m[2]);
      const gifRel  = e.gif_file ? e.gif_file.replace(/\\/g, '/') : null;
      const gifName = gifRel ? path.posix.basename(gifRel) : null;

      let parts = [];
      if (!UNDO) {
        let category = known[e.id];
        if (!category) { category = classify(e.name, e.description); totals.fromRules++; }
        parts = categoryParts(category);
      }
      const newFbx = posix(rigDir, 'Animations', ...parts, fbxName);
      const newGif = gifName ? posix('_GIF', ...parts, gifName) : null;

      if (PREVIEW) {
        preview.push([parts.join('\\'), e.name || '', e.description || '', newFbx]);
        continue;
      }

      const r = moveFile(e.fbx_file.replace(/\\/g, '/'), newFbx, errors);
      totals[r]++;
      if (r === 'moved' || r === 'already' || r === 'same') {
        if (gifRel && newGif && gifRel !== newGif) {
          moveFile(gifRel, newGif, errors);
          if (fs.existsSync(abs(newGif))) { e.gif_file = newGif; changed = true; }
        }
        if (e.fbx_file !== newFbx) { e.fbx_file = newFbx; changed = true; }
      }
      if (r === 'moved' || r === 'already' || r === 'same') {
        if (UNDO) { if ('category' in e) { delete e.category; changed = true; } }
        else if (e.category !== parts.join('/')) { e.category = parts.join('/'); changed = true; }
      }
    }

    if (changed && !PREVIEW) {
      const backup = path.join(ROOT, libName.replace(/\.json$/, `.backup-${timestamp()}.json`));
      fs.copyFileSync(libPath, backup);
      saveJsonAtomic(libPath, library);
      console.log(`Updated ${libName} (backup: ${path.basename(backup)})`);
    }
  }

  if (PREVIEW) {
    fs.writeFileSync(PREVIEW_FILE, '\ufeff' + preview.map(r => r.map(csvCell).join(',')).join('\r\n') + '\r\n', 'utf8');
    console.log(`Preview written: ${PREVIEW_FILE} (${preview.length - 1} animations, ${totals.fromRules} sorted by keyword rules)`);
    return;
  }

  // Tidy up folders that are now empty.
  for (const d of fs.readdirSync(ROOT)) {
    if (/^rig_\d+$/.test(d)) removeEmptyFolders(path.join(ROOT, d, 'Animations'));
  }
  removeEmptyFolders(path.join(ROOT, '_GIF'));

  if (errors.length) fs.writeFileSync(ERROR_FILE, errors.join('\r\n') + '\r\n', 'utf8');
  else if (fs.existsSync(ERROR_FILE)) fs.unlinkSync(ERROR_FILE);

  console.log(`Moved: ${totals.moved}. Already in place: ${totals.same + totals.already}. Missing on disk: ${totals.missing}.`);
  if (!UNDO && totals.fromRules) console.log(`${totals.fromRules} animation(s) were not in the category list and were sorted by keyword rules.`);
  if (errors.length) console.log(`${errors.length} problem(s) listed in ${path.basename(ERROR_FILE)}.`);
  console.log('Done.');
}

main();
