// Deck style controls on every Star-Panel key's settings page.
//   "Deck style (all keys)": the deck-wide style, shared with the Star-Panel window's menu
//   "This key": use the deck style, or give this key its own
// Loaded after the page's own script. It adds the key's own pick ("look") to whatever the page
// saves, so the page scripts don't need to know about it.
(() => {
  const STYLES = [['mfd', 'Industrial'], ['steel', 'Cockpit steel'], ['hud', 'Glass HUD'], ['crt', 'Retro CRT']];
  let sock = null, ctx = null, action = null, settings = {}, last = null;

  const box = document.createElement('div');
  box.style.cssText = 'margin-bottom:12px;padding-bottom:10px;border-bottom:1px solid rgba(255,255,255,.12)';
  const opts = (first) => (first ? `<option value="">${first}</option>` : '') + STYLES.map(([v, n]) => `<option value="${v}">${n}</option>`).join('');
  box.innerHTML = `<label for="scnm-deck">Deck style (all keys)</label><select id="scnm-deck">${opts()}</select>
    <label for="scnm-look" style="margin-top:8px">This key</label><select id="scnm-look">${opts('Use deck style')}</select>`;
  document.body.insertBefore(box, document.body.firstChild);
  const deck = box.querySelector('#scnm-deck'), look = box.querySelector('#scnm-look');

  const send = WebSocket.prototype.send;
  WebSocket.prototype.send = function (data) {
    try {
      const m = JSON.parse(data);
      if (m.event === 'setSettings') {
        m.payload = Object.assign({}, m.payload, { look: look.value });
        last = m.payload;
        data = JSON.stringify(m);
      }
    } catch (e) { /* not JSON: pass through */ }
    if (!sock) {
      sock = this;
      sock.addEventListener('message', (ev) => {
        try {
          const m = JSON.parse(ev.data);
          if (m.event === 'sendToPropertyInspector' && m.payload && m.payload.deck_style) deck.value = m.payload.deck_style;
        } catch (e) { /* ignore */ }
      });
      // ask the plugin for the current deck style once registered
      setTimeout(() => sock.readyState === 1 && send.call(sock, JSON.stringify({ event: 'sendToPlugin', action, context: ctx, payload: { request: 'deck_style' } })), 150);
    }
    return send.call(this, data);
  };

  const connect = window.connectElgatoStreamDeckSocket;
  window.connectElgatoStreamDeckSocket = function (port, uuid, registerEvent, info, actionInfo) {
    ctx = uuid;
    try {
      const a = JSON.parse(actionInfo);
      action = a.action;
      settings = (a.payload || {}).settings || {};
      look.value = settings.look || '';
    } catch (e) { /* ignore */ }
    return connect.apply(this, arguments);
  };

  deck.onchange = () => sock && send.call(sock, JSON.stringify({ event: 'sendToPlugin', action, context: ctx, payload: { deck_style: deck.value } }));
  look.onchange = () => sock && sock.send(JSON.stringify({ event: 'setSettings', context: ctx, payload: Object.assign({}, last || settings) }));
})();
