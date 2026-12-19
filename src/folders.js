// Helpers for checking that the chosen folder is the animations folder.
const fs = require('fs');
const path = require('path');

const LIB_RE = /^animation-library(-\d+)?\.json$/;

function hasLibrary(dir) {
  try { return fs.readdirSync(dir).some(n => LIB_RE.test(n)); } catch { return false; }
}

// When the chosen folder has no library but a folder inside it has one, the
// user most likely picked the folder above their animations folder.
function libraryFolderBelow(dir) {
  if (hasLibrary(dir)) return null;
  let names = [];
  try { names = fs.readdirSync(dir, { withFileTypes: true }).filter(d => d.isDirectory()).map(d => d.name); } catch { return null; }
  for (const n of names) if (hasLibrary(path.join(dir, n))) return path.join(dir, n);
  return null;
}

function wrongFolderMessage(dir, below) {
  return `The folder "${dir}" has no animation library, but the folder inside it, "${path.basename(below)}", has one. ` +
    'Click Choose and pick that folder instead, so nothing is downloaded twice.';
}

module.exports = { hasLibrary, libraryFolderBelow, wrongFolderMessage };
