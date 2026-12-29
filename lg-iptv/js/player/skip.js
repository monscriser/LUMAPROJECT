"use strict";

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
    intro: 'Pular abertura',
    recap: 'Pular recapitulação',
    outro: 'Pular encerramento',
    credits: 'Pular créditos'
  };
  var NAMES = {
    intro: 'Abertura',
    recap: 'Recapitulação',
    outro: 'Encerramento',
    credits: 'Créditos'
  };
  var PREF_KEY = 'skip_prefs_v1';
  var FIX_KEY = 'skip_fix_v1';
  var DAY = 86400000;
  var HIT_TTL = 30 * DAY; // a timing that a database gave us
  var NONE_TTL = 2 * DAY; // the databases answered and had nothing
  var ERROR_TTL = 60 * 60000; // a lookup that failed (offline, timeout): try again soon

  var MIN_DURATION = 60; // seconds; shorter files are not episodes worth skipping in
  var MIN_LEN = 3;
  var MAX_LEN = {
    intro: 300,
    recap: 300,
    outro: 600,
    credits: 1500
  };
  var AUTO_TOLERANCE = 30; // seconds: AniSkip's episode length must match ours closely (allows IPTV re-encodes)

  /* Minimum spacing between requests to one host, so a busy series cannot exceed a
     database's limit (SkipDB documents 30 a minute). */
  var MIN_GAP = {
    skipdb: 2100,
    introdb: 600,
    theintrodb: 1000,
    aniskip: 500,
    jikan: 1100,
    oat: 2000
  };
  var DEFAULT_PREFS = {
    autoIntro: false,
    autoRecap: false,
    autoOutro: false,
    autoCredits: false,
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
      return new Promise(function (resolve) {
        setTimeout(resolve, wait);
      });
    }).then(function () {
      _lastCall[host] = Date.now();
      return run();
    });
    _queue[host] = next.then(function () {}, function () {});
    return next;
  }
  function getJson(host, url) {
    return paced(host, function () {
      return Net.json(url, {
        timeout: 8000
      });
    });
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
    var url = 'https://api.skipdb.tv/api/segments?imdb_id=' + encodeURIComponent(imdb) + '&season=' + season + '&episode=' + episode + '&duration=' + Math.round(duration);
    return getJson('skipdb', url).then(function (data) {
      var segs = data && data.segments || {};
      var out = [];
      ['intro', 'recap', 'outro'].forEach(function (type) {
        var s = segs[type];
        /* SkipDB marks where its crowd timing did not line up ("shifted", "out-of-range").
           Accept exact or agnostic matches. */
        if (!s || s.match && s.match !== 'exact' && s.match !== 'agnostic') return;
        out.push({
          type: type,
          start: s.start_ms / 1000,
          end: s.end_ms / 1000,
          src: 'skipdb'
        });
      });
      return out;
    });
  }
  function fetchIntroDb(imdb, season, episode) {
    var url = 'https://api.introdb.app/segments?imdb_id=' + encodeURIComponent(imdb) + '&season=' + season + '&episode=' + episode;
    return getJson('introdb', url).then(function (data) {
      var out = [];
      if (!data) return out;
      ['intro', 'recap', 'outro'].forEach(function (type) {
        var s = data[type];
        if (!s) return;
        var start = s.start_ms != null ? s.start_ms / 1000 : s.start_sec;
        var end = s.end_ms != null ? s.end_ms / 1000 : s.end_sec;
        if (start == null || end == null) return;
        out.push({
          type: type,
          start: start,
          end: end,
          src: 'introdb'
        });
      });
      return out;
    });
  }
  var _oatPromise = null;
  function loadOpenAnimeTimestamps() {
    if (!_oatPromise) {
      var url = 'https://raw.githubusercontent.com/jonbarrow/open-anime-timestamps/master/timestamps.json';
      _oatPromise = paced('oat', function () {
        return Net.json(url, {
          timeout: 15000
        });
      }).then(function (data) {
        return data || {};
      }, function () {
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
          out.push({
            type: 'intro',
            start: ep.opening_start,
            end: opEnd,
            src: 'open-anime-timestamps'
          });
        }
        if (typeof ep.ending_start === 'number' && ep.ending_start >= 0) {
          var edEnd = Math.min(duration, ep.ending_start + 90);
          out.push({
            type: 'outro',
            start: ep.ending_start,
            end: edEnd,
            src: 'open-anime-timestamps'
          });
        }
        break;
      }
      return out;
    });
  }
  function fetchTheIntroDb(tmdb, imdb, season, episode, duration) {
    var idParam = tmdb ? 'tmdb_id=' + encodeURIComponent(tmdb) : 'imdb_id=' + encodeURIComponent(imdb);
    var url = 'https://api.theintrodb.org/v3/media?' + idParam + '&season=' + season + '&episode=' + episode;
    return getJson('theintrodb', url).then(function (data) {
      var out = [];
      function take(list, type) {
        (list || []).forEach(function (s) {
          /* An open end (null) is not a time we can confirm, so it is not used:
             skipping to the end of the file would also skip post-credit scenes. */
          if (!s || s.end_ms == null || (s.start_ms == null && type !== 'intro')) return;
          out.push({
            type: type,
            start: s.start_ms == null ? 0 : s.start_ms / 1000,
            manualOnly: s.start_ms == null,
            end: s.end_ms / 1000,
            src: 'theintrodb'
          });
        });
      }
      take(data && data.intro, 'intro');
      take(data && data.recap, 'recap');
      take(data && data.outro, 'outro');
      take(data && data.credits, 'credits');
      if (out.some(function (seg) { return validSegment(seg, duration); })) return out;
      if (!tmdb) return out;
      var urlV1 = 'https://api.theintrodb.org/v1/segments?tmdb_id=' + encodeURIComponent(tmdb) + '&season=' + season + '&episode=' + episode;
      return getJson('theintrodb', urlV1).then(function (d1) {
        var segs = d1 && d1.segments || [];
        segs.forEach(function (s) {
          if (!s) return;
          var t = String(s.type || '').toLowerCase();
          var mapped = t === 'intro' || t === 'opening' ? 'intro' : t === 'recap' ? 'recap' : t === 'outro' ? 'outro' : t === 'credits' ? 'credits' : null;
          if (!mapped) return;
          var st = s.start_ms != null ? s.start_ms / 1000 : s.start;
          var en = s.end_ms != null ? s.end_ms / 1000 : s.end;
          if (st == null || en == null) return;
          out.push({ type: mapped, start: st, end: en, src: 'theintrodb' });
        });
        return out;
      }, function () {
        return out;
      });
    });
  }
  function fetchAniSkip(mal, episode, duration) {
    var url = 'https://api.aniskip.com/v2/skip-times/' + mal + '/' + episode + '?types=op&types=ed&types=recap&episodeLength=' + Math.round(duration);
    return getJson('aniskip', url).then(function (data) {
      var out = [];
      (data && data.results || []).forEach(function (r) {
        var type = r.skipType === 'op' ? 'intro' : r.skipType === 'ed' ? 'outro' : r.skipType === 'recap' ? 'recap' : null;
        if (!type || !r.interval) return;
        /* AniSkip reports the length of the file it timed. A different length is a
           different cut or version, so its times do not apply here. */
        if (r.episodeLength && Math.abs(r.episodeLength - duration) > AUTO_TOLERANCE) return;
        out.push({
          type: type,
          start: r.interval.startTime,
          end: r.interval.endTime,
          src: 'aniskip'
        });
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
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json'
        },
        body: JSON.stringify(body),
        timeout: 6000
      });
    });
  }
  function malIdFromAniList(seriesName, key, season) {
    var effSeason = Math.max(1, parseInt(season, 10) || 1);
    var q1 = 'query($s:String){Page(perPage:5){media(search:$s,type:ANIME,format:TV){id idMal title{romaji english} relations{edges{relationType node{id idMal format}}}}}}';
    var qNext = 'query($id:Int){Media(id:$id){id idMal relations{edges{relationType node{id idMal format}}}}}';
    return postJson('anilist', 'https://graphql.anilist.co', {
      query: q1,
      variables: {
        s: seriesName
      }
    }).then(function (data) {
      var list = data && data.data && data.data.Page && data.data.Page.media || [];
      var cur = null;
      for (var i = 0; i < list.length; i++) {
        var m = list[i];
        if (!m || !m.idMal) continue;
        var romaji = m.title && m.title.romaji;
        var english = m.title && m.title.english;
        if (nameKey(romaji) === key || nameKey(english) === key) {
          cur = m;
          break;
        }
        if (!cur) cur = m;
      }
      if (!cur) return null;
      if (effSeason === 1) return { id: cur.idMal, continuous: false };
      function walk(node, step) {
        var edges = node && node.relations && node.relations.edges || [];
        var seq = null;
        for (var j = 0; j < edges.length; j++) {
          var e = edges[j];
          if (e && e.relationType === 'SEQUEL' && e.node && e.node.format === 'TV' && e.node.idMal) {
            seq = e.node;
            break;
          }
        }
        if (!seq) {
          /* Continuous long-running anime (e.g. One Piece, Naruto, Bleach) with no separate TV sequel. */
          return Promise.resolve({ id: cur.idMal, continuous: true });
        }
        if (step >= effSeason - 1) return Promise.resolve({ id: seq.idMal, continuous: false });
        return postJson('anilist', 'https://graphql.anilist.co', {
          query: qNext,
          variables: {
            id: seq.id
          }
        }).then(function (dn) {
          var nextNode = dn && dn.data && dn.data.Media || null;
          return nextNode ? walk(nextNode, step + 1) : { id: cur.idMal, continuous: true };
        }, function () {
          return { id: cur.idMal, continuous: true };
        });
      }
      return walk(cur, 1);
    }, function () {
      return null;
    });
  }

  /* MyAnimeList id for a series name + season: tries candidate titles (English first, then IPTV title)
     using AniList TV SEQUEL chain + continuous-anime fallback, then Jikan fallback. */
  function malIdFor(candidates, season) {
    var names = Array.isArray(candidates) ? candidates : [candidates];
    var clean = [];
    var seenKeys = {};
    for (var i = 0; i < names.length; i++) {
      var raw = String(names[i] || '').replace(/\[[^\]]*\]|\([^)]*\)/g, ' ').replace(/\s+/g, ' ').trim();
      var k = nameKey(raw);
      if (!k || seenKeys[k]) continue;
      seenKeys[k] = true;
      clean.push({ name: raw, key: k });
    }
    if (!clean.length) return Promise.resolve(null);
    var effSeason = Math.max(1, parseInt(season, 10) || 1);
    var primaryKey = clean[0].key;
    var cacheKey = 'skip_mal_v3:' + primaryKey + ':s' + effSeason;
    var cached = Store.get(cacheKey, null);
    if (cached && cached.at + (cached.id ? HIT_TTL : NONE_TTL) > Date.now()) {
      return Promise.resolve(cached.id ? { id: cached.id, continuous: !!cached.continuous } : null);
    }
    function tryIdx(idx) {
      if (idx >= clean.length) return Promise.resolve(null);
      return malIdFromAniList(clean[idx].name, clean[idx].key, effSeason).then(function (res) {
        if (res && res.id) return res;
        return tryIdx(idx + 1);
      });
    }
    return tryIdx(0).then(function (res) {
      if (res && res.id) {
        Store.set(cacheKey, { id: res.id, continuous: !!res.continuous, at: Date.now() });
        return res;
      }
      var qName = clean[0].name;
      var qKey = clean[0].key;
      var url = 'https://api.jikan.moe/v4/anime?q=' + encodeURIComponent(qName) + '&limit=5';
      return getJson('jikan', url).then(function (data) {
        var tvMatches = [],
          allMatches = [];
        (data && data.data || []).forEach(function (a) {
          if (nameKey(a.title) === qKey || nameKey(a.title_english) === qKey) {
            allMatches.push(a.mal_id);
            if (a.type === 'TV') tvMatches.push(a.mal_id);
          }
        });
        var jid = tvMatches.length ? tvMatches[0] : allMatches.length ? allMatches[0] : null;
        var continuous = effSeason > 1 && !!jid;
        Store.set(cacheKey, { id: jid, continuous: continuous, at: Date.now() });
        return jid ? { id: jid, continuous: continuous } : null;
      }, function () {
        return null;
      });
    });
  }

  /* Resolve IMDb id AND official English title via Cinemeta (free, keyless, CORS *, supports PT/ES/EN). */
  function cinemetaInfoFor(seriesName, knownImdb, season) {
    var key = nameKey(seriesName);
    if (!key && !knownImdb) return Promise.resolve({ imdb: '', name: '' });
    var yrMatch = /\b(19\d{2}|20\d{2})\b/.exec(String(seriesName || ''));
    var hintYear = yrMatch ? parseInt(yrMatch[1], 10) : 0;
    var multiSeason = (parseInt(season, 10) || 1) > 2;
    var cacheKey = 'skip_cm_v4:' + (knownImdb || (key + (hintYear ? ':' + hintYear : '') + (multiSeason ? ':ms' : '')));
    var cached = Store.get(cacheKey, null);
    if (cached && cached.at + (cached.imdb ? HIT_TTL : NONE_TTL) > Date.now()) {
      return Promise.resolve({ imdb: cached.imdb || knownImdb || '', name: cached.name || '' });
    }
    var q = String(seriesName || '').replace(/\[[^\]]*\]|\([^)]*\)/g, ' ').replace(/\s+/g, ' ').trim();
    if (!q) return Promise.resolve({ imdb: knownImdb || '', name: '' });
    var url = 'https://v3-cinemeta.strem.io/catalog/series/top/search=' + encodeURIComponent(q) + '.json';
    return getJson('cinemeta', url).then(function (data) {
      var metas = data && data.metas || [];
      var exact = [];
      var fallback = null;
      for (var i = 0; i < metas.length; i++) {
        var m = metas[i];
        var id = String(m && (m.imdb_id || m.id) || '').trim();
        if (!/^tt\d+$/i.test(id)) continue;
        var relYr = 0;
        var rm = /\b(19\d{2}|20\d{2})\b/.exec(String(m.releaseInfo || ''));
        if (rm) relYr = parseInt(rm[1], 10);
        var cand = { imdb: id, name: String(m.name || ''), year: relYr };
        if (knownImdb && id.toLowerCase() === knownImdb.toLowerCase()) {
          exact = [cand];
          break;
        }
        var mk = nameKey(m.name);
        if (mk === key || mk.length >= 4 && key.indexOf(mk) === 0) {
          exact.push(cand);
        } else if (!fallback) {
          fallback = cand;
        }
      }
      var chosen = null;
      if (exact.length === 1) {
        chosen = exact[0];
      } else if (exact.length > 1) {
        if (hintYear) {
          for (var j = 0; j < exact.length; j++) {
            if (exact[j].year === hintYear) { chosen = exact[j]; break; }
          }
        }
        if (!chosen && multiSeason) {
          /* A multi-season show (e.g. One Piece S08) belongs to the older long-running series, not a recent remake. */
          exact.sort(function (a, b) { return (a.year || 9999) - (b.year || 9999); });
          chosen = exact[0];
        }
        if (!chosen) chosen = exact[0];
      }
      var res = chosen || fallback || { imdb: knownImdb || '', name: '' };
      Store.set(cacheKey, { imdb: res.imdb, name: res.name, at: Date.now() });
      return { imdb: res.imdb, name: res.name };
    }, function () {
      return { imdb: knownImdb || '', name: '' };
    });
  }

  /* Maps (season, episode) -> absolute episode number for continuous anime (e.g. One Piece S08E02 -> 132)
     by counting episodes in earlier seasons from Cinemeta's free series metadata (compactly cached 30d). */
  function absoluteEpisodeFor(imdbId, season, episode) {
    if (!imdbId || !(season > 1) || !(episode > 0)) return Promise.resolve(episode);
    var cacheKey = 'skip_epcounts_v1:' + imdbId;
    var cached = Store.get(cacheKey, null);
    function calc(counts) {
      if (!counts) return episode;
      var sum = 0;
      for (var s = 1; s < season; s++) {
        sum += Number(counts[String(s)]) || 0;
      }
      return sum > 0 ? sum + episode : episode;
    }
    if (cached && cached.counts && cached.at + HIT_TTL > Date.now()) {
      return Promise.resolve(calc(cached.counts));
    }
    var url = 'https://v3-cinemeta.strem.io/meta/series/' + encodeURIComponent(imdbId) + '.json';
    return getJson('cinemeta', url).then(function (data) {
      var vids = data && data.meta && data.meta.videos || [];
      var counts = {};
      for (var i = 0; i < vids.length; i++) {
        var v = vids[i];
        if (!v || !(v.season >= 1)) continue;
        var sk = String(v.season);
        counts[sk] = (counts[sk] || 0) + 1;
      }
      Store.set(cacheKey, { counts: counts, at: Date.now() });
      return calc(counts);
    }, function () {
      return episode;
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
    return 'skip_seg_v3:' + String(meta.series_id || nameKey(meta.series_name)) + ':' + String(meta.season) + ':' + String(meta.episode) + ':' + Math.round(duration) + ':' + String(meta.imdb_id || '-') + ':' + String(meta.tmdb_id || '-');
  }
  function fixKey(meta) {
    return String(meta.series_id || nameKey(meta.series_name)) + ':' + String(meta.season) + ':' + String(meta.episode);
  }
  function readCache(key) {
    var entry = Store.get(key, null);
    if (!entry) return null;
    var ttl = entry.error ? ERROR_TTL : entry.segs && entry.segs.length ? HIT_TTL : NONE_TTL;
    return entry.at + ttl > Date.now() ? entry : null;
  }

  /* ── Current episode ─────────────────────────────────────────────────── */

  var _cur = null; // { key, duration, fetched: { type: seg }, src }
  var _listeners = [];
  function notify() {
    for (var i = 0; i < _listeners.length; i++) {
      try {
        _listeners[i]();
      } catch (e) {}
    }
  }
  function usableIds(meta) {
    var season = parseInt(meta.season, 10),
      episode = parseInt(meta.episode, 10);
    return season > 0 && episode > 0 ? {
      season: season,
      episode: episode
    } : null;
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
    _cur = {
      key: key,
      duration: dur,
      fetched: {},
      src: '',
      meta: meta
    };
    var cur = _cur;
    var cached = readCache(key);
    if (cached) {
      apply(cur, cached.segs || [], cached.src || '');
      return;
    }

    /* Resolve IMDb id + English title via Cinemeta first (works for PT-BR titles like "Ataque dos Titas"
       and also when Xtream only gave tmdb_id), then run ALL 5 APIs in parallel:
       IntroDB, SkipDB, TheIntroDB (v3+v1), AniSkip (with AniList SEQUEL + continuous absolute episode
       numbering for One Piece/Naruto/Bleach), and Open Anime Timestamps fallback. */
    var seriesTitle = meta.series_name || meta.search_name || meta.name || '';
    cinemetaInfoFor(seriesTitle, meta.imdb_id || '', ids.season).then(function (cmInfo) {
      if (_cur !== cur) return;
      var imdbId = meta.imdb_id || (cmInfo && cmInfo.imdb) || '';
      var tmdbId = meta.tmdb_id || '';
      var englishTitle = (cmInfo && cmInfo.name) || '';

      var baseCalls = {};
      baseCalls.introdb = imdbId ? fetchIntroDb(imdbId, ids.season, ids.episode) : null;
      baseCalls.skipdb = imdbId ? fetchSkipDb(imdbId, ids.season, ids.episode, dur) : null;
      baseCalls.theintrodb = tmdbId || imdbId ? fetchTheIntroDb(tmdbId, imdbId, ids.season, ids.episode, dur) : null;
      var baseNames = Object.keys(baseCalls).filter(function (n) {
        return baseCalls[n];
      });
      var basePromise = Promise.all(baseNames.map(function (n) {
        return baseCalls[n].then(function (list) {
          if (_cur === cur && !cur.fetched.intro) {
            var intro = list.filter(function (seg) { return seg.type === 'intro' && validSegment(seg, dur); })[0];
            if (intro) apply(cur, [intro], intro.src);
          }
          return { name: n, list: list, ok: true };
        }, function () {
          return { name: n, list: [], ok: false };
        });
      }));

      var animePromise = malIdFor([englishTitle, seriesTitle], ids.season).then(function (malRes) {
        if (!malRes || !malRes.id || _cur !== cur) return { malId: null, epNum: ids.episode, list: [], ok: true };
        var epStep = malRes.continuous && ids.season > 1
          ? absoluteEpisodeFor(imdbId, ids.season, ids.episode)
          : Promise.resolve(ids.episode);
        return epStep.then(function (epNum) {
          if (_cur !== cur) return { malId: malRes.id, epNum: epNum, list: [], ok: true };
          return fetchAniSkip(malRes.id, epNum, dur).then(function (list) {
            return { malId: malRes.id, epNum: epNum, list: list, ok: true };
          }, function () {
            return { malId: malRes.id, epNum: epNum, list: [], ok: false };
          });
        });
      });

      return Promise.all([basePromise, animePromise]).then(function (pair) {
        if (_cur !== cur) return;
        var baseAnswers = pair[0],
          animeAns = pair[1];
        var lists = {},
          failed = false;
        baseAnswers.forEach(function (a) {
          lists[a.name] = a.list;
          if (!a.ok) failed = true;
        });
        if (animeAns.malId) {
          lists.aniskip = animeAns.list;
          if (!animeAns.ok) failed = true;
        }
        var order = animeAns.malId ? ['aniskip', 'introdb', 'skipdb', 'theintrodb'] : ['introdb', 'skipdb', 'theintrodb'];
        var picked = pickSegments(lists, order, dur);
        /* Lazy fallback to Open Anime Timestamps only when an anime still lacks intro/outro. */
        var needOat = animeAns.malId && (!picked.intro || !picked.outro);
        var oatStep = needOat ? fetchOpenAnimeTimestamps(animeAns.malId, animeAns.epNum || ids.episode, dur).then(function (oatList) {
          lists.oat = oatList;
          return pickSegments(lists, order.concat(['oat']), dur);
        }, function () {
          return picked;
        }) : Promise.resolve(picked);
        return oatStep.then(function (finalPicked) {
          var segs = [],
            srcs = {};
          TYPES.forEach(function (t) {
            if (!finalPicked[t]) return;
            segs.push(finalPicked[t]);
            srcs[finalPicked[t].src] = true;
          });
          var src = Object.keys(srcs).join('+');
          if (_cur !== cur) return;
          Store.set(key, {
            at: Date.now(),
            segs: segs,
            src: src,
            error: failed && !segs.length
          });
          apply(cur, segs, src);
        });
      });
    })['catch'](function () {});
  }
  function apply(cur, segs, src) {
    cur.fetched = {};
    segs.forEach(function (seg) {
      cur.fetched[seg.type] = seg;
    });
    cur.src = src;
    notify();
  }

  /* ── Viewer corrections ──────────────────────────────────────────────── */

  function fixes() {
    return Store.get(FIX_KEY, {}) || {};
  }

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
    return entry && entry[type] || null;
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
    var start = fix.start != null ? fix.start : fetched ? fetched.start : shared ? shared.start : null;
    var end = fix.end != null ? fix.end : fetched ? fetched.end : shared ? shared.end : null;
    if (start == null || end == null) return null;
    var own = fix.start == null && fix.end == null;
    var src = own ? fetched ? fetched.src : shared ? 'shared' : '' : 'manual';
    var seg = {
      type: type,
      start: start,
      end: end,
      manualOnly: !!(fetched && fetched.manualOnly && fix.start == null),
      src: src
    };
    if (!validSegment(seg, _cur.duration) && !(fix.start != null || fix.end != null)) return null;
    if (!(end > start) || start < 0 || end > _cur.duration + 1) return null;
    return seg;
  }

  /* Types whose span contains this moment, in the order they should be offered.
     For intros, allow a 15s early lead-in so IPTV encodes with slightly shorter cold-opens
     still surface the skip button on time. */
  function activeAt(t, controlsOpen) {
    var out = [];
    TYPES.forEach(function (type) {
      var seg = get(type);
      if (!seg) return;
      var startAt = type === 'intro' ? (controlsOpen ? 0 : Math.max(0, seg.start - 15)) : seg.start;
      if (t >= startAt && t < seg.end - 0.5) out.push(type);
    });
    return out;
  }

  /* Where a skip for this type lands: the end of its span. */
  function skipTarget(type) {
    var seg = get(type);
    return seg ? seg.end : null;
  }
  function onChange(fn) {
    if (typeof fn === 'function') _listeners.push(fn);
  }

  /* Where the timings in use came from ('skipdb', 'theintrodb', 'aniskip', 'manual',
     joined with '+'), or '' when no source answered for this episode. */
  function sources() {
    return _cur ? _cur.src || '' : '';
  }

  /* True once a lookup has been started for the episode now playing. */
  function loaded() {
    return !!_cur;
  }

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
})();
