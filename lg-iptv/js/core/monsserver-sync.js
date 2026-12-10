/* core/monsserver-sync.js — Bidirectional incremental sync between LG-IPTV (webOS 5 & 25)
 * and MonsServer (Cloudflare Workers Free + D1 Free).
 *
 * Pure ES5 (Chrome 38 / webOS 5 safe). Never blocks playback, queues offline, backs off on errors,
 * and never sends IPTV credentials. Exposes window.MonsServerSync. */
window.MonsServerSync = (function () {
    'use strict';

    var STORAGE_KEY = 'monsserver_sync_v1';
    var MIN_PUSH_GAP_MS = 30000;
    var MAX_QUEUE = 200;

    var _sessionId = 'lg_' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    var _lastPushAt = 0;
    var _lastPushKey = '';
    var _lastPushPos = -1;
    var _nextRetryAt = 0;
    var _failCount = 0;
    var _inFlight = false;

    function loadState() {
        var s = (window.Store && Store.get(STORAGE_KEY, null)) || null;
        if (!s || typeof s !== 'object') {
            return {
                enabled: true,
                server_url: '',
                device_token: '',
                device_id: '',
                device_name: 'LG webOS TV',
                household_id: '',
                last_revision: 0,
                last_sync_ms: 0,
                last_error: '',
                pending_events: [],
                pending_lists: []
            };
        }
        if (!Array.isArray(s.pending_events)) s.pending_events = [];
        if (!Array.isArray(s.pending_lists)) s.pending_lists = [];
        return s;
    }

    function saveState(s) {
        if (s.pending_events.length > MAX_QUEUE) {
            s.pending_events = s.pending_events.slice(s.pending_events.length - MAX_QUEUE);
        }
        if (s.pending_lists.length > MAX_QUEUE) {
            s.pending_lists = s.pending_lists.slice(s.pending_lists.length - MAX_QUEUE);
        }
        if (window.Store) Store.set(STORAGE_KEY, s);
    }

    function isReady(s) {
        return !!(s && s.enabled && s.server_url && s.device_token);
    }

    function normalizeUrl(raw) {
        var u = String(raw || '').trim().replace(/\/+$/, '');
        if (u && u.indexOf('http://') !== 0 && u.indexOf('https://') !== 0) u = 'https://' + u;
        return u;
    }

    function xhrJson(method, url, token, body, cb) {
        try {
            var xhr = new XMLHttpRequest();
            xhr.open(method, url, true);
            xhr.timeout = 9000;
            xhr.setRequestHeader('Accept', 'application/json');
            if (token) xhr.setRequestHeader('Authorization', 'Bearer ' + token);
            if (body !== null && body !== undefined) {
                xhr.setRequestHeader('Content-Type', 'application/json; charset=utf-8');
            }
            xhr.onreadystatechange = function () {
                if (xhr.readyState !== 4) return;
                var parsed = null;
                try { parsed = xhr.responseText ? JSON.parse(xhr.responseText) : {}; } catch (e) {}
                if (xhr.status >= 200 && xhr.status < 300) {
                    cb(null, parsed || {});
                } else {
                    cb((parsed && parsed.error) || ('HTTP ' + xhr.status), null);
                }
            };
            xhr.ontimeout = function () { cb('timeout', null); };
            xhr.onerror = function () { cb('network error', null); };
            xhr.send(body !== null && body !== undefined ? JSON.stringify(body) : null);
        } catch (err) {
            cb(String(err), null);
        }
    }

    function mergeRemoteIntoLocal(progressList, listChanges) {
        if (!window.Store) return;
        if (Array.isArray(progressList) && progressList.length) {
            var all = Store.get('vod_progress', {}) || {};
            var modified = false;
            for (var i = 0; i < progressList.length; i++) {
                var r = progressList[i];
                if (!r) continue;
                var isEp = r.media_type === 'episode';
                var id = isEp ? String(r.episode_id || '') : String(r.xtream_id || '');
                if (!id) continue;
                var key = (isEp ? 'e:' : 'm:') + id;
                var existing = all[key];
                var oldTs = (existing && existing.ts) || 0;
                var newTs = Number(r.updated_at) || 0;
                if (oldTs > newTs && newTs > 0) continue;

                if (r.completed === 1 || r.manual_override === 'restart' || r.manual_override === 'unwatched') {
                    if (all[key]) {
                        delete all[key];
                        modified = true;
                    }
                    if (r.completed === 1 && isEp && r.next_episode_id) {
                        var nextKey = 'e:' + String(r.next_episode_id);
                        if (!all[nextKey] || ((all[nextKey].ts || 0) < newTs)) {
                            all[nextKey] = {
                                key: nextKey,
                                type: 'episode',
                                id: String(r.next_episode_id),
                                ext: r.extension || 'mp4',
                                name: r.title || '',
                                series_name: r.title || '',
                                series_id: String(r.series_id || ''),
                                season: Number(r.next_season) || Number(r.season) || 1,
                                episode: Number(r.next_episode) || (Number(r.episode) + 1),
                                pos: 1,
                                dur: Number(r.duration_sec) || 0,
                                ts: newTs
                            };
                            modified = true;
                        }
                    }
                } else if (Number(r.position_sec) > 5) {
                    all[key] = {
                        key: key,
                        type: isEp ? 'episode' : 'movie',
                        id: id,
                        ext: r.extension || (existing && existing.ext) || 'mp4',
                        name: r.title || (existing && existing.name) || '',
                        series_name: isEp ? (r.title || (existing && existing.series_name) || '') : undefined,
                        icon: (existing && existing.icon) || '',
                        series_id: isEp ? String(r.series_id || '') : undefined,
                        season: isEp ? (Number(r.season) || 0) : undefined,
                        episode: isEp ? (Number(r.episode) || 0) : undefined,
                        pos: Number(r.position_sec) || 0,
                        dur: Number(r.duration_sec) || (existing && existing.dur) || 0,
                        ts: newTs || Date.now()
                    };
                    modified = true;
                }
            }
            if (modified) Store.set('vod_progress', all);
        }
        if (Array.isArray(listChanges) && listChanges.length) {
            /* Keep a synced list cache available for VOD screens */
            var synced = Store.get('monsserver_lists_v1', {}) || {};
            for (var j = 0; j < listChanges.length; j++) {
                var lc = listChanges[j];
                if (!lc || !lc.item_key) continue;
                if (lc.deleted === 1) delete synced[lc.item_key];
                else synced[lc.item_key] = lc;
            }
            Store.set('monsserver_lists_v1', synced);
        }
    }

    function syncNow(force, cb) {
        var s = loadState();
        if (!isReady(s)) { if (cb) cb('not paired'); return; }
        var now = Date.now();
        if (!force && now < _nextRetryAt) { if (cb) cb('backoff'); return; }
        if (_inFlight) { if (cb) cb('busy'); return; }
        _inFlight = true;

        var url = normalizeUrl(s.server_url);
        var token = s.device_token;

        function finish(err) {
            _inFlight = false;
            var cur = loadState();
            if (err) {
                _failCount = Math.min(_failCount + 1, 6);
                _nextRetryAt = Date.now() + Math.min(300000, 15000 * Math.pow(2, _failCount - 1));
                cur.last_error = String(err);
            } else {
                _failCount = 0;
                _nextRetryAt = 0;
                cur.last_error = '';
                cur.last_sync_ms = Date.now();
            }
            saveState(cur);
            if (cb) cb(err);
        }

        function doPull() {
            var cur = loadState();
            var since = Number(cur.last_revision) || 0;
            xhrJson('GET', url + '/v1/sync/pull?since=' + since + '&limit=200', token, null, function (err, res) {
                if (err) { finish(err); return; }
                mergeRemoteIntoLocal(res.progress || [], res.lists || []);
                var latest = loadState();
                latest.last_revision = Math.max(since, Number(res.server_revision) || since);
                saveState(latest);
                finish(null);
            });
        }

        if (s.pending_events.length > 0 || s.pending_lists.length > 0) {
            var payload = {
                events: s.pending_events.slice(0, 100),
                list_changes: s.pending_lists.slice(0, 100)
            };
            xhrJson('POST', url + '/v1/sync/push', token, payload, function (err) {
                if (err) { finish(err); return; }
                var cur = loadState();
                cur.pending_events = cur.pending_events.slice(payload.events.length);
                cur.pending_lists = cur.pending_lists.slice(payload.list_changes.length);
                saveState(cur);
                doPull();
            });
        } else {
            doPull();
        }
    }

    function recordProgress(meta, pos, dur, finished, immediate, nextEp) {
        var s = loadState();
        if (!isReady(s) || !meta || !meta.id) return;

        var isEp = meta.type === 'episode';
        var contentKey = isEp
            ? ('episode:' + String(meta.series_id || '0') + ':' + String(meta.id))
            : ('movie:' + String(meta.id));
        var now = Date.now();

        if (!immediate && !finished) {
            if (contentKey === _lastPushKey) {
                if (now - _lastPushAt < MIN_PUSH_GAP_MS) return;
                if (Math.abs(pos - _lastPushPos) < 3) return;
            }
        }
        _lastPushAt = now;
        _lastPushKey = contentKey;
        _lastPushPos = pos;

        var ev = {
            event_id: 'lg_' + now.toString(36) + '_' + Math.random().toString(36).slice(2, 8),
            session_id: _sessionId,
            content_key: contentKey,
            media_type: isEp ? 'episode' : 'movie',
            xtream_id: isEp ? '' : String(meta.id),
            series_id: isEp ? String(meta.series_id || '') : '',
            episode_id: isEp ? String(meta.id) : '',
            extension: String(meta.ext || 'mp4'),
            title: String(meta.series_name || meta.name || ''),
            season: isEp ? (Number(meta.season) || 0) : 0,
            episode: isEp ? (Number(meta.episode) || 0) : 0,
            next_episode_id: nextEp && nextEp.id ? String(nextEp.id) : '',
            next_season: nextEp && nextEp.season ? Number(nextEp.season) : 0,
            next_episode: nextEp && nextEp.episode ? Number(nextEp.episode) : 0,
            position_sec: Math.max(0, Number(pos) || 0),
            duration_sec: Math.max(0, Number(dur) || 0),
            completed: !!finished || (dur > 60 && pos / dur >= 0.90),
            manual_override: 'none',
            updated_at: now
        };

        var filtered = [];
        for (var i = 0; i < s.pending_events.length; i++) {
            if (s.pending_events[i].content_key !== contentKey) filtered.push(s.pending_events[i]);
        }
        filtered.push(ev);
        s.pending_events = filtered;
        saveState(s);

        syncNow(false);
    }

    function configure(serverUrl, deviceToken, deviceId, deviceName, householdId) {
        var s = loadState();
        s.enabled = true;
        s.server_url = normalizeUrl(serverUrl);
        s.device_token = String(deviceToken || '');
        s.device_id = String(deviceId || '');
        if (deviceName) s.device_name = String(deviceName);
        if (householdId) s.household_id = String(householdId);
        s.last_error = '';
        saveState(s);
    }

    /* Lazy, crash-proof bridge loader — only invoked from prewarm.js after page settles */
    function loadBridgeIfNeeded(cb) {
        try {
            var s = loadState();
            if (s.server_url && s.device_token) { if (cb) cb(s); return; }
            var xhr = new XMLHttpRequest();
            xhr.open('GET', 'dist/js/core/monsserver-cfg.json', true);
            xhr.timeout = 3000;
            xhr.onreadystatechange = function () {
                if (xhr.readyState !== 4) return;
                if ((xhr.status === 200 || xhr.status === 0) && xhr.responseText && xhr.responseText.length < 4096) {
                    try {
                        var cfg = JSON.parse(xhr.responseText);
                        if (cfg && cfg.server_url && cfg.device_token) {
                            configure(cfg.server_url, cfg.device_token, cfg.device_id, cfg.device_name, cfg.household_id);
                        }
                    } catch (e) {}
                }
                if (cb) cb(loadState());
            };
            xhr.onerror = function () { if (cb) cb(loadState()); };
            xhr.ontimeout = function () { if (cb) cb(loadState()); };
            xhr.send(null);
        } catch (err) { if (cb) cb(loadState()); }
    }

    return {
        syncNow: function (force, cb) {
            try {
                loadBridgeIfNeeded(function (s) {
                    if (isReady(s)) syncNow(force, cb);
                    else if (cb) cb('not paired');
                });
            } catch (e) { if (cb) cb('err'); }
        },
        recordProgress: function (meta, pos, dur, finished, immediate, nextEp) {
            try { recordProgress(meta, pos, dur, finished, immediate, nextEp); } catch (e) {}
        },
        configure: configure,
        getState: loadState
    };
}());
