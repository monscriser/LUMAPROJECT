// Servidor Xtream/MonsServer simulado. Só dados sintéticos.
// uso: node tools/mock-server.mjs [porta] ; opções por ambiente:
//   FILMES=8000 SERIES=3000 CANAIS=1500 CATS=40 ATRASO_IMG=0 ART=<pasta com png> FALHA=<action,action>
import http from 'node:http'
import zlib from 'node:zlib'
import fs from 'node:fs'
import path from 'node:path'
const E = process.env, port = +(process.argv[2] || 8099)
const N = { f: +(E.FILMES || 8000), s: +(E.SERIES || 3000), c: +(E.CANAIS || 1500), k: +(E.CATS || 40) }
const fail = new Set((E.FALHA || '').split(',').filter(Boolean))
const lag = +(E.ATRASO_IMG || 0)
const words = 'Órbita Maré Coração Última Rainha Brasa Loki Leão Coral Estação Azul Profundo Vento Norte Flores Noite Clara Pedra Lua Sertão Ilha Fogo Jardim Trem Longo Rio Seco'.split(' ')
const name = i => { const w = []; let x = (i * 2654435761) >>> 0; for (let k = 0; k < 2 + (i % 3); k++) { w.push(words[x % words.length]); x = Math.floor(x / 31) } let n = w.join(' ') + ' ' + i; if (i % 97 === 5) n += ' e a extraordinária viagem de quem nunca soube parar de escrever títulos absolutamente compridos'; if (i % 11 === 3) n += [' [L]', ' (L)', ' LEG', ' Legendado'][i % 4]; return n }
const crcT = Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0 })
const crc = b => { let c = ~0; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return ~c >>> 0 }
const chunk = (t, d) => { const o = Buffer.alloc(12 + d.length); o.writeUInt32BE(d.length); o.write(t, 4); d.copy(o, 8); o.writeUInt32BE(crc(o.subarray(4, 8 + d.length)), 8 + d.length); return o }
function png(seed, w, h) {
  const raw = Buffer.alloc((w * 3 + 1) * h), r = seed * 73 % 200, g = seed * 151 % 160, b = seed * 211 % 220
  for (let y = 0, p = 0; y < h; y++) { raw[p++] = 0; for (let x = 0; x < w; x++) { const d = Math.hypot(x - w * .7, y - h * .4) / h, k = Math.max(.1, 1 - d); raw[p++] = 20 + r * k; raw[p++] = 20 + g * k * (y / h + .3) / 1.3; raw[p++] = 30 + b * k } }
  const ih = Buffer.alloc(13); ih.writeUInt32BE(w); ih.writeUInt32BE(h, 4); ih[8] = 8; ih[9] = 2
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ih), chunk('IDAT', zlib.deflateSync(raw, { level: 3 })), chunk('IEND', Buffer.alloc(0))])
}
const art = E.ART ? fs.readdirSync(E.ART).filter(f => f.endsWith('.png')).map(f => fs.readFileSync(path.join(E.ART, f))) : Array.from({ length: 12 }, (_, i) => png(i + 1, 640, 360))
const base = r => 'http://' + r.headers.host
const cats = p => Array.from({ length: N.k }, (_, i) => ({ category_id: String(i + 1), category_name: `${p} ${i + 1}`, parent_id: 0 }))
const img = (r, i) => i % 13 === 7 ? base(r) + '/quebrada/' + i : `${base(r)}/image/${i}.png`
const film = (r, i) => ({ num: i, stream_id: i, name: name(i), stream_icon: img(r, i), rating: String(i % 10), category_id: String(i % N.k + 1), container_extension: 'mp4', added: String(1700000000 + i) })
const serie = (r, i) => ({ num: i, series_id: i, name: i === 77 ? 'Mar Aberto' : name(i + 500000), cover: img(r, i), backdrop_path: [`${base(r)}/image/${i + 3}.png`], plot: 'Uma ilha misteriosa muda a rota da tripulação.', genre: 'Aventura', category_id: String(i % N.k + 1), last_modified: String(1700000000 + i) })
const chan = (r, i) => ({ num: i, stream_id: i, name: 'Canal ' + i, stream_icon: img(r, i), epg_channel_id: 'c' + i, category_id: String(i % N.k + 1), tv_archive: i % 3 ? 0 : 1, tv_archive_duration: 7 })
const list = (n, f, r, cat) => { const o = []; for (let i = 1; i <= n; i++) if (!cat || i % N.k + 1 === +cat) o.push(f(r, i)); return o }
export const sync = { events: [], pushes: 0 }
const b64 = s => Buffer.from(s).toString('base64')
const pad = n => String(n).padStart(2, '0')
const stamp = d => `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:00`
function epg(id, past) { const now = Math.floor(Date.now() / 1.8e6) * 1800, o = []; for (let i = past ? -48 : 0; i < (past ? 24 : 6); i++) { const s = now + i * 1800; o.push({ id: `${id}-${i}`, title: b64(`Programa ${((i % 9) + 9) % 9} do canal ${id}`), description: b64('Descrição sintética.'), start: stamp(new Date(s * 1e3)), end: stamp(new Date((s + 1800) * 1e3)), start_timestamp: String(s), stop_timestamp: String(s + 1800), has_archive: i < 0 && id % 3 === 0 ? 1 : 0, now_playing: i === 0 ? 1 : 0 }) } return { epg_listings: o } }
const server = http.createServer((q, r) => {
  const u = new URL(q.url, 'http://x'), a = u.searchParams.get('action')
  const json = (b, c = 200) => { r.writeHead(c, { 'content-type': 'application/json', 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' }); r.end(JSON.stringify(b)) }
  if (q.method === 'OPTIONS') return json({})
  if (u.pathname.startsWith('/image/')) return setTimeout(() => { r.writeHead(200, { 'content-type': 'image/png', 'access-control-allow-origin': '*', 'cache-control': 'max-age=86400' }); r.end(art[parseInt(u.pathname.slice(7)) % art.length]) }, lag)
  if (u.pathname === '/v1/sync/push') { let s = ''; q.on('data', d => s += d).on('end', () => { sync.pushes++; try { sync.events.push(...(JSON.parse(s).events || [])) } catch { } json({ ok: true, accepted: 1 }) }); return }
  if (u.pathname === '/v1/sync/pull') return json({ progress: [], lists: [], server_revision: sync.events.length, has_more: false })
  if (u.pathname === '/lista.m3u') { r.writeHead(200); return r.end('#EXTM3U url-tvg=""\n' + list(200, chan, q).map(c => `#EXTINF:-1 tvg-id="${c.epg_channel_id}" tvg-logo="${c.stream_icon}" group-title="Grupo ${c.category_id}",${c.name}\n${base(q)}/live/${c.stream_id}.m3u8`).join('\n')) }
  // MIDIA=<pasta>: ep.mp4 para filmes e episódios, live.ts para canais (em laço, no ritmo real).
  if (E.MIDIA && /^\/(movie|series)\//.test(u.pathname) && u.pathname.endsWith('.mp4')) {
    const f = path.join(E.MIDIA, 'ep.mp4'), n = fs.statSync(f).size, m = /bytes=(\d*)-(\d*)/.exec(q.headers.range || ''), a = m ? +m[1] : 0, b = m && m[2] ? +m[2] : n - 1
    r.writeHead(m ? 206 : 200, { 'content-type': 'video/mp4', 'accept-ranges': 'bytes', 'content-length': b - a + 1, ...(m && { 'content-range': `bytes ${a}-${b}/${n}` }) })
    return q.method === 'HEAD' ? r.end() : fs.createReadStream(f, { start: a, end: b }).pipe(r)
  }
  if (E.MIDIA && /\/l\.srt$/.test(u.pathname)) { r.writeHead(200); return r.end(fs.readFileSync(path.join(E.MIDIA, 'l.srt'))) }
  if (E.MIDIA && /^\/live\/.*\.(ts|m3u8)$/.test(u.pathname)) {
    if (u.pathname.endsWith('.m3u8')) { r.writeHead(404); return r.end() }
    const d = fs.readFileSync(path.join(E.MIDIA, 'live.ts')); let p = 0
    r.writeHead(200, { 'content-type': 'video/mp2t' })
    const k = Math.floor(d.length / 90 / 4 / 188) * 188, t = setInterval(() => { r.write(d.subarray(p, p + k)); p += k; if (p >= d.length) p = 0 }, 240)
    r.write(d.subarray(0, p = k * 20)); q.on('close', () => clearInterval(t)); return
  }
  if (E.MIDIA && u.pathname === '/video.html') { r.writeHead(200, { 'content-type': 'text/html' }); return r.end('<body style="margin:0;background:#000"><video muted autoplay src="/movie/u/s/5.mp4" style="width:100vw;height:100vh"></video>') }
  if (u.pathname !== '/player_api.php') { r.writeHead(404); return r.end() }
  if (fail.has(a)) { r.writeHead(503); return r.end() }
  const cat = u.searchParams.get('category_id'), id = +(u.searchParams.get('series_id') || u.searchParams.get('vod_id') || u.searchParams.get('stream_id') || 0)
  if (!a) return json({ user_info: { auth: 1, status: 'Active', exp_date: '1999999999', max_connections: '4', active_cons: '0' }, server_info: { timezone: 'UTC', time_now: stamp(new Date()), timestamp_now: Math.floor(Date.now() / 1e3) } })
  if (a === 'get_live_categories') return json(cats('Canais'))
  if (a === 'get_vod_categories') return json(cats('Categoria'))
  if (a === 'get_series_categories') return json(cats('Gênero'))
  if (a === 'get_live_streams') return json(list(N.c, chan, q, cat))
  if (a === 'get_vod_streams') return json(list(N.f, film, q, cat))
  if (a === 'get_series') return json(list(N.s, serie, q, cat))
  if (a === 'get_vod_info') return json({ info: { name: name(id), plot: 'Sinopse sintética.', backdrop_path: [`${base(q)}/image/${id + 3}.png`], genre: 'Drama', duration_secs: 5400, releasedate: '2024-02-01' }, movie_data: film(q, id) })
  if (a === 'get_series_info') { const eps = {}; for (const n of [1, 10, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13]) eps[n] = [2, 1, 3, 10, 4, 5, 6, 7, 8, 9, 11, 12].map(j => ({ id: String(id * 10000 + n * 100 + j), episode_num: j, title: 'Alto-mar ' + j, season: n, container_extension: 'mp4', info: { movie_image: `${base(q)}/image/${j}.png`, duration_secs: 1430 }, ...(E.MIDIA && { subtitles: [{ url: base(q) + '/l.srt', language: 'por', title: 'Português' }] }) })); return json({ info: { ...serie(q, id) }, episodes: eps }) }
  if (a === 'get_short_epg') return json(epg(id, false))
  if (a === 'get_simple_data_table') return json(epg(id, true))
  json([])
})
server.listen(port, '127.0.0.1', () => console.log('simulado em ' + port))
