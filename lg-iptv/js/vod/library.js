/* vod/library.js — the two lists the user builds themselves: Continue Watching
 * and My List.
 *
 * Continue Watching is derived, not stored: positions are written by the player
 * as it plays, and this reads them back, discarding anything barely started or
 * effectively finished. My List is explicit — a title is on it because someone
 * put it there.
 */
'use strict';

/* ── Resume / Continue Watching ──────────────────────────────────── */
var PROGRESS_KEY = 'vod_progress';
function loadProgress() {
  try {
    return JSON.parse(localStorage.getItem(PROGRESS_KEY)) || {};
  } catch (e) {
    return {};
  }
}
function _cwNormTitle(raw) {
  var s = String(raw || '');
  var dot = s.indexOf(' · ');
  if (dot > 0) s = s.slice(0, dot);
  s = s.replace(/\s*S\d{1,2}\s*E\d{1,3}.*$/i, '')
       .replace(/\s*\(\d{4}\).*$/i, '')
       .replace(/\[[^\]]*\]/g, ' ');
  if (s.normalize) s = s.normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  return s.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();
}
function _cwGroupKey(e) {
  if (e.type === 'episode' || e.series_id) {
    if (e.series_id) return 's:' + String(e.series_id);
    var t = _cwNormTitle(e.series_name || e.name);
    if (t) return 'st:' + t;
  }
  if (e.id) return 'm:' + String(e.id);
  return 'k:' + String(e.key || e.name || '');
}
function continueWatching() {
  var p = loadProgress();
  var all = [];
  var iconsByGroup = {};
  var cleaned = false;
  for (var k in p) {
    if (!Object.prototype.hasOwnProperty.call(p, k)) continue;
    var e = p[k];
    if (!e) continue;
    var nm = String(e.name || e.series_name || '').trim().toLowerCase();
    if (nm === 'canal ao vivo' || nm.indexOf('canal ao vivo') === 0) {
      delete p[k];
      cleaned = true;
      continue;
    }
    var gk = _cwGroupKey(e);
    if (e.icon && !iconsByGroup[gk]) iconsByGroup[gk] = e.icon;
    if (!e.upNext && (!e.dur || e.pos <= 5)) continue; // ignore barely-started
    if (e.pos / e.dur > 0.95) continue; // ignore finished
    all.push({ k: k, gk: gk, e: e });
  }
  all.sort(function (a, b) {
    return (b.e.ts || 0) - (a.e.ts || 0);
  });
  var out = [];
  var seen = {};
  var seenTitle = {};
  for (var i = 0; i < all.length; i++) {
    var row = all[i];
    var e = row.e;
    var titleKey = (e.type === 'episode' || e.series_id) ? _cwNormTitle(e.series_name || e.name) : '';
    if (seen[row.gk] || (titleKey && seenTitle[titleKey])) {
      /* Older duplicate episode of the same series: drop from storage too. */
      delete p[row.k];
      cleaned = true;
      continue;
    }
    seen[row.gk] = true;
    if (titleKey) seenTitle[titleKey] = true;
    if (!e.icon && iconsByGroup[row.gk]) {
      e.icon = iconsByGroup[row.gk];
      p[row.k] = e;
      cleaned = true;
    }
    out.push(e);
  }
  if (cleaned) {
    try { localStorage.setItem(PROGRESS_KEY, JSON.stringify(p)); } catch (err) {}
  }
  return out.slice(0, 20);
}

/* ── My List (watchlist) ─────────────────────────────────────────── */
var WATCHLIST_KEY = 'vod_watchlist';
function loadWatchlist() {
  try {
    return JSON.parse(localStorage.getItem(WATCHLIST_KEY)) || [];
  } catch (e) {
    return [];
  }
}
function saveWatchlist(w) {
  try {
    localStorage.setItem(WATCHLIST_KEY, JSON.stringify(w));
  } catch (e) {}
}
function wlKey(item) {
  var t = item.__type || (item.series_id ? 'series' : 'movie');
  return t + ':' + (t === 'series' ? item.series_id : item.stream_id);
}
function inWatchlist(item) {
  var k = wlKey(item),
    w = loadWatchlist();
  for (var i = 0; i < w.length; i++) if (w[i].key === k) return true;
  return false;
}
function toggleWatchlist(item) {
  var k = wlKey(item),
    w = loadWatchlist(),
    idx = -1;
  for (var i = 0; i < w.length; i++) if (w[i].key === k) {
    idx = i;
    break;
  }
  if (idx >= 0) {
    w.splice(idx, 1);
  } else {
    var t = item.__type || (item.series_id ? 'series' : 'movie');
    var entry = {
      key: k,
      __type: t,
      name: titleOf(item),
      ts: Date.now()
    };
    if (t === 'series') {
      entry.series_id = item.series_id;
      entry.cover = posterOf(item);
    } else {
      entry.stream_id = item.stream_id;
      entry.stream_icon = posterOf(item);
      /* Part of the stream URL — see playCurrentMovie. */
      if (item.container_extension) entry.container_extension = item.container_extension;
    }
    w.unshift(entry);
  }
  saveWatchlist(w);
  return idx < 0; // true if it was just added
}