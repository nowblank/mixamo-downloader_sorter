// Builds a stand-in for the user's sorted download folder from their library file
// (empty files at every path), then runs the new downloader over it.
// Expect: nothing downloaded, nothing moved, almost no network calls.
const fs = require('fs'), os = require('os'), path = require('path');
const { createMock, routeFetchTo } = require('./mock-mixamo');

(async () => {
  const libPath = process.argv[2];
  const lib = JSON.parse(fs.readFileSync(libPath, 'utf8'));
  const out = fs.mkdtempSync(path.join(os.tmpdir(), 'mxlib-'));
  for (const e of lib.animations) for (const f of [e.fbx_file, e.gif_file]) {
    const p = path.join(out, ...f.split('/')); fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, 'x');
  }
  fs.copyFileSync(libPath, path.join(out, 'animation-library-65.json'));
  // Mixamo's list, rebuilt from the library: standalone items + packs with their motions
  const catalog = lib.animations.filter(e => !e.pack).map(e => ({ id: e.id, type: 'Motion', name: e.name, description: e.description, thumbnail_animated: 'CDN/gifs/x.gif' }));
  const packs = {};
  for (const e of lib.animations.filter(e => e.pack)) {
    const p = packs[e.pack] ||= { id: e.id.includes('_') ? e.id.split('_')[0] : `pack-${Object.keys(packs).length}`, type: 'MotionPack', name: e.pack, description: e.pack_description, motions: [] };
    p.motions.push({ name: e.name, product_id: e.id.includes('_') ? undefined : e.id });
  }
  // Pack ids are "<packid>_<name>" when Mixamo gave no product id: fix the pack id from them
  const mock = await createMock({ catalog, packs: Object.values(packs) });
  const restore = routeFetchTo(mock.base);
  const d = require('../src/downloader.js');
  d.configure({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'mxdata-')) });
  const before = JSON.stringify(lib.animations.map(e => [e.id, e.fbx_file, e.gif_file]).sort());
  const t0 = Date.now();
  const stats = await d.downloadAll({ bearer: 't', characterId: '4f5d21e1-0000-4000-8000-000000000000', outputDir: out, rigBones: 65, forceRefresh: true, onProgress: () => {} });
  const ms = Date.now() - t0;
  restore(); mock.close();
  const after = JSON.parse(fs.readFileSync(path.join(out, 'animation-library-65.json'), 'utf8'));
  const afterPaths = JSON.stringify(after.animations.map(e => [e.id, e.fbx_file, e.gif_file]).sort());
  console.log(`time ${(ms / 1000).toFixed(1)} s, stats ${JSON.stringify(stats)}, requests ${JSON.stringify(mock.counts)}`);
  console.log(`library entries ${lib.animations.length} -> ${after.animations.length}, paths unchanged: ${before === afterPaths}, categories kept: ${after.animations.filter(e => e.category).length}`);
  console.log('out', out);
})().catch(e => { console.error(e); process.exit(1); });
