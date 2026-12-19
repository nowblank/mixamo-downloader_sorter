// "My library" tab: browse what has been downloaded and check every file.
// Uses helpers from renderer.js ($, store, addLog, outputInput, webview, busy).
(() => {
  const PAGE = 150;
  const view = $('libraryView');
  const els = {
    rig: $('libRig'), search: $('libSearch'), filter: $('libFilter'), check: $('libCheck'), refresh: $('libRefresh'),
    summary: $('libSummary'), groups: $('libGroups'), list: $('libList'),
    progress: $('libProgress'), progressFill: $('libProgressFill'), progressText: $('libProgressText'),
  };
  let data = null;          // last scan result
  let group = '';           // '' = all, '!problems' = only items with problems, else a folder
  let shown = PAGE;
  let openId = null;        // row whose details are open
  let scanning = false;

  // ── Tabs ─────────────────────────────────────────────────────
  function showTab(lib) {
    $('tabMixamo').classList.toggle('active', !lib);
    $('tabLibrary').classList.toggle('active', lib);
    $('browserBar').classList.toggle('hidden', lib);
    webview.classList.toggle('parked', lib);   // kept loaded, so the login stays
    view.classList.toggle('hidden', !lib);
    store.set('tab', lib ? 'library' : 'mixamo');
    if (lib && (!data || data.root !== currentRoot())) scan(false);
  }
  $('tabMixamo').addEventListener('click', () => showTab(false));
  $('tabLibrary').addEventListener('click', () => showTab(true));

  const currentRoot = () => outputInput.value;

  // ── Scanning ─────────────────────────────────────────────────
  window.api.onLibraryProgress(({ done, total }) => {
    if (!scanning) return;
    els.progressFill.style.width = (total ? done / total * 100 : 0).toFixed(1) + '%';
    els.progressText.textContent = `${done} of ${total}`;
  });

  async function scan(deep) {
    if (scanning) return;
    scanning = true;
    els.check.disabled = true; els.refresh.disabled = true;
    els.progress.classList.remove('hidden');
    els.progressText.textContent = deep ? 'Checking files...' : 'Reading the library...';
    els.progressFill.style.width = '0%';
    const bones = els.rig.value || store.get('libRig', '');
    const r = await window.api.libraryScan({ outputDir: currentRoot(), bones, deep });
    scanning = false;
    els.check.disabled = false; els.refresh.disabled = false;
    els.progress.classList.add('hidden');
    if (!r.ok) { data = null; renderMessage(`Could not read the library: ${r.error}`); return; }
    data = r;
    data.root = currentRoot();
    fillRigs();
    if (deep) {
      const s = r.summary, bad = s.fbxMissing + s.fbxBad + s.gifMissing + s.gifBad;
      addLog(bad ? `Checked ${s.animations} animations: ${bad} file problem${bad === 1 ? '' : 's'} found.` : `Checked ${s.animations} animations: every file is OK.`, bad ? 'skip' : 'ok');
    }
    render();
  }

  function fillRigs() {
    els.rig.textContent = '';
    for (const b of data.rigs) {
      const o = document.createElement('option');
      o.value = b; o.textContent = `rig_${b}`;
      els.rig.appendChild(o);
    }
    if (data.bones) els.rig.value = String(data.bones);
    els.rig.classList.toggle('hidden', data.rigs.length < 2);
  }

  els.rig.addEventListener('change', () => { store.set('libRig', els.rig.value); group = ''; scan(!!data?.deep); });
  els.refresh.addEventListener('click', () => scan(false));
  els.check.addEventListener('click', () => scan(true));
  els.search.addEventListener('input', () => { shown = PAGE; renderList(); });
  els.filter.addEventListener('change', () => { shown = PAGE; renderList(); });

  // After a download, sort or folder change, the library view is read again
  window.addEventListener('job-finished', () => { if (!view.classList.contains('hidden')) scan(false); else data = null; });
  outputInput.addEventListener('change', () => { data = null; });

  // ── Helpers ──────────────────────────────────────────────────
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const mb = (n) => n >= 1073741824 ? (n / 1073741824).toFixed(2) + ' GB' : (n / 1048576).toFixed(n >= 10485760 ? 0 : 1) + ' MB';
  const gifUrl = (rel) => 'mixlib://gif/' + rel.split('/').map(encodeURIComponent).join('/');
  const hasProblem = (it) => it.fbxStatus !== 'ok' || it.gifStatus !== 'ok';
  const STATUS = { missing: 'missing', empty: 'empty', damaged: 'damaged' };

  function renderMessage(text) {
    els.summary.textContent = ''; els.groups.textContent = ''; els.list.textContent = '';
    els.list.appendChild(el('div', 'lib-empty', text));
  }

  function render() {
    if (!data) return;
    if (data.noLibrary) {
      renderMessage('This folder has no animation library yet. Choose your animations folder on the right (the one with rig_65 and _GIF), or download some animations first.');
      return;
    }
    renderSummary();
    renderGroups();
    renderList();
  }

  // ── Summary and fixes ────────────────────────────────────────
  function renderSummary() {
    const s = data.summary;
    els.summary.textContent = '';
    const cards = el('div', 'lib-cards');
    const card = (v, l) => { const c = el('div', 'lib-card'); c.append(el('div', 'v', String(v)), el('div', 'l', l)); cards.appendChild(c); };
    card(s.animations, 'animations');
    card(new Set(data.items.filter(it => !it.pack && it.group !== 'Not sorted').map(it => it.group)).size, 'category folders');
    card(s.packs, 'packs');
    card(mb(s.bytes), 'of FBX files');
    els.summary.appendChild(cards);

    const missing = s.fbxMissing + s.gifMissing;
    const damaged = s.fbxBad + s.gifBad;
    if (!missing && !damaged) {
      els.summary.appendChild(el('div', 'lib-note ok', data.deep
        ? `Every file was opened and checked: all ${s.fbxOk} FBX files and ${s.gifOk} GIF previews are OK.`
        : `All ${s.fbxOk} FBX files and ${s.gifOk} GIF previews are there. Click "Check all files" to open each one and make sure none is damaged.`));
    }
    if (missing) {
      const n = el('div', 'lib-note bad');
      const what = [s.fbxMissing ? `${s.fbxMissing} FBX file${s.fbxMissing === 1 ? '' : 's'}` : '', s.gifMissing ? `${s.gifMissing} GIF preview${s.gifMissing === 1 ? '' : 's'}` : ''].filter(Boolean).join(' and ');
      n.append(el('span', null, `${what} ${missing === 1 ? 'is' : 'are'} missing. "Download all animations" fetches ${missing === 1 ? 'it' : 'them'} again.`));
      const b = el('button', 'btn btn-secondary btn-sm', 'Show them');
      b.addEventListener('click', () => { els.filter.value = 'missing'; group = ''; shown = PAGE; renderGroups(); renderList(); });
      n.appendChild(b);
      els.summary.appendChild(n);
    }
    if (damaged) {
      const n = el('div', 'lib-note bad');
      n.append(el('span', null, `${damaged} file${damaged === 1 ? ' is' : 's are'} empty or damaged.`));
      const show = el('button', 'btn btn-secondary btn-sm', 'Show them');
      show.addEventListener('click', () => { els.filter.value = 'damaged'; group = ''; shown = PAGE; renderGroups(); renderList(); });
      const fix = el('button', 'btn btn-primary btn-sm', 'Move them aside');
      fix.title = 'Moves them into a "_Damaged files" folder, so the next download fetches them again';
      fix.addEventListener('click', moveDamagedAside);
      n.append(show, fix);
      els.summary.appendChild(n);
    }
    if (data.deep && data.extras.length) {
      const d = el('details', 'lib-extras');
      d.appendChild(el('summary', null, `${data.extras.length} file${data.extras.length === 1 ? ' is' : 's are'} in the folders but not in the library (copies, or files you added). They are left alone.`));
      for (const p of data.extras.slice(0, 300)) {
        const row = el('div', null, p);
        row.title = 'Click to show in its folder';
        row.style.cursor = 'pointer';
        row.addEventListener('click', () => window.api.libraryShow(p));
        d.appendChild(row);
      }
      if (data.extras.length > 300) d.appendChild(el('div', null, `...and ${data.extras.length - 300} more`));
      els.summary.appendChild(d);
    }
  }

  async function moveDamagedAside() {
    if (busy) { addLog('Wait until the download has finished.', 'skip'); return; }
    const paths = [];
    for (const it of data.items) {
      if (it.fbx && (it.fbxStatus === 'empty' || it.fbxStatus === 'damaged')) paths.push(it.fbx);
      if (it.gif && (it.gifStatus === 'empty' || it.gifStatus === 'damaged')) paths.push(it.gif);
    }
    if (!paths.length) return;
    if (!confirm(`Move ${paths.length} empty or damaged file${paths.length === 1 ? '' : 's'} into a "_Damaged files" folder? Nothing is deleted. Then click "Download all animations" to fetch them again.`)) return;
    const r = await window.api.libraryMoveAside({ outputDir: currentRoot(), paths });
    if (!r.ok) { addLog('Error: ' + r.error, 'err'); return; }
    addLog(`Moved ${r.moved} damaged file${r.moved === 1 ? '' : 's'} to ${r.folder}. Click "Download all animations" to fetch them again.`, 'ok');
    for (const e of r.errors || []) addLog('Not moved: ' + e, 'err');
    scan(true);
  }

  // ── Category list ────────────────────────────────────────────
  function renderGroups() {
    els.groups.textContent = '';
    const counts = new Map(), problems = new Map();
    const add = (key, bad) => { counts.set(key, (counts.get(key) || 0) + 1); if (bad) problems.set(key, (problems.get(key) || 0) + 1); };
    for (const it of data.items) {
      const parts = it.group.split('/');
      const bad = hasProblem(it);
      for (let i = 1; i <= parts.length; i++) add(parts.slice(0, i).join('/'), bad);
    }
    const nProblems = data.items.filter(hasProblem).length;
    const item = (key, label, n, depth, extraCls) => {
      const g = el('div', 'lib-group' + (extraCls ? ' ' + extraCls : '') + (group === key ? ' active' : '') + (problems.get(key) ? ' has-problem' : ''));
      g.style.paddingLeft = (0.6 + depth * 0.9) + 'rem';
      g.append(el('span', null, label), el('span', 'n', String(n)));
      g.title = key || 'All animations';
      g.addEventListener('click', () => { group = key; shown = PAGE; openId = null; renderGroups(); renderList(); });
      els.groups.appendChild(g);
    };
    item('', 'All animations', data.items.length, 0, 'top');
    if (nProblems) { item('!problems', 'Problems', nProblems, 0, 'top has-problem'); }
    const keys = [...counts.keys()].sort((a, b) => {
      // categories first (A-Z), then "Not sorted", then packs
      const rank = k => k.startsWith('Packs') ? 2 : k.startsWith('Not sorted') ? 1 : 0;
      return rank(a) - rank(b) || a.localeCompare(b);
    });
    for (const k of keys) {
      const parts = k.split('/');
      item(k, parts[parts.length - 1], counts.get(k), parts.length - 1, parts.length === 1 ? 'top' : '');
    }
  }

  // ── Animation list ───────────────────────────────────────────
  function filtered() {
    const q = els.search.value.trim().toLowerCase();
    const f = els.filter.value;
    return data.items.filter(it => {
      if (group === '!problems') { if (!hasProblem(it)) return false; }
      else if (group && it.group !== group && !it.group.startsWith(group + '/')) return false;
      if (f === 'problems' && !hasProblem(it)) return false;
      if (f === 'missing' && it.fbxStatus !== 'missing' && it.gifStatus !== 'missing') return false;
      if (f === 'damaged' && !['empty', 'damaged'].includes(it.fbxStatus) && !['empty', 'damaged'].includes(it.gifStatus)) return false;
      if (f === 'nogif' && it.gifStatus === 'ok') return false;
      if (q && !(`${it.name} ${it.mixamoName} ${it.description} ${it.group}`.toLowerCase().includes(q))) return false;
      return true;
    }).sort((a, b) => a.name.localeCompare(b.name));
  }

  function badgeFor(it) {
    if (it.fbxStatus !== 'ok') return el('span', 'badge bad', `FBX ${STATUS[it.fbxStatus]}`);
    if (it.gifStatus !== 'ok') return el('span', 'badge warn', `GIF ${STATUS[it.gifStatus]}`);
    return el('span', 'badge ok', data.deep ? 'Checked' : 'OK');
  }

  function renderList() {
    if (!data || data.noLibrary) return;
    els.list.textContent = '';
    const items = filtered();
    const label = group === '' ? 'All animations' : group === '!problems' ? 'Problems' : group;
    els.list.appendChild(el('div', 'lib-head', `${label}: ${items.length} animation${items.length === 1 ? '' : 's'}`));
    if (!items.length) { els.list.appendChild(el('div', 'lib-empty', 'Nothing to show here.')); return; }
    for (const it of items.slice(0, shown)) {
      const row = el('div', 'lib-row');
      if (it.gif && it.gifStatus === 'ok') {
        const img = el('img'); img.loading = 'lazy'; img.alt = ''; img.src = gifUrl(it.gif);
        row.appendChild(img);
      } else row.appendChild(el('div', 'noimg', 'no GIF'));
      const info = el('div', 'info');
      info.append(el('div', 'nm', it.name), el('div', 'sub', it.pack ? `Pack: ${it.pack}` : it.group));
      row.append(info, badgeFor(it));
      row.addEventListener('click', () => { openId = openId === it.id ? null : it.id; renderList(); });
      els.list.appendChild(row);
      if (openId === it.id) els.list.appendChild(detail(it));
    }
    if (items.length > shown) {
      const more = el('button', 'btn btn-secondary btn-sm lib-more', `Show ${Math.min(PAGE, items.length - shown)} more of ${items.length - shown}`);
      more.addEventListener('click', () => { shown += PAGE; renderList(); });
      els.list.appendChild(more);
    }
  }

  function detail(it) {
    const d = el('div', 'lib-detail');
    if (it.gif && it.gifStatus === 'ok') { const img = el('img'); img.alt = ''; img.src = gifUrl(it.gif); d.appendChild(img); }
    const m = el('div', 'meta');
    const line = (k, v, cls) => { if (!v) return; const p = el('div'); p.append(el('span', 'k', k + ': '), el('span', cls || null, v)); m.appendChild(p); };
    line('Mixamo name', it.mixamoName);
    line('Description', it.description !== it.name ? it.description : '');
    line(it.pack ? 'Pack' : 'Folder', it.pack || it.group);
    line('FBX', `${it.fbx || 'not in the library'} (${it.fbxStatus}${it.size ? ', ' + mb(it.size) : ''})`, 'path');
    line('GIF', `${it.gif || 'none'} (${it.gifStatus})`, 'path');
    if (it.updated) line('Saved', new Date(it.updated).toLocaleString());
    const btns = el('div', 'btn-row');
    const show = el('button', 'btn btn-secondary btn-sm', 'Show in folder');
    show.addEventListener('click', (e) => { e.stopPropagation(); window.api.libraryShow(it.fbx || it.gif); });
    btns.appendChild(show);
    if (it.fbx && it.fbxStatus !== 'missing') {
      const open = el('button', 'btn btn-secondary btn-sm', 'Open FBX');
      open.title = 'Opens the file in the program Windows uses for .fbx files';
      open.addEventListener('click', async (e) => { e.stopPropagation(); const err = await window.api.libraryOpen(it.fbx); if (err) addLog(err, 'skip'); });
      btns.appendChild(open);
    }
    m.appendChild(btns);
    d.appendChild(m);
    return d;
  }

  if (store.get('tab', 'mixamo') === 'library') showTab(true);
})();
