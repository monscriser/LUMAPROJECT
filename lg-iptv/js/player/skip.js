/* player/skip.js — intro, recap, outro and credits times from community databases.

   Only confirmed times are used. A segment is offered or skipped when a database gives it
   for this episode at this running length, or when the viewer recorded it by hand. Nothing
   here is estimated: when no source has a valid time, no button appears and playback is
   untouched.

   Sources, by how the title is identified:
     AniSkip               anime, by MyAnimeList id (found by an exact title match on Jikan)
     IntroDB               series and films, by IMDb id (api.introdb.app)
     SkipDB                series and films, by IMDb id (api.skipdb.tv)
     TheIntroDB            series and films, by TMDB id (api.theintrodb.org)
     Open Anime Timestamps anime fallback, by MyAnimeList id (jonbarrow/open-anime-timestamps)
   JumpSkip (mpv-jumpskip) aggregates these same 4 APIs; manual viewer marks always win
   and remain available whenever no database has timing for an episode.

   Exposes window.SkipSegments. */
(function () {
    'use strict';

    var TYPES = ['intro', 'recap', 'outro', 'credits'];
    var LABELS = {
        intro: 'Pular abertura', recap: 'Pular recapitulação',
        outro: 'Pular encerramento', credits: 'Pular créditos'
    };
    var NAMES = { intro: 'Abertura', recap: 'Recapitulação', outro: 'Encerramento', credits: 'Créditos' };

    var PREF_KEY = 'skip_prefs_v1';
    var FIX_KEY = 'skip_fix_v1';
    var DAY = 86400000;
    var HIT_TTL = 30 * DAY;      // a timing that a database gave us
    var NONE_TTL = 2 * DAY;      // the databases answered and had nothing
    var ERROR_TTL = 60 * 60000;  // a lookup that failed (offline, timeout): try again soon

    var MIN_DURATION = 60;       // seconds; shorter files are not episodes worth skipping in
    var MIN_LEN = 3;
    var MAX_LEN = { intro: 300, recap: 300, outro: 600, credits: 1500 };
    var AUTO_TOLERANCE = 3;      // seconds: AniSkip's episode length must match ours this closely

    /* Minimum spacing between requests to one host, so a busy series cannot exceed a
       database's limit (SkipDB documents 30 a minute). */
    var MIN_GAP = { skipdb: 2100, introdb: 600, theintrodb: 1000, aniskip: 500, jikan: 1100, oat: 2000 };

    var DEFAULT_PREFS = {
        autoIntro: false, autoRecap: false, autoOutro: false, autoCredits: false,
        autoNext: true
    };

    /* ── Preferences ─────────────────────────────────────────────────────── */

    function prefs() {
        var saved = Store.get(PREF_KEY, {}) || {};
        var out = {};
        for (var k in DEFAULT_PREFS) {
            if (Object.prototype.hasOwnProperty.call(DEFAULT_PREFS, k)) {
                out[k] = Object.prototype.hasOwnProperty.call(saved, k) ? !!saved[k] : DEFAULT_PREFS[k];
            }
        }
        return out;
    }

    function setPref(name, value) {
        if (!Object.prototype.hasOwnProperty.call(DEFAULT_PREFS, name)) return;
        var saved = Store.get(PREF_KEY, {}) || {};
        saved[name] = !!value;
        Store.set(PREF_KEY, saved);
    }

    /* ── Request pacing ──────────────────────────────────────────────────── */

    var _lastCall = {};
    var _queue = {};

    function paced(host, run) {
        var gap = MIN_GAP[host] || 1000;
        var prev = _queue[host] || Promise.resolve();
        var next = prev.then(function () {
            var wait = Math.max(0, (_lastCall[host] || 0) + gap - Date.now());
            return new Promise(function (resolve) { setTimeout(resolve, wait); });
        }).then(function () {
            _lastCall[host] = Date.now();
            return run();
        });
        _queue[host] = next.then(function () {}, function () {});
        return next;
    }

    function getJson(host, url) {
        return paced(host, function () { return Net.json(url, { timeout: 8000 }); });
    }

    /* ── Validation ──────────────────────────────────────────────────────── */

    /* A timing is kept only if it is a real span inside this episode. Anything that
       starts before 0, ends after the file, or has an implausible length is dropped. */
    function validSegment(seg, duration) {
        if (!seg || !(duration >= MIN_DURATION)) return false;
        if (!(seg.start >= 0) || !(seg.end > seg.start)) return false;
        if (seg.end > duration + 1) return false;
        var len = seg.end - seg.start;
        return len >= MIN_LEN && len <= (MAX_LEN[seg.type] || 600);
    }

    /* ── Sources ─────────────────────────────────────────────────────────── */

    function fetchSkipDb(imdb, season, episode, duration) {
        var url = 'https://api.skipdb.tv/api/segments?imdb_id=' + encodeURIComponent(imdb) +
                  '&season=' + season + '&episode=' + episode +
                  '&duration=' + Math.round(duration);
        return getJson('skipdb', url).then(function (data) {
            var segs = (data && data.segments) || {};
            var out = [];
            ['intro', 'recap', 'outro'].forEach(function (type) {
                var s = segs[type];
                /* SkipDB marks where its crowd timing did not line up with this file
                   ("shifted", "out-of-range"). Only an exact match is confirmed. */
                if (!s || (s.match && s.match !== 'exact')) return;
                out.push({ type: type, start: s.start_ms / 1000, end: s.end_ms / 1000, src: 'skipdb' });
            });
            return out;
        });
    }

    function fetchIntroDb(imdb, season, episode) {
        var url = 'https://api.introdb.app/segments?imdb_id=' + encodeURIComponent(imdb) +
                  '&season=' + season + '&episode=' + episode;
        return getJson('introdb', url).then(function (data) {
            var out = [];
            if (!data) return out;
            ['intro', 'recap', 'outro'].forEach(function (type) {
                var s = data[type];
                if (!s) return;
                var start = s.start_ms != null ? s.start_ms / 1000 : s.start_sec;
                var end = s.end_ms != null ? s.end_ms / 1000 : s.end_sec;
                if (start == null || end == null) return;
                out.push({ type: type, start: start, end: end, src: 'introdb' });
            });
            return out;
        });
    }

    var _oatPromise = null;
    function loadOpenAnimeTimestamps() {
        if (!_oatPromise) {
            var url = 'https://raw.githubusercontent.com/jonbarrow/open-anime-timestamps/master/timestamps.json';
            _oatPromise = paced('oat', function () {
                return Net.json(url, { timeout: 15000 });
            }).then(function (data) { return data || {}; }, function () {
                _oatPromise = null;
                return null;
            });
        }
        return _oatPromise;
    }

    function fetchOpenAnimeTimestamps(mal, episode, duration) {
        return loadOpenAnimeTimestamps().then(function (db) {
            if (!db) return [];
            var eps = db[String(mal)];
            if (!eps || !eps.length) return [];
            var out = [];
            for (var i = 0; i < eps.length; i++) {
                var ep = eps[i];
                if (!ep || parseInt(ep.episode_number, 10) !== episode) continue;
                if (typeof ep.opening_start === 'number' && ep.opening_start >= 0) {
                    var opEnd = Math.min(duration, ep.opening_start + 90);
                    out.push({ type: 'intro', start: ep.opening_start, end: opEnd, src: 'open-anime-timestamps' });
                }
                if (typeof ep.ending_start === 'number' && ep.ending_start >= 0) {
                    var edEnd = Math.min(duration, ep.ending_start + 90);
                    out.push({ type: 'outro', start: ep.ending_start, end: edEnd, src: 'open-anime-timestamps' });
                }
                break;
            }
            return out;
        });
    }

    function fetchTheIntroDb(tmdb, imdb, season, episode, duration) {
        var idParam = tmdb
            ? 'tmdb_id=' + encodeURIComponent(tmdb)
            : 'imdb_id=' + encodeURIComponent(imdb);
        var url = 'https://api.theintrodb.org/v3/media?' + idParam +
                  '&season=' + season + '&episode=' + episode;
        return getJson('theintrodb', url).then(function (data) {
            var out = [];
            function take(list, type) {
                (list || []).forEach(function (s) {
                    /* An open end (null) is not a time we can confirm, so it is not used:
                       skipping to the end of the file would also skip post-credit scenes. */
                    if (!s || s.start_ms == null || s.end_ms == null) return;
                    out.push({ type: type, start: s.start_ms / 1000, end: s.end_ms / 1000, src: 'theintrodb' });
                });
            }
            take(data && data.intro, 'intro');
            take(data && data.recap, 'recap');
            take(data && data.outro, 'outro');
            take(data && data.credits, 'credits');
            return out;
        });
    }

    function fetchAniSkip(mal, episode, duration) {
        var url = 'https://api.aniskip.com/v2/skip-times/' + mal + '/' + episode +
                  '?types=op&types=ed&types=recap&episodeLength=' + Math.round(duration);
        return getJson('aniskip', url).then(function (data) {
            var out = [];
            ((data && data.results) || []).forEach(function (r) {
                var type = r.skipType === 'op' ? 'intro' : r.skipType === 'ed' ? 'outro'
                         : r.skipType === 'recap' ? 'recap' : null;
                if (!type || !r.interval) return;
                /* AniSkip reports the length of the file it timed. A different length is a
                   different cut or version, so its times do not apply here. */
                if (r.episodeLength && Math.abs(r.episodeLength - duration) > AUTO_TOLERANCE) return;
                out.push({ type: type, start: r.interval.startTime, end: r.interval.endTime, src: 'aniskip' });
            });
            return out;
        });
    }

    /* Title normalisation for matching names across sources: accents, case, year and
       bracket tags, and punctuation are ignored. */
    function nameKey(value) {
        var s = String(value || '');
        if (s.normalize) s = s.normalize('NFD').replace(/[̀-ͯ]/g, '');
        return s.toLowerCase().replace(/\(.*?\)|\[.*?\]/g, ' ').replace(/[^a-z0-9]+/g, ' ').trim();
    }

    function postJson(host, url, body) {
        return paced(host, function () {
            return Net.json(url, {
                method: 'POST',
                headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
                body: JSON.stringify(body),
                timeout: 6000
            });
        });
    }

    function malIdFromAniList(seriesName, key) {
        var query = 'query($s:String){Page(perPage:5){media(search:$s,type:ANIME){idMal format title{romaji english}}}}';
        return postJson('anilist', 'https://graphql.anilist.co', { query: query, variables: { s: seriesName } }).then(function (data) {
            var list = (data && data.data && data.data.Page && data.data.Page.media) || [];
            var tvMatches = [], allMatches = [];
            list.forEach(function (m) {
                if (!m || !m.idMal) return;
                var romaji = m.title && m.title.romaji;
                var english = m.title && m.title.english;
                if (nameKey(romaji) === key || nameKey(english) === key) {
                    allMatches.push(m.idMal);
                    if (m.format === 'TV') tvMatches.push(m.idMal);
                }
            });
            return tvMatches.length === 1 ? tvMatches[0] : (allMatches.length === 1 ? allMatches[0] : null);
        }, function () { return null; });
    }

    /* MyAnimeList id for a series name, by exact title match on Jikan (with AniList fallback). */
    function malIdFor(seriesName) {
        var key = nameKey(seriesName);
        if (!key) return Promise.resolve(null);
        var cacheKey = 'skip_mal_v1:' + key;
        var cached = Store.get(cacheKey, null);
        if (cached && cached.at + (cached.id ? HIT_TTL : NONE_TTL) > Date.now()) {
            return Promise.resolve(cached.id || null);
        }
        var url = 'https://api.jikan.moe/v4/anime?q=' + encodeURIComponent(seriesName) + '&limit=5';
        return getJson('jikan', url).then(function (data) {
            var tvMatches = [], allMatches = [];
            ((data && data.data) || []).forEach(function (a) {
                if (nameKey(a.title) === key || nameKey(a.title_english) === key) {
                    allMatches.push(a.mal_id);
                    if (a.type === 'TV') tvMatches.push(a.mal_id);
                }
            });
            var id = tvMatches.length === 1 ? tvMatches[0] : (allMatches.length === 1 ? allMatches[0] : null);
            Store.set(cacheKey, { id: id, at: Date.now() });
            return id;
        }, function () {
            /* Jikan unreachable/timed out: fall back to AniList GraphQL for idMal. */
            return malIdFromAniList(seriesName, key).then(function (id) {
                if (id) Store.set(cacheKey, { id: id, at: Date.now() });
                return id;
            });
        });
    }

    /* IMDb id for a series name when Xtream did not provide imdb_id/tmdb_id.
       Uses Cinemeta (public, keyless, CORS *, supports localized PT/ES/EN titles). */
    function imdbIdFor(seriesName) {
        var key = nameKey(seriesName);
        if (!key) return Promise.resolve('');
        var cacheKey = 'skip_imdb_v1:' + key;
        var cached = Store.get(cacheKey, null);
        if (cached && cached.at + (cached.id ? HIT_TTL : NONE_TTL) > Date.now()) {
            return Promise.resolve(cached.id || '');
        }
        var q = String(seriesName || '')
            .replace(/\[[^\]]*\]|\([^)]*\)/g, ' ')
            .replace(/\s+/g, ' ').trim();
        if (!q) return Promise.resolve('');
        var url = 'https://v3-cinemeta.strem.io/catalog/series/top/search=' + encodeURIComponent(q) + '.json';
        return getJson('cinemeta', url).then(function (data) {
            var metas = (data && data.metas) || [];
            var chosen = '';
            for (var i = 0; i < metas.length; i++) {
                var m = metas[i];
                var id = String((m && (m.imdb_id || m.id)) || '').trim();
                if (!/^tt\d+$/i.test(id)) continue;
                var mk = nameKey(m.name);
                if (mk === key || (mk.length >= 4 && key.indexOf(mk) === 0)) {
                    chosen = id;
                    break;
                }
                if (!chosen) chosen = id;
            }
            Store.set(cacheKey, { id: chosen, at: Date.now() });
            return chosen;
        }, function () {
            return '';
        });
    }

    /* ── Merging ─────────────────────────────────────────────────────────── */

    /* First valid timing per type, in the order of the sources for this title. */
    function pickSegments(lists, order, duration) {
        var out = {};
        order.forEach(function (src) {
            (lists[src] || []).forEach(function (seg) {
                if (out[seg.type] || !validSegment(seg, duration)) return;
                out[seg.type] = seg;
            });
        });
        return out;
    }

    /* ── Cache ───────────────────────────────────────────────────────────── */

    /* The title ids are part of the key: an episode first looked up without them must
       be looked up again once they arrive, and must not be answered from that earlier
       empty result. */
    function episodeCacheKey(meta, duration) {
        return 'skip_seg_v1:' + String(meta.series_id || nameKey(meta.series_name)) + ':' +
               String(meta.season) + ':' + String(meta.episode) + ':' + Math.round(duration) +
               ':' + String(meta.imdb_id || '-') + ':' + String(meta.tmdb_id || '-');
    }

    function fixKey(meta) {
        return String(meta.series_id || nameKey(meta.series_name)) + ':' +
               String(meta.season) + ':' + String(meta.episode);
    }

    function readCache(key) {
        var entry = Store.get(key, null);
        if (!entry) return null;
        var ttl = entry.error ? ERROR_TTL : (entry.segs && entry.segs.length ? HIT_TTL : NONE_TTL);
        return entry.at + ttl > Date.now() ? entry : null;
    }

    /* ── Current episode ─────────────────────────────────────────────────── */

    var _cur = null;      // { key, duration, fetched: { type: seg }, src }
    var _listeners = [];

    function notify() {
        for (var i = 0; i < _listeners.length; i++) {
            try { _listeners[i](); } catch (e) {}
        }
    }

    function usableIds(meta) {
        var season = parseInt(meta.season, 10), episode = parseInt(meta.episode, 10);
        return season > 0 && episode > 0 ? { season: season, episode: episode } : null;
    }

    /* Loads the segments for this episode, once per episode and running length. The cache
       answers first, so an episode that was played before needs no network at all. */
    function load(meta, duration) {
        if (!meta || meta.type !== 'episode' || !(duration >= MIN_DURATION)) return;
        var ids = usableIds(meta);
        if (!ids) return;
        var dur = Math.round(duration);
        var key = episodeCacheKey(meta, dur);
        if (_cur && _cur.key === key) return;

        _cur = { key: key, duration: dur, fetched: {}, src: '', meta: meta };
        var cur = _cur;
        var cached = readCache(key);
        if (cached) {
            apply(cur, cached.segs || [], cached.src || '');
            return;
        }

        /* Run ID-based sources (IntroDB, SkipDB, TheIntroDB) in parallel with the
           anime MAL-id lookup. When Xtream omits imdb_id/tmdb_id, resolve imdb_id
           from the series title via Cinemeta first. */
        var seriesTitle = meta.series_name || meta.search_name || meta.name || '';
        var imdbStep = (meta.imdb_id || meta.tmdb_id)
            ? Promise.resolve(meta.imdb_id || '')
            : imdbIdFor(seriesTitle);
        var basePromise = imdbStep.then(function (resolvedImdb) {
            if (_cur !== cur) return [];
            var imdbId = meta.imdb_id || resolvedImdb || '';
            var tmdbId = meta.tmdb_id || '';
            var baseCalls = {};
            baseCalls.introdb = imdbId ? fetchIntroDb(imdbId, ids.season, ids.episode) : null;
            baseCalls.skipdb = imdbId ? fetchSkipDb(imdbId, ids.season, ids.episode, dur) : null;
            baseCalls.theintrodb = (tmdbId || imdbId) ? fetchTheIntroDb(tmdbId, imdbId, ids.season, ids.episode, dur) : null;
            var baseNames = Object.keys(baseCalls).filter(function (n) { return baseCalls[n]; });
            return Promise.all(baseNames.map(function (n) {
                return baseCalls[n].then(function (list) { return { name: n, list: list, ok: true }; },
                                         function () { return { name: n, list: [], ok: false }; });
            }));
        });
        var animePromise = malIdFor(seriesTitle).then(function (malId) {
            if (!malId || _cur !== cur) return { malId: malId, list: [], ok: true };
            return fetchAniSkip(malId, ids.episode, dur).then(
                function (list) { return { malId: malId, list: list, ok: true }; },
                function () { return { malId: malId, list: [], ok: false }; }
            );
        });

        Promise.all([basePromise, animePromise]).then(function (pair) {
            if (_cur !== cur) return;
            var baseAnswers = pair[0], animeAns = pair[1];
            var lists = {}, failed = false;
            baseAnswers.forEach(function (a) { lists[a.name] = a.list; if (!a.ok) failed = true; });
            if (animeAns.malId) {
                lists.aniskip = animeAns.list;
                if (!animeAns.ok) failed = true;
            }
            var order = animeAns.malId
                ? ['aniskip', 'introdb', 'skipdb', 'theintrodb']
                : ['introdb', 'skipdb', 'theintrodb'];
            var picked = pickSegments(lists, order, dur);
            /* Lazy fallback to Open Anime Timestamps only when an anime still lacks intro/outro. */
            var needOat = animeAns.malId && (!picked.intro || !picked.outro);
            var oatStep = needOat
                ? fetchOpenAnimeTimestamps(animeAns.malId, ids.episode, dur).then(function (oatList) {
                    lists.oat = oatList;
                    return pickSegments(lists, order.concat(['oat']), dur);
                }, function () { return picked; })
                : Promise.resolve(picked);
            return oatStep.then(function (finalPicked) {
                var segs = [], srcs = {};
                TYPES.forEach(function (t) {
                    if (!finalPicked[t]) return;
                    segs.push(finalPicked[t]);
                    srcs[finalPicked[t].src] = true;
                });
                var src = Object.keys(srcs).join('+');
                if (_cur !== cur) return;
                Store.set(key, { at: Date.now(), segs: segs, src: src, error: failed && !segs.length });
                apply(cur, segs, src);
            });
        })['catch'](function () {});
    }

    function apply(cur, segs, src) {
        cur.fetched = {};
        segs.forEach(function (seg) { cur.fetched[seg.type] = seg; });
        cur.src = src;
        notify();
    }

    /* ── Viewer corrections ──────────────────────────────────────────────── */

    function fixes() { return Store.get(FIX_KEY, {}) || {}; }

    /* Records one edge of a segment for the current episode. Start and end are seconds into
       the file. Rejected when it would leave the segment empty or backwards. */
    function setFix(type, which, seconds) {
        if (!_cur || TYPES.indexOf(type) < 0 || !(seconds >= 0)) return false;
        var meta = _cur.meta;
        if (!meta) return false;
        var all = fixes();
        var k = fixKey(meta);
        var entry = all[k] || {};
        var seg = entry[type] || {};
        seg[which] = Math.round(seconds * 10) / 10;
        if (seg.start != null && seg.end != null && !(seg.end > seg.start)) return false;
        entry[type] = seg;
        all[k] = entry;
        Store.set(FIX_KEY, all);
        notify();
        return true;
    }

    function clearFix(type) {
        if (!_cur || !_cur.meta) return;
        var all = fixes();
        var k = fixKey(_cur.meta);
        if (!all[k]) return;
        delete all[k][type];
        if (!Object.keys(all[k]).length) delete all[k];
        Store.set(FIX_KEY, all);
        notify();
    }

    function fixFor(type) {
        if (!_cur || !_cur.meta) return null;
        var entry = fixes()[fixKey(_cur.meta)];
        return (entry && entry[type]) || null;
    }

    /* ── What the player asks ────────────────────────────────────────────── */

    /* The viewer's own edges for this type on another episode of the same series. Used only when no
       database answers for this episode: a series keeps its intro at about the same place, so a mark
       made once suggests the skip for the rest of its season, then for the rest of the series. */
    function sharedFix(type) {
        if (!_cur || !_cur.meta) return null;
        var meta = _cur.meta;
        var own = fixKey(meta);
        var seriesPrefix = String(meta.series_id || nameKey(meta.series_name)) + ':';
        var seasonPrefix = seriesPrefix + String(meta.season) + ':';
        var all = fixes();
        var prefixes = [seasonPrefix, seriesPrefix];
        for (var p = 0; p < prefixes.length; p++) {
            for (var k in all) {
                if (!Object.prototype.hasOwnProperty.call(all, k)) continue;
                if (k === own || k.indexOf(prefixes[p]) !== 0) continue;
                var seg = all[k] && all[k][type];
                if (seg && seg.start != null && seg.end != null && seg.end > seg.start) return seg;
            }
        }
        return null;
    }

    /* The segment a type has for this episode: the viewer's edge when they set one, the
       database's otherwise. Null unless both edges are known and make a real span. */
    function get(type) {
        if (!_cur || TYPES.indexOf(type) < 0) return null;
        var fix = fixFor(type) || {};
        var fetched = _cur.fetched[type] || null;
        var shared = !fetched && fix.start == null && fix.end == null ? sharedFix(type) : null;
        var start = fix.start != null ? fix.start : (fetched ? fetched.start : (shared ? shared.start : null));
        var end = fix.end != null ? fix.end : (fetched ? fetched.end : (shared ? shared.end : null));
        if (start == null || end == null) return null;
        var own = fix.start == null && fix.end == null;
        var src = own ? (fetched ? fetched.src : (shared ? 'shared' : '')) : 'manual';
        var seg = { type: type, start: start, end: end, src: src };
        if (!validSegment(seg, _cur.duration) && !(fix.start != null || fix.end != null)) return null;
        if (!(end > start) || start < 0 || end > _cur.duration + 1) return null;
        return seg;
    }

    /* Types whose span contains this moment, in the order they should be offered. */
    function activeAt(t) {
        var out = [];
        TYPES.forEach(function (type) {
            var seg = get(type);
            if (seg && t >= seg.start && t < seg.end - 0.5) out.push(type);
        });
        return out;
    }

    /* Where a skip for this type lands: the end of its span. */
    function skipTarget(type) {
        var seg = get(type);
        return seg ? seg.end : null;
    }

    function onChange(fn) { if (typeof fn === 'function') _listeners.push(fn); }

    /* Where the timings in use came from ('skipdb', 'theintrodb', 'aniskip', 'manual',
       joined with '+'), or '' when no source answered for this episode. */
    function sources() { return _cur ? (_cur.src || '') : ''; }

    /* True once a lookup has been started for the episode now playing. */
    function loaded() { return !!_cur; }

    /* The first version of this player stored a guessed intro end per series and
       jumped to it. Those values were never confirmed, so they are removed here. */
    Store.remove('vod_intro_end');

    window.SkipSegments = {
        TYPES: TYPES,
        LABELS: LABELS,
        NAMES: NAMES,
        prefs: prefs,
        setPref: setPref,
        load: load,
        get: get,
        activeAt: activeAt,
        skipTarget: skipTarget,
        setFix: setFix,
        clearFix: clearFix,
        fixFor: fixFor,
        onChange: onChange,
        sources: sources,
        loaded: loaded,
        /* Test hooks. */
        _nameKey: nameKey,
        _validSegment: validSegment,
        _pickSegments: pickSegments
    };
}());
