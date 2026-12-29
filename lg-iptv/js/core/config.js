/* core/config.js — profiles, the active source, and every Xtream URL the app
 * builds. Exposes window.Config (and window.IPTVCore as a back-compat alias).
 *
 * A "profile" is one saved source. Xtream profiles carry credentials and a list
 * of candidate server URLs (providers hand out several, and which one works
 * varies by day and by network); M3U profiles carry a playlist URL. Exactly one
 * profile is active at a time.
 *
 * URL building lives here and nowhere else. It used to be duplicated between
 * iptv-core.js and api/xtream.js, and the copies disagreed about trailing
 * slashes — which is the sort of difference that produces a 404 on one screen
 * and not another.
 *
 * ES5 — Babel target is Chrome 38.                                            */
window.Config = (function () {
    'use strict';

    var KEY_PROFILES = 'iptv_profiles';
    var KEY_ACTIVE   = 'iptv_active_profile';
    var KEY_RESOLVED = 'iptv_active_resolved_url';   // the URL that last worked
    var KEY_SOURCE   = 'iptv_source_type';

    /* ── Profiles ─────────────────────────────────────────────────────────── */
    function makeId() {
        return 'p' + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
    }

    function normaliseProfile(p) {
        if (!p.type) p.type = p.playlist_url ? 'm3u' : 'xtream';
        if (!p.server_urls)  p.server_urls  = [];
        if (!p.playlist_url) p.playlist_url = '';
        if (!p.epg_match)    p.epg_match    = 'tvg-id';
        return p;
    }

    /* Reads the profile list, migrating the pre-profiles single-config keys the
       first time it runs. The migration writes the result back, so it happens
       once per device rather than on every read. */
    /* Pinned login for this TV. config/fixed-profile.json is copied only onto the
       TVs; it is never in git, in the IPK or in a release. When it exists, its
       Xtream profile is always present (re-created if the WebAppMgr storage is
       wiped or the profile deleted), so the app does not lose its login again.
       Synchronous on purpose: profiles() is synchronous and the file is local. */
    var FIXED_ID = 'fixed';
    var _fixed;
    function fixedProfile() {
        if (_fixed !== undefined) return _fixed;
        _fixed = null;
        try {
            var base = String(location.pathname).indexOf('/pages/') >= 0 ? '../' : '';
            var xhr = new XMLHttpRequest();
            xhr.open('GET', base + 'config/fixed-profile.json', false);
            xhr.send(null);
            if ((xhr.status === 200 || xhr.status === 0) && xhr.responseText) {
                var f = JSON.parse(xhr.responseText);
                if (f && f.server_url && f.username && f.password) _fixed = f;
            }
        } catch (e) { _fixed = null; }
        return _fixed;
    }
    function withFixed(list) {
        var f = fixedProfile();
        if (!f) return list;
        for (var i = 0; i < list.length; i++) {
            var p = list[i];
            if (p.id !== FIXED_ID) continue;
            if (p.type !== 'xtream' || p.username !== f.username || p.password !== f.password ||
                p.server_urls.indexOf(f.server_url) < 0) {
                p.type = 'xtream';
                p.username = f.username;
                p.password = f.password;
                if (p.server_urls.indexOf(f.server_url) < 0) p.server_urls.unshift(f.server_url);
                Store.set(KEY_PROFILES, list);
            }
            return list;
        }
        list.unshift(normaliseProfile({
            id: FIXED_ID,
            name: f.name || 'Principal',
            type: 'xtream',
            username: f.username,
            password: f.password,
            server_urls: [f.server_url],
            epg_url: f.epg_url || '',
            epg_match: 'tvg-id'
        }));
        Store.set(KEY_PROFILES, list);
        /* An active id that no longer exists falls back to list[0]: the pinned one. */
        return list;
    }

    function profiles() {
        var list = Store.get(KEY_PROFILES, null);
        if (list) {
            for (var i = 0; i < list.length; i++) normaliseProfile(list[i]);
            return withFixed(list);
        }

        list = [];
        var legacyXtream = Store.get('iptv_custom_config', null);
        if (legacyXtream && legacyXtream.server_url) {
            list.push(normaliseProfile({
                id: makeId(), name: 'Default', type: 'xtream',
                username: legacyXtream.username || '',
                password: legacyXtream.password || '',
                server_urls: [legacyXtream.server_url],
                epg_url:   Store.get('iptv_custom_epg_url', ''),
                epg_match: Store.get('iptv_custom_epg_match', 'tvg-id')
            }));
        }
        var legacyM3u = Store.get('iptv_m3u_config', null);
        if (legacyM3u && legacyM3u.playlist_url) {
            list.push(normaliseProfile({
                id: makeId(), name: 'M3U Playlist', type: 'm3u',
                playlist_url: legacyM3u.playlist_url
            }));
        }
        Store.set(KEY_PROFILES, list);
        return withFixed(list);
    }

    function saveProfiles(list) { return Store.set(KEY_PROFILES, list); }
    function activeId()         { return Store.get(KEY_ACTIVE, null); }
    function setActiveId(id)    { return Store.set(KEY_ACTIVE, id); }

    function activeProfile() {
        var list = profiles();
        if (!list.length) return null;
        var id = activeId();
        for (var i = 0; i < list.length; i++) if (list[i].id === id) return list[i];
        return list[0];
    }

    /* 'xtream' | 'm3u', taken from the ACTIVE PROFILE. It used to be read from
       its own key, which only the Save button kept in step — deleting the
       active profile or picking one by any other route left it pointing at the
       previous profile's type, and Live TV then tried to log an M3U playlist
       into Xtream (or the reverse) and reported "no server configured". The
       key is still the answer when there are no profiles at all. */
    function sourceType() {
        var p = activeProfile();
        if (p) return p.type === 'm3u' ? 'm3u' : 'xtream';
        return Store.get(KEY_SOURCE, 'xtream') === 'm3u' ? 'm3u' : 'xtream';
    }

    /* ── The active config ────────────────────────────────────────────────────
       Returns one of:
         { type:'xtream', server_url, server_urls, username, password }
         { type:'m3u',    playlist_url }
         null   — nothing configured yet
       `server_url` is the resolved URL that last authenticated successfully,
       falling back to the first candidate. */
    function resolve() {
        var p = activeProfile();
        if (p) {
            if (p.type === 'm3u') {
                return {
                    type: 'm3u', playlist_url: String(p.playlist_url || '').trim(), profileId: p.id,
                    epg_url: p.epg_url || '', epg_match: p.epg_match || 'tvg-id'
                };
            }
            var resolved = Store.get(KEY_RESOLVED, null);
            /* Only trust the resolved URL if it still belongs to this profile —
               otherwise switching profiles silently keeps pointing playback at
               the previous provider's host while using the new credentials.

               Checked against candidateUrls(), not the raw entries: login also
               tries the http twin of every https entry, so the URL that actually
               worked is frequently one the user never typed. Comparing against
               the typed list alone threw that away on every launch and sent the
               app back to an https URL the TV had already failed on. */
            var urls = candidateUrls(p);
            var ok = false;
            for (var i = 0; i < urls.length; i++) if (urls[i] === resolved) { ok = true; break; }
            return {
                type: 'xtream',
                server_url:  (ok && resolved) || urls[0] || '',
                server_urls: urls,
                username:    p.username || '',
                password:    p.password || '',
                profileId:   p.id,
                epg_url:     p.epg_url || '',
                epg_match:   p.epg_match || 'tvg-id'
            };
        }

        var legacy = Store.get('iptv_custom_config', null);
        if (legacy && legacy.server_url) {
            legacy.type = legacy.type || 'xtream';
            return legacy;
        }
        if (typeof IPTV_CONFIG !== 'undefined' && IPTV_CONFIG && IPTV_CONFIG.server_url) return IPTV_CONFIG;
        return null;
    }

    /* A short, stable identifier for the active source, safe to use inside
       localStorage keys. Caches and favourites are namespaced with it so two
       profiles never show each other's channels — the old code keyed some
       caches on the full server URL and others on nothing at all. */
    function scope(cfg) {
        cfg = cfg || resolve();
        if (!cfg) return 'none';
        if (cfg.type === 'm3u') return 'm3u:' + hash(cfg.playlist_url || '');
        return 'xt:' + hash(base(cfg) + '|' + (cfg.username || ''));
    }

    /* djb2 — a short non-cryptographic hash. Only needs to avoid collisions
       between the handful of profiles one household configures. */
    function hash(str) {
        var h = 5381;
        for (var i = 0; i < str.length; i++) h = ((h << 5) + h + str.charCodeAt(i)) | 0;
        return (h >>> 0).toString(36);
    }

    /* ── Xtream URL building ──────────────────────────────────────────────── */

    /* What people actually type into a server field: "myhost.tv:8080" with no
       scheme, a trailing slash, or the whole API URL pasted from a browser. A
       URL with no scheme is RELATIVE, so it resolved against the app's own
       file:// location and every request failed with "could not reach any
       server" for a server that was fine. Providers hand these out as http. */
    function normaliseServerUrl(u) {
        u = String(u === null || u === undefined ? '' : u).trim();
        if (!u) return '';
        u = u.replace(/\/player_api\.php.*$/i, '').replace(/\/+$/, '');
        if (!/^[a-z][a-z0-9+.\-]*:\/\//i.test(u)) u = 'http://' + u.replace(/^\/+/, '');
        return u;
    }

    function base(cfg) {
        return normaliseServerUrl(cfg && cfg.server_url);
    }

    function auth(cfg) {
        return 'username=' + encodeURIComponent(cfg.username) +
               '&password=' + encodeURIComponent(cfg.password);
    }

    function apiUrl(cfg, params) {
        return base(cfg) + '/player_api.php?' + auth(cfg) + (params ? '&' + params : '');
    }

    function streamUrl(cfg, kind, id, ext) {
        return base(cfg) + '/' + kind + '/' +
               encodeURIComponent(cfg.username) + '/' +
               encodeURIComponent(cfg.password) + '/' +
               encodeURIComponent(id) + '.' + (ext || 'mp4');
    }

    function liveUrl(cfg, id)         { return streamUrl(cfg, 'live',   id, 'm3u8'); }
    function movieUrl(cfg, id, ext)   { return streamUrl(cfg, 'movie',  id, ext || 'mp4'); }
    function episodeUrl(cfg, id, ext) { return streamUrl(cfg, 'series', id, ext || 'mp4'); }

    /* Resolve a path the panel returned (a subtitle file, an artwork URL)
       against the IPTV server rather than against the app package. A bare
       "subs/x.srt" fetched relative to the app is a guaranteed 404. */
    function absUrl(cfg, u) {
        u = String(u === null || u === undefined ? '' : u).trim();
        if (!u) return '';
        if (/^https?:\/\//i.test(u)) return u;
        if (/^\/\//.test(u)) return 'http:' + u;
        if (u.charAt(0) === '/') return base(cfg) + u;
        return base(cfg) + '/' + u;
    }

    /* Every URL worth trying for a given profile, in order. Each https entry
       gets an http twin: some providers present a certificate the TV browser
       rejects even though the same host serves fine over http, and without this
       the app reports "could not reach any server" for a server that is up. */
    function candidateUrls(cfg) {
        var entered = (cfg.server_urls && cfg.server_urls.length)
            ? cfg.server_urls
            : (cfg.server_url ? [cfg.server_url] : []);
        var out = [];
        for (var i = 0; i < entered.length; i++) {
            var u = normaliseServerUrl(entered[i]);
            if (!u || out.indexOf(u) !== -1) continue;
            out.push(u);
            if (/^https:/i.test(u)) {
                var alt = u.replace(/^https:/i, 'http:');
                if (out.indexOf(alt) === -1) out.push(alt);
            }
        }
        return out;
    }

    function parseLaunchParams(raw) {
        if (!raw) return null;
        if (typeof raw === 'object') return raw;
        if (typeof raw === 'string') {
            var trimmed = raw.trim();
            if (!trimmed) return null;
            try { return JSON.parse(trimmed); } catch (e) { return null; }
        }
        return null;
    }

    /* Reopening from the launcher or the HOME bar sends {} (or only bookkeeping
       keys): nothing to open, so keep whatever screen the viewer left. */
    function isEmptyParams(p) {
        for (var k in p) {
            if (p.hasOwnProperty(k) && k !== 'lastInput' && k !== 'reason' && k !== '@system_native_app') return false;
        }
        return true;
    }
    function handleDeepLink(rawParams) {
        var params = parseLaunchParams(rawParams);
        if (params && params.action === 'open_live') {
            try {
                if (window.PalmSystem) window.PalmSystem.launchParams = "{}";
                sessionStorage.removeItem('iptv_last_deeplink_stamp');
                sessionStorage.removeItem('iptv_deep_session');
            } catch (e) {}
            var here = window.location.pathname || '';
            if (!/\/pages\/livetv\.html$/i.test(here)) {
                window.location.replace(/\/pages\//i.test(here) ? 'livetv.html' : 'pages/livetv.html');
            }
            return true;
        }

        // Mode A: Normal Application Launch (Main Menus / Dashboard)
        if (params && (params.action === 'home' || params.mode === 'normal')) {
            try {
                if (window.PalmSystem) window.PalmSystem.launchParams = "{}";
                sessionStorage.removeItem('iptv_last_deeplink_stamp');
                sessionStorage.removeItem('iptv_deep_session');
            } catch (e) {}
            var isInsidePages = /\/pages\//i.test(window.location.pathname || '') || /player\.html|vod\.html/i.test(window.location.href || '');
            if (isInsidePages) {
                window.location.replace('../index.html');
            }
            return true;
        }

        // Mode C: Resume Existing Session (Multitasking Preservation)
        if (!params || isEmptyParams(params) || params.action === 'resume' || params.mode === 'resume') {
            try {
                if (window.PalmSystem) window.PalmSystem.launchParams = "{}";
            } catch (e) {}
            try {
                var v = document.querySelector('video');
                if (v && v.paused && !v.ended) {
                    v.play().catch(function () {});
                }
            } catch (ve) {}
            return true;
        }

        // Mode B: Direct Content Playback
        try {
            if (window.PalmSystem) window.PalmSystem.launchParams = "{}";
            /* Opened from Luma (a banner or a Home tile): BACK leaves to LG-IPTV's home screen,
               not to whatever title was open before in this history. Cleared by Mode A. */
            sessionStorage.setItem('iptv_deep_session', '1');
        } catch (e) {}

        if (params.action === 'play_channel' || params.action === 'play_live') {
            var chId = String(params.channel_id || params.stream_id || params.id || '').trim();
            if (!chId) return false;

            var reqId = params.requestId || params.timestamp || '';
            var stamp = 'live:' + chId + (reqId ? (':' + reqId) : '');
            try {
                if (sessionStorage.getItem('iptv_last_deeplink_stamp') === stamp) {
                    return false;
                }
                sessionStorage.setItem('iptv_last_deeplink_stamp', stamp);
            } catch (e) {}

            var isAlreadyPlayer = /\/pages\/player\.html/i.test(window.location.pathname || '') || /player\.html/i.test(window.location.href || '');
            var cfg = resolve();
            var chLiveUrl = (params.url || params.stream_url) ? String(params.url || params.stream_url) : (cfg ? liveUrl(cfg, chId) : '');
            if (!chLiveUrl) return false;
            var chTitle = String(params.title || params.name || 'Canal ao Vivo').trim();
            var token = Date.now().toString(36) + Math.random().toString(36).slice(2, 7);
            var payload = {
                url: chLiveUrl,
                token: token,
                key: 'ch:' + chId,
                type: 'live',
                id: chId,
                name: chTitle,
                return_to: String(params.caller || params.return_to || '')
            };
            Store.setRaw('iptv_play_url', chLiveUrl);
            Store.setRaw('iptv_play_title', chTitle);
            Store.set('iptv_play_meta', payload);

            if (isAlreadyPlayer && window.player && typeof window.player.play === 'function') {
                var titleEl = document.getElementById('player-title');
                if (titleEl) titleEl.textContent = chTitle;
                window.player.play(chLiveUrl, { key: 'ch:' + chId });
                return true;
            }

            window.__IPTV_DEEPLINK_REDIRECTING = true;
            var inPagesDir = /\/pages\/[^/]*$/i.test(window.location.pathname || '');
            var playerBase = inPagesDir ? 'player.html' : 'pages/player.html';
            var targetUrl = playerBase + '?t=' + encodeURIComponent(token) +
                            '&url=' + encodeURIComponent(chLiveUrl) +
                            '&title=' + encodeURIComponent(chTitle);
            window.location.replace(targetUrl);
            return true;
        }

        if (params.action === 'play_movie') {
            var mvId = String(params.stream_id || params.movie_id || params.id || '').trim();
            if (!mvId) return false;
            var ext = String(params.ext || 'mp4').replace(/^\./, '') || 'mp4';
            var reqId = params.requestId || params.timestamp || '';
            var stamp = 'movie:' + mvId + (reqId ? (':' + reqId) : '');
            try {
                if (sessionStorage.getItem('iptv_last_deeplink_stamp') === stamp) {
                    return false;
                }
                sessionStorage.setItem('iptv_last_deeplink_stamp', stamp);
            } catch (e) {}

            var isAlreadyPlayer = /\/pages\/player\.html/i.test(window.location.pathname || '') || /player\.html/i.test(window.location.href || '');
            var cfg = resolve();
            var playUrl = (params.url || params.stream_url) ? String(params.url || params.stream_url) : (cfg ? movieUrl(cfg, mvId, ext) : '');
            if (!playUrl) return false;
            var mvTitle = String(params.title || params.name || 'Filme').trim();
            var token = Date.now().toString(36) + Math.random().toString(36).slice(2, 7);
            var payload = {
                url: playUrl,
                token: token,
                key: 'm:' + mvId,
                type: 'movie',
                id: mvId,
                ext: ext,
                name: mvTitle,
                return_to: String(params.caller || params.return_to || '')
            };
            Store.setRaw('iptv_play_url', playUrl);
            Store.setRaw('iptv_play_title', mvTitle);
            Store.set('iptv_play_meta', payload);

            if (isAlreadyPlayer && window.player && typeof window.player.play === 'function') {
                var titleEl = document.getElementById('player-title');
                if (titleEl) titleEl.textContent = mvTitle;
                window.player.play(playUrl, { key: 'm:' + mvId });
                return true;
            }

            window.__IPTV_DEEPLINK_REDIRECTING = true;
            var inPagesDir = /\/pages\/[^/]*$/i.test(window.location.pathname || '');
            var playerBase = inPagesDir ? 'player.html' : 'pages/player.html';
            var targetUrl = playerBase + '?t=' + encodeURIComponent(token) +
                            '&url=' + encodeURIComponent(playUrl) +
                            '&title=' + encodeURIComponent(mvTitle);
            window.location.replace(targetUrl);
            return true;
        }

                var epId = String(params.episode_id || params.id || '').trim();

        if (params.action === 'play_series') {
            var sId = String(params.series_id || params.id || '').trim();
            if (!sId) return false;
            var inPagesDir = /\/pages\/[^/]*$/i.test(window.location.pathname || '');
            var vodBase = inPagesDir ? 'vod.html' : 'pages/vod.html';
            window.__IPTV_DEEPLINK_REDIRECTING = true;
            window.location.replace(vodBase + '?type=series&series_id=' + encodeURIComponent(sId));
            return true;
        }

        if (params.action !== 'play_episode') return false;

        // If epId not provided directly, attempt recovery from vod_progress
        if (!epId && params.series_id) {
            var allProg = Store.get('vod_progress', {}) || {};
            var sId = String(params.series_id);
            var targetEpNum = Number(params.episode_num || params.episode || 0);
            var targetSeason = String(params.season || '1');
            var bestMatch = null;
            for (var pk in allProg) {
                if (!Object.prototype.hasOwnProperty.call(allProg, pk)) continue;
                var vp = allProg[pk];
                if (vp && String(vp.series_id) === sId) {
                    if (targetEpNum && Number(vp.episode) === targetEpNum && (!vp.season || String(vp.season) === targetSeason)) {
                        bestMatch = vp;
                        break;
                    }
                    if (!bestMatch || (vp.ts || 0) > (bestMatch.ts || 0)) {
                        bestMatch = vp;
                    }
                }
            }
            if (bestMatch && bestMatch.id) {
                epId = String(bestMatch.id);
                if (!params.season && bestMatch.season) params.season = bestMatch.season;
                if (!params.episode_num && bestMatch.episode) params.episode_num = bestMatch.episode;
                if (!params.ext && bestMatch.ext) params.ext = bestMatch.ext;
            }
        }

        if (!epId) {
            var sIdFallback = String(params.series_id || '').trim();
            if (sIdFallback) {
                var inPagesDir = /\/pages\/[^/]*$/i.test(window.location.pathname || '');
                var vodBase = inPagesDir ? 'vod.html' : 'pages/vod.html';
                window.__IPTV_DEEPLINK_REDIRECTING = true;
                window.location.replace(vodBase + '?type=series&series_id=' + encodeURIComponent(sIdFallback));
                return true;
            }
            return false;
        }

        var stamp = String(params.requestId || (epId + ':' + (params.season || '1') + ':' + (params.episode_num || '1')));
        var now = Date.now();
        try {
            var lastStamp = sessionStorage.getItem('iptv_last_deeplink_stamp') || '';
            var lastTime = parseInt(sessionStorage.getItem('iptv_last_deeplink_time') || '0', 10);
            if (lastStamp === stamp && (now - lastTime) < 1500) {
                return false;
            }
            sessionStorage.setItem('iptv_last_deeplink_stamp', stamp);
            sessionStorage.setItem('iptv_last_deeplink_time', String(now));
        } catch (e) {}

        var cfg = resolve();
        if (!cfg || cfg.type !== 'xtream' || !cfg.server_url || !cfg.username || !cfg.password) {
            return false;
        }

        var ext = String(params.ext || 'mp4').replace(/^\./, '') || 'mp4';
        var playUrl = episodeUrl(cfg, epId, ext);
        var seriesName = String(params.series_name || '').trim();
        var epTitle = String(params.title || ('Episódio ' + (params.episode_num || 1))).trim();
        var fullTitle = (seriesName && epTitle.indexOf(seriesName) === -1)
            ? (seriesName + ' · ' + epTitle)
            : epTitle;

        var token = Date.now().toString(36) + Math.random().toString(36).slice(2, 7);
        var allProg = Store.get('vod_progress', {}) || {};
        var savedEntry = allProg['e:' + epId];
        var resumeSec = (typeof params.resume === 'number' && params.resume > 0)
            ? params.resume
            : ((savedEntry && savedEntry.pos > 0) ? savedEntry.pos : 0);

        var playlist = Array.isArray(params.playlist) && params.playlist.length ? params.playlist : null;
        var playlistIdx = typeof params.playlist_index === 'number' ? params.playlist_index : -1;

        var payload = {
            url: playUrl,
            token: token,
            key: 'e:' + epId,
            type: 'episode',
            id: epId,
            ext: ext,
            name: fullTitle,
            icon: String(params.icon || ''),
            series_id: String(params.series_id || ''),
            season: String(params.season || '1'),
            episode: Number(params.episode_num || params.episode || 1),
            resume: resumeSec,
            subs: [],
            subs_embedded: [],
            subs_unknown: 0,
            series_name: seriesName,
            playlist: playlist,
            playlist_index: playlistIdx,
            search_name: seriesName,
            tmdb_id: String(params.tmdb_id || ''),
            imdb_id: String(params.imdb_id || ''),
            return_to: String(params.caller || params.return_to || '')
        };

        Store.setRaw('iptv_play_url', playUrl);
        Store.setRaw('iptv_play_title', fullTitle);
        if (!Store.set('iptv_play_meta', payload)) {
            payload.playlist = null;
            payload.playlist_index = -1;
            Store.set('iptv_play_meta', payload);
        }

        window.__IPTV_DEEPLINK_REDIRECTING = true;
        var inPagesDir = /\/pages\/[^/]*$/i.test(window.location.pathname || '');
        var playerBase = inPagesDir ? 'player.html' : 'pages/player.html';
        var targetUrl = playerBase + '?t=' + encodeURIComponent(token) +
                        '&url=' + encodeURIComponent(playUrl) +
                        '&title=' + encodeURIComponent(fullTitle) +
                        '&return_to=' + encodeURIComponent(payload.return_to || '');
        window.location.replace(targetUrl);
        return true;
    }

    function initDeepLink() {
        try {
            if (window.PalmSystem && window.PalmSystem.launchParams) {
                handleDeepLink(window.PalmSystem.launchParams);
            }
        } catch (e) {}
        try {
            var m = window.location.search.match(/[?&]deeplink=([^&]+)/);
            if (m) handleDeepLink(decodeURIComponent(m[1]));
        } catch (e) {}
        document.addEventListener('webOSRelaunch', function (ev) {
            /* With handlesRelaunch the system leaves the card where it is: the app has
               to raise itself, or HOME → reopen leaves the webOS Home on screen. */
            try { if (window.PalmSystem && window.PalmSystem.activate) window.PalmSystem.activate(); } catch (e) {}
            var raw = (ev && ev.detail) || (window.PalmSystem && window.PalmSystem.launchParams);
            handleDeepLink(raw);
        });
    }

    initDeepLink();
    return {
        KEY_PROFILES: KEY_PROFILES, KEY_ACTIVE: KEY_ACTIVE,
        KEY_RESOLVED: KEY_RESOLVED, KEY_SOURCE: KEY_SOURCE,
        makeId: makeId, profiles: profiles, saveProfiles: saveProfiles,
        activeId: activeId, setActiveId: setActiveId, activeProfile: activeProfile,
        sourceType: sourceType,
        resolve: resolve, scope: scope, hash: hash,
        normaliseServerUrl: normaliseServerUrl,
        base: base, auth: auth, apiUrl: apiUrl,
        liveUrl: liveUrl, movieUrl: movieUrl, episodeUrl: episodeUrl,
        absUrl: absUrl, candidateUrls: candidateUrls,
        handleDeepLink: handleDeepLink
    };
}());
