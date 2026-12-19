// A small stand-in for Mixamo's API, used only by the tests.
// It answers the same calls the app makes, with made-up delays.
const http = require('http');

// Options for the tests:
//   expiredTokens: Set of tokens answered with 401 (a login that ran out)
//   failFiles: { "<product name>": n } fail that file's download n times with 500
//   retryAfter: seconds sent with a 429
function createMock({ catalog, packs = [], latency = {}, jobMs = 1500, fail429Every = 0, expiredTokens = new Set(), failFiles = {}, retryAfter = 1 } = {}) {
  const L = { list: 150, product: 120, export: 150, monitor: 80, file: 700, gif: 250, ...latency };
  const counts = {}; const jobs = {}; let overlaps = 0, reqNo = 0;
  const bump = k => { counts[k] = (counts[k] || 0) + 1; };
  const all = [...catalog, ...packs];
  const byId = Object.fromEntries(all.map(a => [a.id, a]));
  for (const p of packs) for (const m of p.motions) if (m.product_id && !byId[m.product_id]) byId[m.product_id] = { id: m.product_id, name: m.name, thumbnail_animated: `CDN/gifs/${m.product_id}.gif` };
  let base = '';
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, 'http://x');
    const send = (ms, code, body, type = 'application/json') => setTimeout(() => {
      res.writeHead(code, { 'content-type': type, ...(code === 429 ? { 'retry-after': String(retryAfter) } : {}) });
      res.end(type === 'application/json' ? JSON.stringify(body) : body);
    }, ms);
    reqNo++;
    const token = (req.headers.authorization || '').replace(/^Bearer /, '');
    if (url.pathname.startsWith('/api/') && expiredTokens.has(token)) { bump('401'); return send(10, 401, { error: 'expired' }); }
    if (fail429Every && url.pathname.startsWith('/api/') && reqNo % fail429Every === 0) { bump('429'); return send(10, 429, { error: 'slow down' }); }
    let m;
    if (url.pathname === '/api/v1/products') {
      bump('list');
      const page = +url.searchParams.get('page'), limit = +url.searchParams.get('limit');
      return send(L.list, 200, { results: all.slice((page - 1) * limit, page * limit), pagination: { num_pages: Math.ceil(all.length / limit) } });
    }
    if ((m = url.pathname.match(/^\/api\/v1\/products\/(.+)$/))) {
      bump('product');
      const a = byId[decodeURIComponent(m[1])];
      if (!a) return send(L.product, 404, {});
      const details = a.type === 'MotionPack'
        ? { motions: a.motions.map(x => ({ name: x.name, product_id: x.product_id, motion_id: x.product_id, gms_hash: { model_id: 1, params: [['a', 0]] } })) }
        : { gms_hash: { model_id: 1, params: [['Overdrive', 0], ['Emotion', 0]] } };
      return send(L.product, 200, { id: a.id, name: a.name, thumbnail_animated: a.thumbnail_animated, details });
    }
    if (url.pathname === '/api/v1/animations/export' && req.method === 'POST') {
      let body = ''; req.on('data', c => body += c); req.on('end', () => {
        bump('export');
        const b = JSON.parse(body);
        const j = jobs[b.character_id];
        if (j && Date.now() < j.doneAt) overlaps++;
        jobs[b.character_id] = { doneAt: Date.now() + jobMs, name: b.product_name, no: (counts.export || 0) };
        send(L.export, 202, { status: 'processing' });
      });
      return;
    }
    if ((m = url.pathname.match(/^\/api\/v1\/characters\/([^/]+)\/monitor$/))) {
      bump('monitor');
      const j = jobs[m[1]];
      if (!j) return send(L.monitor, 404, {});
      if (Date.now() < j.doneAt) return send(L.monitor, 202, { status: 'processing' });
      return send(L.monitor, 200, { status: 'completed', job_result: `${base}/files/${encodeURIComponent(j.name)}.fbx?job=${j.no}` });
    }
    if (url.pathname.startsWith('/files/')) {
      bump('file');
      const nm = decodeURIComponent(url.pathname.slice(7).replace(/\.fbx$/, ''));
      if (failFiles[nm] > 0) { failFiles[nm]--; bump('file500'); return send(10, 500, {}); }
      return send(L.file, 200, Buffer.alloc(2048, 1), 'application/octet-stream');
    }
    if (url.pathname.startsWith('/gifs/')) { bump('gif'); return send(L.gif, 200, Buffer.alloc(512, 2), 'image/gif'); }
    send(5, 404, {});
  });
  return new Promise(resolve => server.listen(0, '127.0.0.1', () => {
    base = `http://127.0.0.1:${server.address().port}`;
    resolve({ base, counts, jobs, get overlaps() { return overlaps; }, close: () => { server.closeAllConnections?.(); server.close(); } });
  }));
}

// Send the app's https://www.mixamo.com and CDN calls to the mock.
function routeFetchTo(base) {
  const real = globalThis.fetch;
  globalThis.fetch = (url, init) => {
    let u = String(url).replace('https://www.mixamo.com', base).replace(/^CDN/, base);
    return real(u, init);
  };
  return () => { globalThis.fetch = real; };
}

function makeCatalog(n, packCount = 0, packSize = 0) {
  const pad = i => String(i).padStart(4, '0');
  const names = ['Rifle Reload', 'Pistol Walk', 'Idle', 'Jumping', 'Hip Hop Dancing', 'Sword Slash', 'Death From Front', 'Sitting Idle'];
  const catalog = [];
  for (let i = 0; i < n; i++) {
    const nm = names[i % names.length];
    catalog.push({ id: `00000000-0000-4000-8000-00000000${pad(i)}`, type: 'Motion', name: nm,
      description: i < names.length ? nm : `${nm} ${i}`, character_type: 'human', thumbnail_animated: `CDN/gifs/${i}.gif` });
  }
  const packs = [];
  for (let p = 0; p < packCount; p++) {
    packs.push({ id: `11111111-0000-4000-8000-00000000${pad(p)}`, type: 'MotionPack', name: `Test Pack ${p}`,
      description: 'a, b', thumbnail_animated: `CDN/gifs/pack${p}.gif`,
      motions: Array.from({ length: packSize }, (_, k) => ({ name: `pack ${p} move ${k}`, product_id: `22222222-0000-4000-8000-0000${pad(p)}${pad(k)}` })) });
  }
  return { catalog, packs };
}

module.exports = { createMock, routeFetchTo, makeCatalog };
