// Checks the "My library" scan: counts, missing, empty and damaged files,
// files not in the library, and moving damaged files aside.
//   node test/library-test.js [animation-library-65.json]
// With a library file, it builds a stand-in folder from it (made-up file
// contents, same paths). Without one, it makes a small library itself.
const fs = require('fs'), os = require('os'), path = require('path');
const { scanLibrary, moveAside } = require('../src/library.js');

const FBX = Buffer.concat([Buffer.from('Kaydara FBX Binary  \0\x1a\0', 'latin1'), Buffer.alloc(4000, 7)]);
const GIF = Buffer.concat([Buffer.from('GIF89a', 'latin1'), Buffer.alloc(500, 1)]);
const results = [];
const check = (name, ok, detail = '') => { results.push(ok); console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`); };

function buildFolder(entries) {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), 'mxlibview-'));
  for (const e of entries) {
    for (const [f, buf] of [[e.fbx_file, FBX], [e.gif_file, GIF]]) {
      if (!f) continue;
      const p = path.join(out, ...f.split('/'));
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.writeFileSync(p, buf);
    }
  }
  fs.writeFileSync(path.join(out, 'animation-library-65.json'), JSON.stringify({ animations: entries }));
  return out;
}

(async () => {
  let entries;
  if (process.argv[2]) entries = JSON.parse(fs.readFileSync(process.argv[2], 'utf8')).animations;
  else {
    entries = [];
    for (let i = 0; i < 40; i++) entries.push({ id: `id${i}`, name: `Anim ${i}`, description: `Anim ${i}`, pack: null,
      fbx_file: `rig_65/Animations/${i % 2 ? 'Dance/Hip Hop' : 'Locomotion/Run'}/Anim ${i}.fbx`, gif_file: `_GIF/${i % 2 ? 'Dance/Hip Hop' : 'Locomotion/Run'}/Anim ${i}.gif` });
    for (let i = 0; i < 6; i++) entries.push({ id: `p_${i}`, name: `move ${i}`, description: `move ${i}`, pack: 'Test Pack',
      fbx_file: `rig_65/_Packs/Test Pack/move ${i}.fbx`, gif_file: `_GIF/_Packs/Test Pack/move ${i}.gif` });
  }
  const out = buildFolder(entries);
  const abs = r => path.join(out, ...r.split('/'));

  let t0 = Date.now();
  let r = await scanLibrary(out, { deep: true });
  const s = r.summary;
  check('clean folder: every file OK', s.animations === entries.length && s.fbxOk === entries.length && s.gifOk === entries.length && !r.extras.length,
    `${s.animations} animations, ${s.packs} packs, checked in ${((Date.now() - t0) / 1000).toFixed(1)} s`);

  // Break some files
  const std = entries.filter(e => !e.pack);
  fs.unlinkSync(abs(std[0].fbx_file));                       // missing FBX
  fs.writeFileSync(abs(std[1].fbx_file), '');                // empty FBX
  fs.writeFileSync(abs(std[2].fbx_file), '<html>error</html>'.repeat(100)); // not an FBX
  fs.writeFileSync(abs(std[3].fbx_file), FBX.subarray(0, 300)); // cut off
  fs.unlinkSync(abs(std[4].gif_file));                       // missing GIF
  fs.writeFileSync(abs(std[5].gif_file), 'nope');            // damaged GIF
  fs.writeFileSync(path.join(path.dirname(abs(std[6].fbx_file)), 'My own copy.fbx'), FBX); // not in the library

  const quick = await scanLibrary(out, { deep: false });
  check('quick look finds missing and empty files', quick.summary.fbxMissing === 1 && quick.summary.fbxBad === 1 && quick.summary.gifMissing === 1,
    JSON.stringify({ fbxMissing: quick.summary.fbxMissing, fbxBad: quick.summary.fbxBad, gifMissing: quick.summary.gifMissing }));

  r = await scanLibrary(out, { deep: true });
  const by = Object.fromEntries(r.items.map(i => [i.id, i]));
  const ok = by[std[0].id].fbxStatus === 'missing' && by[std[1].id].fbxStatus === 'empty' && by[std[2].id].fbxStatus === 'damaged'
    && by[std[3].id].fbxStatus === 'damaged' && by[std[4].id].gifStatus === 'missing' && by[std[5].id].gifStatus === 'damaged';
  check('full check finds damaged FBX and GIF files', ok && r.summary.fbxBad === 3 && r.summary.gifBad === 1,
    `fbx bad ${r.summary.fbxBad}, gif bad ${r.summary.gifBad}`);
  check('file not in the library is listed', r.extras.length === 1 && r.extras[0].endsWith('My own copy.fbx'), r.extras.join(', '));
  check('categories and packs are grouped', by[std[0].id].group.includes('/') && r.items.some(i => i.group.startsWith('Packs/')));

  // Move damaged files aside: nothing deleted, folder keeps the same sub-folders
  const bad = r.items.flatMap(i => [['empty', 'damaged'].includes(i.fbxStatus) ? i.fbx : null, ['empty', 'damaged'].includes(i.gifStatus) ? i.gif : null]).filter(Boolean);
  const m = moveAside(out, [...bad, '../outside.fbx', 'animation-library-65.json']);
  const moved = fs.readdirSync(m.folder, { recursive: true }).filter(f => /\.(fbx|gif)$/.test(f));
  r = await scanLibrary(out, { deep: true });
  check('damaged files moved aside, others untouched', m.moved === 4 && moved.length === 4 && r.summary.fbxBad === 0 && r.summary.gifBad === 0
    && r.summary.fbxMissing === 4 && fs.existsSync(path.join(out, 'animation-library-65.json')), `${m.moved} moved`);

  const failed = results.filter(x => !x).length;
  console.log(failed ? `\n${failed} check(s) failed` : '\nAll checks passed');
  console.log('out', out);
  process.exit(failed ? 1 : 0);
})().catch(e => { console.error(e); process.exit(1); });
