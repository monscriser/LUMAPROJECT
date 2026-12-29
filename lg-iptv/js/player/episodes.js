/* player/episodes.js — Next episode, Skip intro, and the end-of-episode
 * hand-off. Exposes window.Episodes.
 *
 * ── What the provider gives us, and what it doesn't ─────────────────────────
 * Xtream panels return an episode list and nothing else. There are no chapter
 * markers, no intro/outro timestamps, no "credits start here" — none of the
 * metadata a streaming service uses to place a Skip Intro button. So this file
 * cannot detect an intro, and does not pretend to:
 *
 *   Next episode  is exact. The whole season travels in the play metadata, so
 *                 moving on is just picking the next entry — no guesswork, and
 *                 no request to a panel that may be slow or down by the time an
 *                 episode ends. This doubles as the outro skip: the useful
 *                 thing to do over the closing credits is start the next one.
 *
 *   Skip intro    is a default that LEARNS. The first time you use it on a
 *                 series it jumps a typical intro length. Where you land is
 *                 remembered for that series, and from the next episode on the
 *                 button jumps straight to that point — which is right, because
 *                 a series uses the same intro every episode. Press it again
 *                 and it moves further on and remembers the new spot.
 *
 * The honest summary: episode 1 of a series gets an approximate skip, and every
 * episode after it gets the one you chose.
 *
 * ES5 — Babel target is Chrome 38.                                            */
window.Episodes = (function () {
    'use strict';

    /* Skip times come only from player/skip.js (confirmed database entries or the
       viewer's own marks). Nothing here guesses where an intro or ending is. */

    /* Seconds to wait before moving on by itself once an episode ends. Long
       enough to say no, short enough not to feel stuck. */
    var AUTONEXT_SEC = 8;

    var _meta = null;
    var _metaNote = '';    // why the handover was rejected, if it was
    var _video = null;
    var _onPlay = null;          // caller-supplied: start this playlist entry


    /* ── Playlist ─────────────────────────────────────────────────────────────
       Two ways to get one, and the second is what makes the Next button
       dependable.

       The fast path is the season the VOD page sent along in the play metadata:
       no request, available the instant the page loads.

       The fallback is fetching it here from series_id. That path exists because
       the fast one has too many ways to come up empty — resuming from Continue
       Watching, a localStorage write that hit quota, returning to a title by
       any route that didn't come through the episode list. Every one of those
       used to silently produce a player with no Next button on a series that
       obviously has a next episode. Now the worst case is that the button
       appears a moment late instead of not at all. */
    var _resolved = null;        // playlist fetched here, when meta had none
    var _resolvedIndex = -1;
    var _onReady = null;
    var _onMeta = null;          // told when the metadata gains a name, cover or episode number
    var _fetching = false;
    var _why = '';        // why there is (or isn't) a next episode

    function playlist() {
        if (_meta && _meta.playlist && _meta.playlist.length) return _meta.playlist;
        return _resolved;
    }
    function index() {
        if (_meta && _meta.playlist && _meta.playlist.length) {
            return (typeof _meta.playlist_index === 'number') ? _meta.playlist_index : -1;
        }
        return _resolvedIndex;
    }

    /* Build the same slim entries vod/detail.js builds, from a raw episode
       list, so both paths produce identical playlists. */
    function slimEpisodes(list) {
        var out = [];
        for (var i = 0; i < list.length; i++) {
            var ep = list[i];
            var num = ep.episode_num != null ? ep.episode_num : '';
            out.push({
                id:    ep.id,
                ext:   ep.container_extension || (ep.info && ep.info.container_extension) || 'mp4',
                num:   num,
                title: ep.title || ('Episode ' + num),
                subs:  (typeof Subs !== 'undefined') ? Subs.fromEpisode(ep, _cfg()) : { files: [], embedded: [], unknown: 0 }
            });
        }
        return out;
    }

    function _cfg() {
        try { return Config.resolve(); } catch (e) { return null; }
    }

    /* Fetch the season this episode belongs to. Silent and best-effort: this is
       an enhancement to a player that is already playing, so a failure must
       leave everything exactly as it was. */
    /* Every way the lookup can END has to reach the caller, not just the one
       that succeeds. player/subtitles.js holds off on its own lookup while this
       one is in flight, so a failure that returned quietly used to leave it
       waiting for a signal that never came — an episode whose season lookup
       failed got no subtitles AND no fallback, permanently. */
    function settle() {
        _fetching = false;
        if (typeof _onReady === 'function') _onReady();
    }

    /* An episode opened from outside (Luma sends only the ids) arrives without its
       series name, cover or episode number. The season lookup already has all three:
       fill what is missing or generic from it, and leave values that came with the
       metadata alone. Notifies the player so the title on screen follows. */
    function enrichMeta(data, raw) {
        if (!_meta || !raw) return;
        var info = (data && data.info) || {};
        var seriesName = String(info.name || _meta.series_name || '').trim();
        var epNum = raw.episode_num != null ? Number(raw.episode_num) : 0;
        var epTitle = String(raw.title || (epNum > 0 ? 'Episódio ' + epNum : '')).trim();
        var changed = false;

        if (seriesName && _meta.series_name !== seriesName) { _meta.series_name = seriesName; changed = true; }
        var cover = info.cover || info.movie_image || (raw.info && raw.info.movie_image) || '';
        if (!_meta.icon && cover) { _meta.icon = String(cover); changed = true; }
        if (epNum > 0 && Number(_meta.episode) !== epNum) { _meta.episode = epNum; changed = true; }
        var name = seriesName && epTitle ? seriesName + ' · ' + epTitle : (epTitle || seriesName);
        if (name && _meta.name !== name) { _meta.name = name; changed = true; }
        /* External ids for the skip-times lookup. Only filled when the play came without them. */
        var tmdb = String(info.tmdb_id || info.tmdb || '').replace(/\D/g, '');
        if (!_meta.tmdb_id && tmdb) { _meta.tmdb_id = tmdb; changed = true; }
        var imdb = String(info.imdb_id || info.imdb || '').trim();
        if (!_meta.imdb_id && /^tt\d+$/i.test(imdb)) { _meta.imdb_id = imdb; changed = true; }

        if (changed && typeof _onMeta === 'function') _onMeta(_meta);
    }

    function resolveSeason() {
        if (_fetching) return;
        if (playlist()) { _why = 'season came with the metadata'; return; }

        if (!_meta) {
            _why = _metaNote || 'no play metadata was stored for this play';
            return;
        }
        if (_meta.type !== 'episode') { _why = 'not an episode (type=' + (_meta.type || '?') + ')'; return; }
        if (!_meta.series_id) { _why = 'metadata has no series_id, so the season cannot be looked up'; return; }
        if (typeof Net === 'undefined' || typeof Config === 'undefined') { _why = 'core modules missing'; return; }

        var cfg = _cfg();
        if (!cfg) { _why = 'no profile configured'; return; }
        if (cfg.type === 'm3u') { _why = 'M3U source has no series API'; return; }
        if (!cfg.server_url) { _why = 'profile has no server url'; return; }

        _fetching = true;
        _why = 'looking up season ' + _meta.season + ' of series ' + _meta.series_id;

        Net.json(Config.apiUrl(cfg, 'action=get_series_info&series_id=' +
                 encodeURIComponent(_meta.series_id)), { timeout: 12000 })
            .then(function (data) {
                var eps = (data && data.episodes) || {};
                var season = String(_meta.season);
                var list = eps[season] || eps[Number(season)] || null;

                /* Panels disagree about the season key's type, and some report a
                   different season than the one the episode is actually in — so
                   fall back to finding the episode by id. */
                if (!list) {
                    for (var k in eps) {
                        if (!Object.prototype.hasOwnProperty.call(eps, k)) continue;
                        for (var i = 0; i < eps[k].length; i++) {
                            if (String(eps[k][i].id) === String(_meta.id)) { list = eps[k]; break; }
                        }
                        if (list) break;
                    }
                }
                if (!list) {
                    var names = [];
                    for (var kk in eps) if (Object.prototype.hasOwnProperty.call(eps, kk)) names.push(kk);
                    _why = 'panel returned seasons [' + names.join(',') + '] — episode ' +
                           _meta.id + ' is in none of them';
                    settle();
                    return;
                }

                var pl = slimEpisodes(list.slice().sort(function (a,b) { return Number(a.episode_num) - Number(b.episode_num); }));
                var idx = -1;
                for (var j = 0; j < pl.length; j++) {
                    if (String(pl[j].id) === String(_meta.id)) { idx = j; break; }
                }
                if (idx < 0) {
                    _why = 'season has ' + pl.length + ' episodes but none with id ' + _meta.id;
                    settle();
                    return;
                }

                _resolved = pl;
                _resolvedIndex = idx;
                for (var r = 0; r < list.length; r++) {
                    if (String(list[r].id) === String(_meta.id)) { enrichMeta(data, list[r]); break; }
                }
                _why = 'season fetched: ' + pl.length + ' episodes, this is #' + (idx + 1);
                settle();
            })
            ['catch'](function (err) {
                _why = 'season lookup failed: ' + ((err && err.message) || 'network error');
                settle();
            });
    }

    function nextEntry() {
        var pl = playlist(), i = index();
        if (!pl || i < 0 || i + 1 >= pl.length) return null;
        return pl[i + 1];
    }

    function hasNext() { return !!nextEntry(); }

    /* The subtitle result for the episode currently playing, when the season was
       resolved here. get_series_info carries each episode's subtitle payload, so
       looking up the season for Next episode also answers "what subtitles does
       this episode have" — player/subtitles.js reuses it rather than making the
       same request twice. Null when there is no resolved season. */
    function currentSubs() {
        var pl = playlist(), i = index();
        if (!pl || i < 0 || !pl[i]) return null;
        return pl[i].subs || null;
    }

    function nextLabel() {
        var e = nextEntry();
        if (!e) return '';
        return e.num !== '' && e.num != null ? 'Episode ' + e.num : (e.title || 'Next episode');
    }

    function hasPrevious() {
        var pl = playlist(), i = index();
        return !!(pl && i > 0 && pl[i] && pl[i - 1]);
    }
    function playPrevious() {
        if (!hasPrevious() || typeof _onPlay !== 'function') return false;
        _onPlay(playlist(), index() - 1, _meta);
        return true;
    }
    function nextInfo() {
        var e = nextEntry();
        return e ? { id: e.id, season: _meta.season, episode: e.num } : null;
    }

    function playNext() {
        var pl = playlist(), i = index();
        if (!pl || i < 0 || i + 1 >= pl.length) return false;
        if (typeof _onPlay === 'function') { _onPlay(pl, i + 1, _meta); return true; }
        return false;
    }

    function init(opts) {
        _meta    = opts.meta || null;
        _metaNote = opts.metaNote || '';
        _video   = opts.video || null;
        _onPlay  = opts.onPlay || null;
        _onReady = opts.onReady || null;
        _onMeta  = opts.onMeta || null;
        _resolved = null;
        _resolvedIndex = -1;
        _fetching = false;
        _why = '';
        /* Only reaches the network when the metadata didn't already carry the
           season, so the normal path costs nothing. */
        resolveSeason();
    }

    /* True while the season is still being fetched — the UI uses this to avoid
       declaring "no next episode" before the answer is in. */
    function resolving() { return _fetching; }

    /* The full picture, for the GREEN diagnostics overlay. "No next episode" is
       true for a dozen different reasons and useless on its own; this reports
       the facts the answer actually depends on. */
    function describe() {
        var pl = playlist(), i = index();
        var facts = 'meta=' + (_meta ? 'yes' : 'NO') +
                    ' type=' + ((_meta && _meta.type) || '-') +
                    ' sid=' + ((_meta && _meta.series_id) || '-') +
                    ' season=' + ((_meta && _meta.season) || '-') +
                    ' eps=' + (pl ? pl.length : 0) +
                    ' idx=' + i;
        var verdict = hasNext() ? ('next=' + nextLabel())
                    : _fetching ? 'looking up season...'
                    : 'no next episode';
        return verdict + '  |  ' + facts + (_why ? '  |  ' + _why : '');
    }

    return {
        AUTONEXT_SEC: AUTONEXT_SEC,
        init: init, resolving: resolving, describe: describe,
        hasPrevious: hasPrevious, playPrevious: playPrevious, nextInfo: nextInfo,
        hasNext: hasNext, nextEntry: nextEntry, currentSubs: currentSubs, nextLabel: nextLabel, playNext: playNext
    };
}());
