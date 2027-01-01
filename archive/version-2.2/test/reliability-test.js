// Checks how the downloader copes with things that go wrong on real runs.
// Uses the simulated Mixamo in mock-mixamo.js, never the real site.
//   node test/reliability-test.js
const fs = require('fs'), os = require('os'), path = require('path');
const { createMock, routeFetchTo, makeCatalog } = require('./mock-mixamo');
const d = require('../src/downloader.js');

const CHAR = '4f5d21e1-0000-4000-8000-000000000000';
const tmp = (p) => fs.mkdtempSync(path.join(os.tmpdir(), p));
d.configure({ dataDir: tmp('mxdata-') });
const results = [];
const check = (name, ok, detail = '') => { results.push(ok); console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  (' + detail + ')' : ''}`); };
const files = (dir) => { const out = []; (function walk(x) { for (const e of fs.readdirSync(x, { withFileTypes: true })) { const f = path.join(x, e.name); e.isDirectory() ? walk(f) : out.push(path.relative(dir, f).replace(/\\/g, '/')); } })(dir); return out; };

async function withMock(opts, fn) {
  const mock = await createMock({ jobMs: 300, latency: { file: 50, gif: 20, product: 20, monitor: 20, export: 20, list: 20 }, ...opts });
  const restore = routeFetchTo(mock.base);
  try { return await fn(mock); } finally { restore(); mock.close(); }
}
const run = (out, extra = {}) => d.downloadAll({ bearer: 'token-A', characterId: CHAR, outputDir: out, rigBones: 65, forceRefresh: true, onProgress: () => {}, ...extra });

(async () => {
  // 1. Login runs out in the middle of a run: the run waits for a new login and carries on
  {
    const { catalog } = makeCatalog(8);
    const expired = new Set();
    await withMock({ catalog, expiredTokens: expired }, async (mock) => {
      const out = tmp('mx1-');
      let done = 0, asked = 0;
      const stats = await run(out, {
        onProgress: (e) => { if (e.type === 'done' && ++done === 3) expired.add('token-A'); },
        renewLogin: async (old) => { asked++; await new Promise(r => setTimeout(r, 300)); return old === 'token-A' ? 'token-B' : null; },
      });
      check('expired login: asks once, finishes the run', stats.downloaded === 8 && stats.failed === 0 && asked === 1, `downloaded ${stats.downloaded}, asked ${asked}, 401s ${mock.counts['401'] || 0}`);
    });
  }

  // 2. Without a way to log in again, an expired login stops the run with a clear message
  {
    const { catalog } = makeCatalog(3);
    await withMock({ catalog, expiredTokens: new Set(['token-A']) }, async () => {
      let msg = '';
      try { await run(tmp('mx2-')); } catch (e) { msg = e.message; }
      check('expired login with no renewal stops with a message', /log in again/i.test(msg), msg.slice(0, 60));
    });
  }

  // 3. A file that keeps failing is tried again at the end of the run
  {
    const { catalog } = makeCatalog(6);
    await withMock({ catalog, failFiles: { 'Jumping': 5 } }, async (mock) => {
      const errors = [];
      const stats = await run(tmp('mx3-'), { onProgress: (e) => { if (e.type === 'error') errors.push(e.name); } });
      check('failed item is retried and succeeds', stats.downloaded === 6 && stats.failed === 0 && errors.length === 1, `downloaded ${stats.downloaded}, failed ${stats.failed}, errors seen ${errors.length}, 500s ${mock.counts.file500}`);
    });
  }

  // 4. Stop during a long "slow down" wait returns quickly
  {
    const { catalog } = makeCatalog(10);
    await withMock({ catalog, fail429Every: 4, retryAfter: 100 }, async () => {
      const ac = new AbortController();
      const t0 = Date.now();
      setTimeout(() => ac.abort(), 1500);
      let stats, err;
      try { stats = await run(tmp('mx4-'), { abortSignal: ac.signal }); } catch (e) { err = e; }
      const s = (Date.now() - t0) / 1000;
      check('Stop ends a 100 s wait at once', s < 8 && !err && stats.failed === 0, `${s.toFixed(1)} s, failed ${stats?.failed}, ${err ? err.message : 'no error'}`);
    });
  }

  // 5. A new animation with the same description never takes over an existing file
  {
    const desc = 'Turn Left';
    const mk = (id, name) => ({ id, type: 'Motion', name, description: desc, character_type: 'human', thumbnail_animated: `CDN/gifs/${id}.gif` });
    const id10 = '00000000-0000-4000-8000-000000000010', id20 = '00000000-0000-4000-8000-000000000020', id30 = '00000000-0000-4000-8000-000000000030';
    await withMock({ catalog: [mk(id20, 'Walk Turn'), mk(id30, 'Walk Turn')] }, async () => {
      const out = tmp('mx5-');
      await run(out);
      const before = d.loadLibrary(path.join(out, 'animation-library-65.json'));
      const p20 = before[id20].fbx_file, p30 = before[id30].fbx_file;
      fs.writeFileSync(path.join(out, ...p20.split('/')), 'twenty');
      fs.writeFileSync(path.join(out, ...p30.split('/')), 'thirty');
      d.clearCache();
      await withMock({ catalog: [mk(id10, 'Walk Turn'), mk(id20, 'Walk Turn'), mk(id30, 'Walk Turn')] }, async () => {
        const stats = await run(out);
        const after = d.loadLibrary(path.join(out, 'animation-library-65.json'));
        const kept = after[id20].fbx_file === p20 && after[id30].fbx_file === p30;
        const content = fs.readFileSync(path.join(out, ...p20.split('/')), 'utf8') === 'twenty' && fs.readFileSync(path.join(out, ...p30.split('/')), 'utf8') === 'thirty';
        const own = after[id10].fbx_file !== p20 && after[id10].fbx_file !== p30;
        check('names stay put when Mixamo adds a twin', kept && content && own && stats.downloaded === 1, `new one saved as ${path.posix.basename(after[id10].fbx_file)}`);
      });
    });
  }

  // 6. Choosing the folder above the animations folder is refused, nothing moves
  {
    const { catalog } = makeCatalog(2);
    await withMock({ catalog }, async () => {
      const parent = tmp('mx6-');
      const real = path.join(parent, 'Animations');
      fs.mkdirSync(path.join(real, 'rig_65', 'Animations'), { recursive: true });
      fs.writeFileSync(path.join(real, 'animation-library-65.json'), JSON.stringify({ animations: [] }));
      fs.writeFileSync(path.join(parent, 'my character.fbx'), 'mine');
      let msg = '';
      try { await run(parent); } catch (e) { msg = e.message; }
      const untouched = fs.existsSync(path.join(real, 'animation-library-65.json')) && fs.existsSync(path.join(parent, 'my character.fbx')) && !fs.existsSync(path.join(parent, 'rig_25'));
      check('parent folder is refused and left as it is', /pick that folder/i.test(msg) && untouched, msg.slice(0, 70));
    });
  }

  // 7. A damaged library: the backup is used; with no backup the run stops and changes nothing
  {
    const { catalog } = makeCatalog(4);
    await withMock({ catalog }, async () => {
      const out = tmp('mx7-');
      await run(out);                       // makes the library
      await run(out);                       // makes the backup (.bak)
      const lib = path.join(out, 'animation-library-65.json');
      fs.writeFileSync(lib, '{ "animations": [ {"id": "broken"');
      const stats = await run(out);
      const ok1 = stats.downloaded === 0 && Object.keys(d.loadLibrary(lib)).length === 4 && fs.readdirSync(out).some(f => f.includes('.damaged-'));
      fs.writeFileSync(lib, 'not json'); fs.unlinkSync(lib + '.bak');
      let msg = '';
      try { await run(out); } catch (e) { msg = e.message; }
      const ok2 = /could not be read/.test(msg) && fs.readFileSync(lib, 'utf8') === 'not json';
      check('damaged library: backup used, else stop without overwriting', ok1 && ok2, `restored ${ok1}, stopped safely ${ok2}`);
    });
  }

  // 8. Two motions in one pack whose names differ only by case get two files
  {
    const pack = { id: '11111111-0000-4000-8000-000000000001', type: 'MotionPack', name: 'Case Pack', description: 'a, b',
      thumbnail_animated: 'CDN/gifs/p.gif', motions: [{ name: 'Idle' }, { name: 'idle' }, { name: 'Walk' }] };
    await withMock({ catalog: [], packs: [pack] }, async () => {
      const out = tmp('mx8-');
      const stats = await run(out);
      const fbx = files(out).filter(f => f.endsWith('.fbx')).map(f => f.toLowerCase());
      const unique = new Set(fbx).size === fbx.length;
      const again = await run(out);
      check('pack names unique on Windows, nothing downloaded twice', fbx.length === 3 && unique && stats.downloaded === 3 && again.downloaded === 0, fbx.join(', '));
    });
  }

  // 9. Leftover pieces of cut-off downloads are cleaned up and the file is fetched again
  {
    const { catalog } = makeCatalog(2);
    await withMock({ catalog }, async () => {
      const out = tmp('mx9-');
      await run(out);
      const lib = d.loadLibrary(path.join(out, 'animation-library-65.json'));
      const one = Object.values(lib)[0].fbx_file;
      const abs = path.join(out, ...one.split('/'));
      fs.renameSync(abs, abs + '.part');
      const stats = await run(out);
      check('unfinished .part file removed and downloaded again', !fs.existsSync(abs + '.part') && fs.existsSync(abs) && stats.downloaded === 1);
    });
  }

  const failed = results.filter(r => !r).length;
  console.log(failed ? `\n${failed} check(s) failed` : '\nAll checks passed');
  process.exit(failed ? 1 : 0);
})().catch(e => { console.error(e); process.exit(1); });
