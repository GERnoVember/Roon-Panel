// Roon Panel Web – Oberfläche. Spricht nur mit dem eigenen Dienst (gleiche Adresse):
// Ereignisse über /events (Server-Sent Events), Befehle über POST /api.
'use strict';

const HISTORY_ROWS = 20;
const $ = (id) => document.getElementById(id);

const S = {
  zones: new Map(),
  chosen: localStorage.getItem('zone') || null, // null = automatisch
  shown: null,
  status: 'Verbinde …',
  needsAuth: null,
  ratings: new Map(),   // Titelschlüssel → -2 unbekannt, -1 nicht in Bibliothek, 0..10
  sources: new Map(),   // Titelschlüssel → Streaminganbieter (bei -1)
  version: '',
  ratingBusy: new Set(),
  ratingAsked: null,
  zq: null,             // Titel der Wiedergabeliste der Zone: { zone, queue } oder { zone, error }
  historyBusy: new Set(),
  queue: null,          // { zone, items } oder { zone, error }
  sheet: null,          // 'queue' | 'zones'
  lastKey: null,
  volDrag: 0,
  connected: false,
  wake: localStorage.getItem('wake') !== 'off',
};

// ------------------------------------------------------------------ Dienst

function api(body) {
  return fetch('api', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
    .catch(() => toast('Dienst nicht erreichbar'));
}

let es = null;
function connect() {
  if (es) es.close();
  es = new EventSource('events');
  const on = (name, fn) => es.addEventListener(name, (e) => { try { fn(JSON.parse(e.data)); } catch (err) { console.error(name, err); } });
  on('hello', (d) => {
    S.connected = true;
    S.status = d.status || '';
    S.needsAuth = d.needs_auth;
    const now = performance.now();
    S.zones = new Map(d.zones.map((z) => { z._seekAt = now; return [z.id, z]; }));
    S.version = d.version || '';
    for (const [k, v] of Object.entries(d.ratings || {})) { S.ratings.set(k, v.stars); if (v.source) S.sources.set(k, v.source); }
    render();
  });
  on('status', (d) => { S.status = d.text; if (d.text.startsWith('Verbunden')) S.needsAuth = null; render(); });
  on('needs_auth', (d) => { S.needsAuth = d.core; render(); });
  on('reset', () => { S.zones.clear(); render(); });
  on('zone', (z) => { z._seekAt = performance.now(); S.needsAuth = null; S.zones.set(z.id, z); render(); });
  on('removed', (d) => { S.zones.delete(d.id); render(); });
  on('seek', (d) => {
    const z = S.zones.get(d.zone);
    if (z) { z.seek = d.seek; z._seekAt = performance.now(); if (d.zone === S.shown) renderTime(); }
  });
  on('rating', (d) => {
    S.ratingBusy.delete(d.key);
    S.ratings.set(d.key, d.stars);
    if (d.source) S.sources.set(d.key, d.source);
    if (d.error) console.warn('Bewertung:', d.error);
    const z = cur();
    if (z && z.key === d.key) { renderRating(); if (d.stars >= 0) syncHistoryRating(d.stars); }
  });
  on('zone_queue', (d) => {
    if (S.sheet !== 'queue' || d.zone !== S.shown) return;
    S.zq = d;
    renderQueue();
  });
  on('history_rating', (d) => {
    S.historyBusy.delete(d.library_id);
    for (const h of allRated()) if (h.library_id === d.library_id && d.stars !== -2) h.rating = d.stars;
    if (d.error) toast('Bewertung nicht gespeichert');
    if (S.sheet === 'queue') renderQueue();
  });
  on('jump', (d) => {
    // Kein schrittweises Zurück: klappt der direkte Sprung nicht, bleibt die Wiedergabe unverändert
    if (d.error) toast(`Sprung nicht möglich: „${d.title}“ (${d.error})`);
    else if (!d.ok) toast(`„${d.title}“ läuft danach nicht – bitte in Roon prüfen.`);
  });
  on('queue', (d) => {
    if (S.sheet !== 'queue' || d.zone !== S.shown) return;
    const first = !S.queue;
    S.queue = d;
    renderQueue();
  });
  es.onerror = () => {
    if (es.readyState === EventSource.CLOSED) setTimeout(connect, 3000);
    S.connected = false;
    setTimeout(() => { if (!S.connected) render(); }, 4000);
  };
  es.onopen = () => { S.connected = true; };
}

// ------------------------------------------------------------------ Zone

function cur() {
  return S.shown ? S.zones.get(S.shown) : null;
}

function pickZone() {
  if (S.chosen) {
    for (const z of S.zones.values()) if (z.name === S.chosen) return z.id;
  }
  // automatisch: die spielende Zone, sonst die zuletzt gezeigte, sonst eine mit Titel
  const zs = [...S.zones.values()];
  const playing = zs.find((z) => z.id === S.shown && z.state === 'playing') || zs.find((z) => z.state === 'playing');
  if (playing) return playing.id;
  if (S.shown && S.zones.has(S.shown)) return S.shown;
  const withTrack = zs.find((z) => z.track);
  return (withTrack || zs[0] || {}).id || null;
}

// ------------------------------------------------------------------ Anzeige

function fmt(secs) {
  const t = Math.max(0, Math.floor(secs || 0));
  const h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60, s = t % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
}

function setLine(el, text) {
  if (el.dataset.text === text) return;
  el.dataset.text = text;
  el.classList.remove('marquee');
  el.textContent = text;
  requestAnimationFrame(() => {
    const over = el.scrollWidth - el.clientWidth;
    if (over > 4) {
      el.classList.add('marquee');
      el.innerHTML = '';
      const span = document.createElement('span');
      span.textContent = text;
      el.appendChild(span);
      el.style.setProperty('--shift', `-${over + 8}px`);
      el.style.setProperty('--dur', `${Math.max(6, over / 30 + 4)}s`);
      span.style.animationDirection = 'alternate';
    }
  });
}

function render() {
  const id = pickZone();
  if (id !== S.shown) {
    S.shown = id;
    if (S.sheet === 'queue') openQueue();
  }
  const z = cur();
  const showPanel = S.connected && z;
  $('panel').hidden = !showPanel;
  $('message').hidden = !!showPanel;
  if (!showPanel) {
    if (!S.connected) {
      $('msg-title').textContent = 'Dienst nicht erreichbar';
      $('msg-text').textContent = 'Läuft „Roon Panel Web“ auf dem Rechner mit dem Roon Core? Neuer Versuch läuft automatisch.';
    } else if (S.needsAuth) {
      $('msg-title').textContent = 'Freigabe in Roon nötig';
      $('msg-text').textContent = `In Roon unter Einstellungen → Erweiterungen „Now Playing Web“ aktivieren (Core: ${S.needsAuth}).`;
    } else {
      $('msg-title').textContent = S.zones.size ? 'Keine Zone' : (S.status || 'Verbinde …');
      $('msg-text').textContent = S.zones.size ? '' : 'Der Dienst sucht den Roon Core im Netzwerk.';
    }
    return;
  }

  const t = z.track;
  setLine($('title'), t ? t.title : 'Keine Wiedergabe');
  setLine($('artist'), t ? t.artist : '');
  setLine($('album'), t ? t.album : '');
  $('zone-name').textContent = z.name;

  // Cover
  const key = t && t.image_key;
  const img = $('cover');
  if (img.dataset.key !== (key || '')) {
    img.dataset.key = key || '';
    if (key) {
      const url = 'cover?k=' + encodeURIComponent(key);
      img.onload = () => { img.hidden = false; $('cover-ph').hidden = true; $('bg').style.backgroundImage = `url("${url}")`; };
      img.onerror = () => { img.hidden = true; $('cover-ph').hidden = false; };
      img.src = url;
    } else {
      img.hidden = true; $('cover-ph').hidden = false;
      $('bg').style.backgroundImage = '';
    }
  }

  // Bedienung
  const playing = z.state === 'playing' || z.state === 'loading';
  $('play-icon').setAttribute('d', playing ? 'M6 5h4v14H6zm8 0h4v14h-4z' : 'M8 5v14l11-7z');
  $('play').disabled = !(z.can_play || z.can_pause);
  $('prev').disabled = !z.can_prev;
  $('next').disabled = !z.can_next;

  renderVolume();
  renderTime();

  // Titelwechsel: Bewertung lesen, offene Liste neu laden
  if (z.key !== S.lastKey) {
    S.lastKey = z.key;
    if (t && z.key && !S.ratings.has(z.key)) {
      api({ cmd: 'read_rating', zone: z.id, key: z.key, title: t.title, length: t.length });
    } else if (t && z.key && S.ratings.get(z.key) === -2) {
      S.ratings.delete(z.key);
      api({ cmd: 'read_rating', zone: z.id, key: z.key, title: t.title, length: t.length });
    }
    if (S.sheet === 'queue') refreshQueue();
  }
  renderRating();
  if (S.sheet === 'zones') renderZones();
}

function renderTime() {
  const z = cur();
  if (!z) return;
  const len = z.track && z.track.length;
  let seek = z.seek;
  if (seek != null && z.state === 'playing' && z._seekAt) seek += (performance.now() - z._seekAt) / 1000;
  if (len) seek = Math.min(seek || 0, len);
  if (S.seekDrag != null && len) seek = S.seekDrag * len;
  $('time').style.visibility = z.track ? 'visible' : 'hidden';
  $('pos').textContent = seek != null ? fmt(seek) : '';
  $('len').textContent = len ? fmt(len) : '';
  $('bar').style.visibility = len ? 'visible' : 'hidden';
  $('bar-fill').style.width = len ? `${Math.min(100, (100 * (seek || 0)) / len)}%` : '0';
}

// ------------------------------------------------------------------ Springen im Titel (Fortschrittsbalken)

function barFrac(e) {
  const r = $('bar-track').getBoundingClientRect();
  return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
}

function bindSeek() {
  const bar = $('bar');
  bar.addEventListener('pointerdown', (e) => {
    const z = cur();
    if (!z || !z.track || !z.track.length) return;
    bar.setPointerCapture(e.pointerId);
    bar.classList.add('drag');
    S.seekDrag = barFrac(e);
    renderTime();
  });
  bar.addEventListener('pointermove', (e) => {
    if (S.seekDrag == null) return;
    S.seekDrag = barFrac(e);
    renderTime();
  });
  const end = (e, send) => {
    if (S.seekDrag == null) return;
    const f = barFrac(e);
    S.seekDrag = null;
    bar.classList.remove('drag');
    const z = cur();
    if (send && z && z.track && z.track.length) {
      const secs = Math.round(f * z.track.length);
      // sofort anzeigen, Roon bestätigt mit dem nächsten Fortschritt
      z.seek = secs; z._seekAt = performance.now();
      api({ cmd: 'seek', zone: z.id, seconds: secs });
    }
    renderTime();
  };
  bar.addEventListener('pointerup', (e) => end(e, true));
  bar.addEventListener('pointercancel', (e) => end(e, false));
}

// ------------------------------------------------------------------ Sterne

const STAR = 'M12 2l2.47 6.6 7.04.31-5.52 4.39 1.89 6.79L12 16.2l-5.88 3.89 1.89-6.79-5.52-4.39 7.04-.31z';

/** Fünf Sterne mit halben Stufen; onPick(halbe Sterne 1..10) */
function starsEl(value, busy, onPick) {
  const wrap = document.createElement('span');
  wrap.className = 'stars' + (busy ? ' busy' : '');
  for (let k = 1; k <= 5; k++) {
    const s = document.createElement('span');
    s.className = 'star';
    const fill = value >= 2 * k ? '' : value === 2 * k - 1 ? 'style="clip-path: inset(0 50% 0 0)"' : 'style="display:none"';
    s.innerHTML = `<svg viewBox="0 0 24 24"><path class="off" d="${STAR}"/></svg><svg viewBox="0 0 24 24" ${fill}><path class="on" d="${STAR}"/></svg>`;
    if (onPick) {
      s.addEventListener('click', (e) => {
        e.stopPropagation();
        const r = s.getBoundingClientRect();
        onPick(e.clientX - r.left < r.width / 2 ? 2 * k - 1 : 2 * k);
      });
    }
    wrap.appendChild(s);
  }
  return wrap;
}

function renderRating() {
  const el = $('rating');
  const z = cur();
  el.innerHTML = '';
  if (!z || !z.track || !z.key) return;
  const v = S.ratings.get(z.key);
  if (v === -1) {
    const h = document.createElement('span');
    h.className = 'hint';
    h.textContent = S.sources.get(z.key) || 'nicht in der Bibliothek';
    el.appendChild(h);
  } else if (v === -2) {
    el.innerHTML = '<span class="hint">Bewertung nicht verfügbar</span>';
  } else {
    const busy = v === undefined || S.ratingBusy.has(z.key);
    el.appendChild(starsEl(v || 0, busy, v === undefined ? null : (k) => rate(z, k)));
  }
}

function rate(z, k) {
  if (S.ratingBusy.has(z.key)) return;
  const curv = S.ratings.get(z.key) || 0;
  const nv = curv === k ? 0 : k; // Tipp auf den aktuellen Wert entfernt die Bewertung
  S.ratings.set(z.key, nv);
  S.ratingBusy.add(z.key);
  renderRating();
  api({ cmd: 'set_rating', zone: z.id, key: z.key, title: z.track.title, length: z.track.length, stars: nv });
}

function sameTrack(a, b) {
  const lenOk = a.length && b.length ? Math.abs(a.length - b.length) <= 1.5 : true;
  return lenOk && (a.title || '').trim().toLowerCase() === (b.title || '').trim().toLowerCase();
}

function allRated() {
  const q = S.zq && S.zq.queue;
  if (!q) return [];
  return [...q.played, ...(q.current ? [q.current] : []), ...q.upcoming, ...q.items.flatMap((it) => it.tracks)];
}

function syncHistoryRating(v) {
  const z = cur();
  if (!z || !z.track) return;
  let hit = false;
  for (const h of allRated()) if (h.rating >= 0 && sameTrack(h, z.track)) { h.rating = v; hit = true; }
  if (hit && S.sheet === 'queue') renderQueue();
}

// ------------------------------------------------------------------ Lautstärke

function valueFor(o, f) {
  const v = o.min + (o.max - o.min) * Math.min(1, Math.max(0, f));
  const step = o.step > 0 ? o.step : 1;
  return Math.min(o.max, Math.max(o.min, o.min + Math.round((v - o.min) / step) * step));
}

function volLabel(o, v) {
  if (o.kind === 'number') return v.toFixed(0);
  if (o.kind === 'db') return (o.step > 0 && o.step < 1 ? v.toFixed(1) : v.toFixed(0)) + ' dB';
  return '';
}

function renderVolume() {
  const z = cur();
  const box = $('volume');
  const o = z && z.outputs[0];
  box.classList.toggle('none', !o);
  if (!o) return;
  box.classList.toggle('incremental', o.kind === 'incremental');
  const lbl = $('vol-val');
  lbl.classList.toggle('muted', o.muted);
  if (Date.now() - S.volDrag < 1200) return; // beim Ziehen nicht zurückspringen
  const f = o.max > o.min ? (o.value - o.min) / (o.max - o.min) : 0;
  $('vol').value = Math.round(f * 1000);
  $('vol').style.setProperty('--p', `${f * 100}%`);
  lbl.textContent = o.muted ? 'stumm' : volLabel(o, o.value);
}

let volSent = 0, volTimer = null;
function onVolInput() {
  const z = cur();
  if (!z) return;
  S.volDrag = Date.now();
  const f = $('vol').value / 1000;
  $('vol').style.setProperty('--p', `${f * 100}%`);
  const outs = z.outputs.filter((o) => o.kind !== 'incremental');
  if (outs[0]) $('vol-val').textContent = volLabel(outs[0], valueFor(outs[0], f));
  const send = () => {
    volSent = Date.now();
    api({ cmd: 'volume', outputs: outs.map((o) => o.id), values: outs.map((o) => valueFor(o, f)) });
  };
  clearTimeout(volTimer);
  if (Date.now() - volSent >= 70) send(); else volTimer = setTimeout(send, 70);
}

// ------------------------------------------------------------------ Aufklappliste

function openSheet(kind) {
  S.sheet = kind;
  $('sheet').hidden = false;
}

function closeSheet() {
  S.sheet = null;
  $('sheet').hidden = true;
  $('sheet-list').innerHTML = '';
}

function row({ text, detail, now, dim, info, onClick, stars }) {
  const r = document.createElement('div');
  r.className = 'row' + (now ? ' now' : '') + (dim ? ' dim' : '') + (info ? ' info' : '') + (onClick ? ' click' : '');
  r.innerHTML = '<span class="mark"></span><span class="text"></span>';
  if (now) r.querySelector('.mark').textContent = '▶';
  r.querySelector('.text').textContent = text;
  if (stars) r.appendChild(stars);
  if (detail) {
    const d = document.createElement('span');
    d.className = 'detail';
    d.textContent = detail;
    r.appendChild(d);
  }
  if (onClick) r.addEventListener('click', onClick);
  return r;
}

function openQueue() {
  openSheet('queue');
  $('sheet-title').textContent = 'Wiedergabeliste';
  $('sheet-detail').textContent = '';
  S.queue = null;
  S.zq = null;
  S.queueScrolled = false;
  refreshQueue();
  renderQueue();
}

function refreshQueue() {
  // Titel der Wiedergabeliste bei jedem Öffnen bzw. Titelwechsel neu lesen (nur lesend)
  const z = cur();
  if (!z) return;
  api({ cmd: 'queue_played', zone: z.id, name: z.name, limit: HISTORY_ROWS });
  api({ cmd: 'queue', zone: z.id });
}

function trackText(t) {
  return t.artist ? `${t.title} – ${t.artist}` : t.title;
}

/** Sterne bzw. Streaminganbieter für einen Titel der Liste */
function ratingCell(h) {
  if (h.rating === -1) {
    const d = document.createElement('span');
    d.className = 'detail';
    d.textContent = h.source || 'nicht in Bibliothek';
    return d;
  }
  if (h.rating >= 0 && h.library_id != null) return starsEl(h.rating, S.historyBusy.has(h.library_id), (k) => rateHistory(h, k));
  if (h.rating === -2) {
    const d = document.createElement('span');
    d.className = 'detail';
    d.textContent = '–';
    return d;
  }
  return null;
}

function jumpTo(h) {
  const z = cur();
  if (!z) return;
  if (!h.queue_pos) { toast(`„${h.title}“ steht nicht mehr in der Wiedergabeliste.`); return; }
  closeSheet();
  api({ cmd: 'jump_queue', zone: z.id, pos: h.queue_pos, title: h.title, length: h.length });
}

/** Liste: gespielte Titel (älteste oben), laufender und kommende Titel des Eintrags, dann weitere Einträge
 *  (aufgeklappt Titel für Titel, wenn der Core sie geliefert hat) – wie im Windows-Panel 1.2.0 */
function renderQueue() {
  if (S.sheet !== 'queue') return;
  const list = $('sheet-list');
  const keep = list.scrollTop;
  const prevPlayed = list.querySelectorAll('.hist').length;
  list.innerHTML = '';
  const zq = S.zq;
  const q = S.queue;
  let nowRow = null, played = 0;

  if (!zq) {
    list.appendChild(row({ text: 'Gespielte Titel werden geladen …', info: true }));
  } else if (zq.error) {
    list.appendChild(row({ text: 'Gespielte Titel nicht verfügbar', info: true }));
  } else {
    for (let i = zq.queue.played.length - 1; i >= 0; i--) {
      const h = zq.queue.played[i];
      const r = row({ text: trackText(h), dim: true, stars: ratingCell(h), onClick: () => jumpTo(h) });
      r.classList.add('hist');
      list.appendChild(r);
      played++;
    }
  }

  const unfolded = zq && zq.queue && zq.queue.current;
  if (unfolded) {
    const zqq = zq.queue;
    const inItem = [zqq.current, ...zqq.upcoming];
    inItem.forEach((h, j) => {
      const r = row({ text: trackText(h), now: j === 0, stars: ratingCell(h), onClick: j === 0 ? null : () => jumpTo(h) });
      if (j === 0) nowRow = r;
      list.appendChild(r);
    });
    let count = inItem.length;
    if (q && !q.error) {
      for (const it of q.items.slice(1)) {
        const ex = zqq.items.find((x) => x.id === it.id);
        if (ex) {
          for (const t of ex.tracks) list.appendChild(row({ text: trackText(t), stars: ratingCell(t), onClick: t.queue_pos ? () => jumpTo(t) : null }));
          count += ex.tracks.length;
          continue;
        }
        count++;
        list.appendChild(row({ text: trackText(it), detail: it.length ? fmt(it.length) : '', onClick: () => { closeSheet(); api({ cmd: 'play_from_here', zone: q.zone, id: it.id }); } }));
      }
    }
    $('sheet-detail').textContent = count === 1 ? '1 Titel' : `${count} Titel`;
  } else if (!q) {
    list.appendChild(row({ text: 'Wiedergabeliste wird geladen …', info: true }));
  } else if (q.error) {
    list.appendChild(row({ text: 'Wiedergabeliste nicht verfügbar', info: true }));
  } else if (!q.items.length) {
    list.appendChild(row({ text: 'Die Wiedergabeliste ist leer', info: true }));
  } else {
    $('sheet-detail').textContent = q.items.length === 1 ? '1 Titel' : `${q.items.length} Titel`;
    q.items.forEach((it, i) => {
      const r = row({
        text: trackText(it), detail: it.length ? fmt(it.length) : '', now: i === 0,
        onClick: i === 0 ? null : () => { closeSheet(); api({ cmd: 'play_from_here', zone: q.zone, id: it.id }); },
      });
      if (i === 0) nowRow = r;
      list.appendChild(r);
    });
  }

  if (nowRow && !S.queueScrolled && zq) {
    // Start: laufender Titel sichtbar, darüber die letzten zwei gespielten
    S.queueScrolled = true;
    const rows = [...list.children];
    const target = rows[Math.max(0, rows.indexOf(nowRow) - 2)];
    list.scrollTop = target ? target.offsetTop - list.offsetTop - 6 : 0;
  } else {
    // kommen gespielte Titel oben dazu, Ansicht mitschieben
    const rh = list.firstElementChild ? list.firstElementChild.offsetHeight : 48;
    list.scrollTop = keep + (prevPlayed ? (played - prevPlayed) * rh : 0);
  }
}

function rateHistory(h, k) {
  if (h.library_id == null || h.rating < 0 || S.historyBusy.has(h.library_id)) return;
  const nv = h.rating === k ? 0 : k;
  S.historyBusy.add(h.library_id);
  for (const x of allRated()) if (x.library_id === h.library_id) x.rating = nv;
  api({ cmd: 'set_history_rating', library_id: h.library_id, title: h.title, length: h.length, stars: nv });
  // Läuft der Titel gerade, auch die große Anzeige anpassen
  const z = cur();
  if (z && z.track && sameTrack(h, z.track) && S.ratings.get(z.key) >= 0) { S.ratings.set(z.key, nv); renderRating(); }
  renderQueue();
}

function renderZones() {
  const list = $('sheet-list');
  list.innerHTML = '';
  const label = { playing: 'spielt', paused: 'pausiert', loading: 'lädt', stopped: '' };
  list.appendChild(row({
    text: 'Automatisch (spielende Zone)', now: !S.chosen,
    onClick: () => { S.chosen = null; localStorage.removeItem('zone'); closeSheet(); render(); },
  }));
  const zs = [...S.zones.values()].sort((a, b) => a.name.localeCompare(b.name));
  for (const z of zs) {
    list.appendChild(row({
      text: z.name, detail: label[z.state] || '', now: S.chosen === z.name,
      onClick: () => { S.chosen = z.name; localStorage.setItem('zone', z.name); closeSheet(); render(); },
    }));
  }
  list.appendChild(row({ text: `Info (Version ${S.version})`, dim: true, onClick: () => { window.open('https://github.com/GERnoVember/Roon-Panel', '_blank'); } }));
  if ('wakeLock' in navigator) {
    list.appendChild(row({
      text: 'Bildschirm anlassen', detail: S.wake ? 'an' : 'aus', dim: true,
      onClick: () => { S.wake = !S.wake; localStorage.setItem('wake', S.wake ? 'on' : 'off'); wakeLock(); renderZones(); },
    }));
  }
}

function control(action) {
  if (S.shown) api({ cmd: 'control', zone: S.shown, action });
}

// ------------------------------------------------------------------ Sonstiges

let toastTimer = null;
function toast(text) {
  const t = $('toast');
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, 3500);
}

let lock = null;
async function wakeLock() {
  try {
    if (S.wake && document.visibilityState === 'visible' && 'wakeLock' in navigator) {
      if (!lock) { lock = await navigator.wakeLock.request('screen'); lock.addEventListener('release', () => { lock = null; }); }
    } else if (lock) {
      await lock.release(); lock = null;
    }
  } catch (_) { lock = null; }
}

function bind() {
  $('play').addEventListener('click', () => { control('playpause'); });
  $('prev').addEventListener('click', () => { control('prev'); });
  $('next').addEventListener('click', () => { control('next'); });
  $('vol').addEventListener('input', onVolInput);
  $('vol').addEventListener('change', () => { S.volDrag = Date.now(); });
  const step = (n) => {
    const z = cur();
    if (z && z.outputs.length) api({ cmd: 'volume_step', outputs: z.outputs.map((o) => o.id), steps: n });
  };
  $('vol-down').addEventListener('click', () => step(-1));
  $('vol-up').addEventListener('click', () => step(1));
  $('vol-val').addEventListener('click', () => {
    const z = cur();
    if (z && z.outputs.length) api({ cmd: 'mute', outputs: z.outputs.map((o) => o.id), on: !z.outputs[0].muted });
  });
  $('queue-btn').addEventListener('click', openQueue);
  $('zone-btn').addEventListener('click', () => {
    openSheet('zones');
    $('sheet-title').textContent = 'Zone';
    $('sheet-detail').textContent = '';
    renderZones();
  });
  $('sheet-close').addEventListener('click', closeSheet);
  $('sheet').addEventListener('click', (e) => { if (e.target === $('sheet')) closeSheet(); });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') {
      // iPadOS beendet die Verbindung im Hintergrund: neu verbinden
      if (!es || es.readyState === EventSource.CLOSED) connect();
      wakeLock();
    }
  });
  window.addEventListener('pageshow', (e) => { if (e.persisted) connect(); });
  window.addEventListener('resize', () => { for (const id of ['title', 'artist', 'album']) { const el = $(id); const t = el.dataset.text; el.dataset.text = ''; setLine(el, t || ''); } });
  setInterval(renderTime, 500);
}

bind();
bindSeek();
connect();
wakeLock();
