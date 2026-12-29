/* vod/cards.js — the poster card, and the "see all" tile that ends a truncated
 * rail.
 *
 * Images load lazily through an IntersectionObserver and are UNobserved once
 * loaded; a rail that scrolls out of view has its cards destroyed entirely
 * (see rails.js), so a library of 20 000 posters never becomes 20 000 decoded
 * images in memory.
 */
'use strict';

/* ── Lazy image loader ───────────────────────────────────────────── */
var imgObserver = ('IntersectionObserver' in window)
    ? new IntersectionObserver(function (entries) {
        entries.forEach(function (en) {
            if (en.isIntersecting) {
                var img = en.target;
                if (img.dataset.src) { img.src = img.dataset.src; img.removeAttribute('data-src'); }
                imgObserver.unobserve(img);
            }
        });
    }, { rootMargin: '300px' })
    : null;

function lazyImg(img, src) {
    if (!src) return;
    if (imgObserver) { img.dataset.src = src; imgObserver.observe(img); }
    else { img.src = src; }
}

/* ── Card factory ────────────────────────────────────────────────── */
/* backdrop_path is an ARRAY of URLs on most panels' series entries; used as
   an image source directly it became "url1,url2" and never loaded. */
function posterOf(m) {
    var p = m.stream_icon || m.cover || m.cover_big || m.icon || m.backdrop_path || '';
    if (Array.isArray(p)) p = p[0] || '';
    return String(p);
}
function titleOf(m)  { return m.name || m.title || 'Untitled'; }
function yearOf(m)   { return String(m.year || m.releaseDate || m.releasedate || '').slice(0, 4); }
function ratingOf(m) { return parseFloat(m.rating || m.rating_5based || 0) || 0; }

var coverCacheKey = 'vod_covers_v1_' + Config.scope(cfg);
var coverCache = Store.get(coverCacheKey, {}) || {};
var coverQueue = [], coverJobs = {}, coverBusy = 0;

function pumpCovers() {
    if (coverBusy >= 2 || !coverQueue.length) return;
    var job = coverQueue.shift();
    coverBusy++;
    Net.json(apiUrl(job.query), { timeout: 8000 }).then(function (data) {
        var info = data.info || {};
        return [info.cover, info.cover_big, info.movie_image, info.poster,
                info.stream_icon, (data.movie_data || {}).stream_icon, info.backdrop_path];
    }).then(done, function () { done([]); });
    function done(urls) {
        coverBusy--;
        delete coverJobs[job.key];
        pumpCovers();
        job.resolve(urls);
    }
}

function attachCover(poster, item, kind) {
    var series = kind === 'series' || !!item.series_id;
    var id = series ? item.series_id : (item.stream_id || item.id);
    var key = (series ? 's:' : 'm:') + id;
    var personal = kind === 'progress' || !!item.key;
    var img = document.createElement('img');
    var choices = [], seen = {}, requested = false, searched = false, started = false;
    function add(value) {
        if (Array.isArray(value)) { value.forEach(add); return; }
        var url = String(value || '').trim();
        if (!url || /^(null|undefined|N\/A)$/i.test(url) || seen[url]) return;
        seen[url] = true;
        choices.push(url);
    }
    function next() {
        if (choices.length) {
            var src = choices.shift();
            img.onload = function () {
                poster.classList.remove('no-img');
                if (!personal || !id) return;
                item.icon = src;
                if (coverCache[key] === src) return;
                coverCache[key] = src;
                var keys = Object.keys(coverCache);
                if (keys.length > 100) delete coverCache[keys[0]];
                Store.set(coverCacheKey, coverCache);
            };
            img.onerror = next;
            if (started) img.src = src;
            else lazyImg(img, src);
            started = true;
            return;
        }
        poster.classList.add('no-img');
        poster.setAttribute('data-letter', titleOf(item).charAt(0));
        if (personal && requested && !searched) {
            searched = true;
            var title = String(item.series_name || titleOf(item)).split(' · ')[0].replace(/\s*\(\d{4}\).*$/, '').trim();
            var year = yearOf(item) || (titleOf(item).match(/\((\d{4})\)/) || [])[1];
            function norm(s) {
                return String(s).normalize('NFD').replace(/[\u0300-\u036f]/g, '').trim().toLowerCase();
            }
            Net.json('https://v3-cinemeta.strem.io/catalog/' + (series ? 'series' : 'movie') +
                '/top/search=' + encodeURIComponent(title) + '.json', {timeout: 6500}).then(function (data) {
                var matches = (data.metas || []).filter(function (m) {
                    return norm(m.name) === norm(title) && (!year || String(m.releaseInfo).slice(0, 4) === year);
                });
                if (matches.length > 1) matches = matches.filter(function (m) { return m.releaseInfo && m.poster; });
                if (matches.length === 1) add(matches[0].poster);
                next();
            }, next);
            return;
        }
        if (!personal || !id || requested) {
            if (img.parentNode) img.parentNode.removeChild(img);
            return;
        }
        requested = true;
        if (!coverJobs[key]) {
            coverJobs[key] = new Promise(function (resolve) {
                var action = series ? 'get_series_info&series_id=' : 'get_vod_info&vod_id=';
                coverQueue.push({ key: key, query: 'action=' + action + encodeURIComponent(id), resolve: resolve });
                pumpCovers();
            });
        }
        coverJobs[key].then(function (urls) {
            if (!document.body.contains(poster)) return;
            urls.forEach(add);
            next();
        });
    }
    img.alt = '';
    img.decoding = 'async';
    poster.appendChild(img);
    [item.stream_icon, item.cover, item.cover_big, item.icon, item.movie_image,
     item.poster, id && coverCache[key], item.backdrop_path].forEach(add);
    next();
}
function makeCard(item, kind) {
    var card = document.createElement('div');
    card.className = 'vod-card';
    card.tabIndex = -1;

    var poster = document.createElement('div');
    poster.className = 'vod-card-poster';
    attachCover(poster, item, kind);

    // progress bar for continue-watching cards
    if (kind === 'progress' && item.dur) {
        var pb = document.createElement('div'); pb.className = 'vod-card-progress';
        var pf = document.createElement('div'); pf.className = 'vod-card-progress-fill';
        pf.style.width = Math.max(2, Math.min(100, (item.pos / item.dur) * 100)) + '%';
        pb.appendChild(pf); poster.appendChild(pb);
    }
    card.appendChild(poster);

    var label = document.createElement('div');
    label.className = 'vod-card-label';
    label.textContent = titleOf(item);
    card.appendChild(label);

    card.addEventListener('click', function () {
        if (kind === 'progress') resumePlay(item);
        else openDetail(item);
    });
    return card;
}

/* The tile that ends a truncated rail. Deliberately card-shaped and in the
   card flow rather than a link in the heading: the D-pad is already walking
   right along the row, so the way out of the row should be the next thing
   to the right — not something that needs a different key to reach. */
function makeMoreCard(title, type, catId, total) {
    var card = document.createElement('div');
    card.className = 'vod-card vod-card-more';
    card.tabIndex = -1;

    var poster = document.createElement('div');
    poster.className = 'vod-card-poster vod-more-poster';
    poster.appendChild(Dom.el('div.vod-more-dots', { text: '•••' }));
    poster.appendChild(Dom.el('div.vod-more-count', { text: 'All ' + total }));
    card.appendChild(poster);

    var label = document.createElement('div');
    label.className = 'vod-card-label';
    label.textContent = 'See all';
    card.appendChild(label);

    card.addEventListener('click', function () { openCategory(title, type, catId); });
    return card;
}

