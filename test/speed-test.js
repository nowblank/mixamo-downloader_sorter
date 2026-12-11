// Compares the old downloader with the new one against the mock Mixamo.
// Usage: node test/speed-test.js <path to old downloader.js>
const fs = require('fs'), os = require('os'), path = require('path');
const { createMock, routeFetchTo, makeCatalog } = require('./mock-mixamo');
const CHAR = '4f5d21e1-0000-4000-8000-000000000000';

async function run(label, modPath, n, packs, packSize, opts = {}) {
  const { catalog, packs: p } = makeCatalog(n, packs, packSize);
  const mock = await createMock({ catalog, packs: p, ...opts.mock });
  const restore = routeFetchTo(mock.base);
  const out = fs.mkdtempSync(path.join(os.tmpdir(), 'mx-'));
  delete require.cache[require.resolve(modPath)];
  const d = require(modPath);
  if (d.configure) d.configure({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'mxdata-')) });
  else { try { fs.unlinkSync(path.join(path.dirname(modPath), '..', 'animations-cache.json')); } catch {} }
  const t0 = Date.now();
  const stats = await d.downloadAll({ bearer: 'tok', characterId: CHAR, outputDir: out, rigBones: 65, forceRefresh: true, onProgress: () => {} });
  const ms = Date.now() - t0;
  restore(); mock.close();
  const files = [];
  (function walk(dir) { for (const e of fs.readdirSync(dir, { withFileTypes: true })) { const f = path.join(dir, e.name); e.isDirectory() ? walk(f) : files.push(path.relative(out, f)); } })(out);
  console.log(`${label}: ${(ms / 1000).toFixed(1)} s, stats ${JSON.stringify(stats)}, requests ${JSON.stringify(mock.counts)}, overlapping exports ${mock.overlaps}, fbx ${files.filter(f => f.endsWith('.fbx')).length}, gif ${files.filter(f => f.endsWith('.gif')).length}`);
  return { out, files, ms, mock };
}

(async () => {
  const oldPath = process.argv[2];
  const N = +(process.env.N || 30), P = 2, PS = 4;
  // Optional: pass the path of an older downloader.js to compare speeds
  const o = oldPath ? await run('old', oldPath, N, P, PS) : null;
  const n = await run('new', path.join(__dirname, '..', 'src', 'downloader.js'), N, P, PS);
  if (o) console.log(`speed-up: ${(o.ms / n.ms).toFixed(2)}x`);
  console.log('sample new paths:', n.files.filter(f => f.includes('Animations')).slice(0, 6));
  const r = await run('new with 429s', path.join(__dirname, '..', 'src', 'downloader.js'), 12, 0, 0, { mock: { fail429Every: 9 } });
})().catch(e => { console.error(e); process.exit(1); });
