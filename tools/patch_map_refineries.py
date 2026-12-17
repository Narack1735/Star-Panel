#!/usr/bin/env python3
"""Add refinery bonuses to the harvestables map (harvestable_map.html).

    python3 -I tools/patch_map_refineries.py [map.html]

Re-runnable: the added block sits between <!-- scnm-refineries --> markers and is replaced on
each run, so it can be applied again after the report is regenerated or with a newer export.
The first run keeps a copy of the map as <map>.bak-before-refineries.

What it adds (the map's own code is not changed):
  - a "Refinery" button in the side panel when the selected place has a refinery
  - a "Refineries" button (top right) listing every refinery, with a best-for-ore picker
  - one popup for both: bonuses best first in green, penalties in red
"""
import json, os, re, shutil, sys

here = os.path.dirname(os.path.abspath(__file__))
map_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, '..', '..', 'harvestables_report', 'harvestable_map.html')

# the one refinery data source (also built into sc-netmon): data/sc-refinery-data.json
PLACES = {
    'mic-l1': 'mic-l1', 'mic-l2': 'mic-l2', 'mic-l5': 'mic-l5', 'cru-l1': 'cru-l1', 'hur-l1': 'hur-l1', 'hur-l2': 'hur-l2',
    'arc-l1': 'arc-l1', 'arc-l2': 'arc-l2', 'arc-l4': 'arc-l4', 'checkmate-station': 'pyr2-l4', 'orbituary': 'orbituary',
    'ruin-station': 'ruin-station', 'levski-station': 'levski',
    'stanton-pyro-gateway': 'jp-pyro', 'stanton-nyx-gateway': 'jp-nyx', 'stanton-terra-gateway': 'jp-terra',
    'pyro-stanton-gateway': 'pyro-jp-stanton', 'pyro-nyx-gateway': 'pyro-jp-nyx',
    'nyx-pyro-gateway': 'nyx-jp-pyro', 'nyx-stanton-gateway': 'nyx-jp-stanton',
}
d = json.load(open(os.path.join(here, '..', 'data', 'sc-refinery-data.json')))
names = {o['id']: o['name'] for o in d['ores']}
refs = []
for r in d['refineries']:
    b = sorted(((names[k], v) for k, v in r['yieldBonusPct'].items() if v), key=lambda t: (-t[1], t[0]))
    refs.append({'place': PLACES[r['id']], 'name': r['name'].replace('Levski Station', 'Levski'), 'bonuses': b})
ores = sorted(names.values())
data = {r['place']: {'name': r['name'], 'b': r['bonuses']} for r in refs}

BLOCK = r'''<!-- scnm-refineries -->
<style>
  #ref-modal { position: fixed; inset: 0; z-index: 80; display: none; align-items: center; justify-content: center; background: rgba(2,6,12,.62); }
  #ref-modal.open { display: flex; }
  #ref-card { width: min(440px, 92vw); max-height: 82vh; overflow-y: auto; padding: 18px 20px; border-radius: 12px;
              background: rgba(10,16,26,.96); border: 1px solid rgba(255,255,255,.14); color: #d8e1ec; font-size: 13px; }
  #ref-card h3 { margin: 0 0 2px; font-size: 17px; color: #fff; font-weight: 600; }
  #ref-card .sub { color: #7d8ca0; font-size: 11px; text-transform: uppercase; letter-spacing: .12em; margin-bottom: 12px; }
  #ref-card .row { display: flex; justify-content: space-between; padding: 4px 0; border-bottom: 1px solid rgba(255,255,255,.05); }
  #ref-card .pos { color: #3ddc97; font-family: ui-monospace, monospace; }
  #ref-card .neg { color: #ff5d6c; font-family: ui-monospace, monospace; }
  #ref-card .none { color: #7d8ca0; font-size: 12px; margin-top: 8px; }
  #ref-card .x { float: right; cursor: pointer; color: #7d8ca0; font-size: 18px; line-height: 1; border: 0; background: none; }
  #ref-card select { width: 100%; margin: 4px 0 10px; padding: 5px; background: #fff; color: #1b2633; border-radius: 4px; }
  #ref-card .st { cursor: pointer; color: #9ad3ff; }
  .ref-btn { margin-top: 10px; display: inline-block; padding: 5px 10px; border-radius: 6px; cursor: pointer; font-size: 12px;
             color: #d8e1ec; background: rgba(61,220,151,.12); border: 1px solid rgba(61,220,151,.45); }
  #ref-all { position: fixed; top: 58px; left: 16px; z-index: 40; margin-top: 0; }
  @media (max-width: 767px) { #ref-all { right: 12px; top: auto; bottom: 12px; } }
</style>
<div id="ref-modal" role="dialog" aria-modal="true"><div id="ref-card"></div></div>
<button id="ref-all" class="ref-btn" type="button">Refineries</button>
<script>
(() => {
  const REF = __DATA__;
  const ORES = __ORES__;
  const modal = document.getElementById('ref-modal');
  const card = document.getElementById('ref-card');
  const e = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const pct = (v) => (v > 0 ? '+' : '−') + Math.abs(v) + '%';
  const close = () => modal.classList.remove('open');
  modal.addEventListener('click', (ev) => { if (ev.target === modal) close(); });
  document.addEventListener('keydown', (ev) => { if (ev.key === 'Escape') close(); });

  function station(id) {
    const r = REF[id];
    const rows = r.b.map(([o, v]) => `<div class="row"><span>${e(o)}</span><span class="${v > 0 ? 'pos' : 'neg'}">${pct(v)}</span></div>`).join('');
    card.innerHTML = `<button class="x" aria-label="Close">×</button><h3>${e(r.name)}</h3><div class="sub">Refinery · ore yield bonus</div>`
      + (rows || '<div class="none">No bonuses or penalties.</div>')
      + `<div class="none">Ores not listed: no bonus.</div>`;
    card.querySelector('.x').onclick = close;
    modal.classList.add('open');
  }

  function all() {
    const opts = ORES.map((o) => `<option>${e(o)}</option>`).join('');
    card.innerHTML = `<button class="x" aria-label="Close">×</button><h3>Refineries</h3><div class="sub">Best refinery for an ore</div>
      <select id="ref-ore">${opts}</select><div id="ref-best"></div>
      <div class="sub" style="margin-top:14px">All refineries</div>`
      + Object.entries(REF).sort((a, b) => a[1].name.localeCompare(b[1].name))
          .map(([id, r]) => `<div class="row"><span class="st" data-id="${id}">${e(r.name)}</span><span class="pos">${r.b.length ? pct(r.b[0][1]) + ' ' + e(r.b[0][0]) : ''}</span></div>`).join('');
    const sel = card.querySelector('#ref-ore');
    const best = () => {
      const o = sel.value;
      const list = Object.values(REF).map((r) => [r.name, (r.b.find((x) => x[0] === o) || [o, 0])[1]])
        .sort((a, b) => b[1] - a[1]).slice(0, 3);
      card.querySelector('#ref-best').innerHTML = list.map(([n, v]) =>
        `<div class="row"><span>${e(n)}</span><span class="${v > 0 ? 'pos' : v < 0 ? 'neg' : ''}">${v ? pct(v) : '0%'}</span></div>`).join('');
    };
    sel.onchange = best; best();
    card.querySelectorAll('.st').forEach((s) => (s.onclick = () => station(s.dataset.id)));
    card.querySelector('.x').onclick = close;
    modal.classList.add('open');
  }
  document.getElementById('ref-all').onclick = all;

  // a "Refinery" button under the selected place's heading, when it has one
  const original = window.renderInspector;
  if (typeof original === 'function') {
    window.renderInspector = function () {
      const r = original.apply(this, arguments);
      try {
        const id = typeof selectedBodyId !== 'undefined' ? selectedBodyId : null;
        if (id && REF[id]) {
          const h = document.querySelector('#panel h2');
          if (h && !document.getElementById('ref-here')) {
            const b = document.createElement('button');
            b.id = 'ref-here'; b.type = 'button'; b.className = 'ref-btn';
            const top = REF[id].b[0];
            b.textContent = 'Refinery' + (top ? ` · best ${top[0]} ${pct(top[1])}` : '');
            b.onclick = () => station(id);
            h.parentElement.appendChild(b);
          }
        }
      } catch (err) { console.warn('refinery button', err); }
      return r;
    };
    setTimeout(() => window.renderInspector(), 0);
  }
})();
</script>
<!-- /scnm-refineries -->
'''.replace('__DATA__', json.dumps(data, ensure_ascii=False)).replace('__ORES__', json.dumps(ores))

html = open(map_path, encoding='utf-8').read()
if '<!-- scnm-refineries -->' in html:
    html = re.sub(r'<!-- scnm-refineries -->.*?<!-- /scnm-refineries -->\n?', '', html, flags=re.S)
else:
    bak = map_path + '.bak-before-refineries'
    if not os.path.exists(bak):
        shutil.copy2(map_path, bak)
if html.count('</body>') != 1:
    sys.exit('map has no single </body>; not patched')
html = html.replace('</body>', BLOCK + '</body>')
open(map_path, 'w', encoding='utf-8').write(html)
print('map patched:', len(data), 'refineries ->', os.path.normpath(map_path))
