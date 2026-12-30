// Mede a versão web 1.0.36 com o mesmo catálogo simulado usado pelo bench do Rust.
// uso: APP=<pasta lg-iptv> CPU=1|4|6 node tools/bench-web.cjs
const { chromium } = require(process.env.PW || 'playwright'), path = require('path')
const B = process.env.MOCK || 'http://127.0.0.1:8099', cpu = +(process.env.CPU || 1)
const q = (a, p) => { a = [...a].sort((x, y) => x - y); return +a[Math.min(a.length - 1, Math.floor(a.length * p))].toFixed(1) }
;(async () => {
  const b = await chromium.launch({ headless: true, args: ['--allow-file-access-from-files', '--enable-precise-memory-info', '--disable-web-security'] })
  const ctx = await b.newContext({ viewport: { width: 1920, height: 1080 } }), p = await ctx.newPage()
  const url = 'file://' + path.resolve(process.env.APP, 'index.html')
  await p.route('**/*', r => { const u = r.request().url(); return u.startsWith('file:') || u.startsWith(B) ? r.continue() : r.abort() })
  await p.addInitScript(() => {
    window.__l = []; window.__fr = []; let last = 0
    addEventListener('keydown', () => { const t = performance.now(); requestAnimationFrame(() => { const c = new MessageChannel(); c.port1.onmessage = () => __l.push(performance.now() - t); c.port2.postMessage(0) }) }, true)
    const f = t => { if (last) __fr.push(t - last); last = t; requestAnimationFrame(f) }; requestAnimationFrame(f)
  })
  const cdp = await ctx.newCDPSession(p); await cdp.send('Emulation.setCPUThrottlingRate', { rate: cpu })
  await p.goto(url)
  await p.evaluate(B => { localStorage.clear(); localStorage.iptv_profiles = JSON.stringify([{ id: 'a', type: 'xtream', server_url: B, server_urls: [B], username: 'teste', password: 'teste' }]); localStorage.iptv_active_profile = '"a"'; const v = {}; for (let i = 1; i < 18; i++) v['m:' + i] = { key: 'm:' + i, type: 'movie', id: i, name: 'Filme ' + i, icon: B + '/image/' + i + '.png', pos: 500, dur: 5400, ext: 'mp4', ts: Date.now() - i }; localStorage.vod_progress = JSON.stringify(v) }, B)
  const out = { cpu }
  for (const run of ['frio', 'quente']) { const t = Date.now(); await p.goto(url); await p.waitForSelector('.focus', { timeout: 60000 }); out['foco_' + run + '_ms'] = Date.now() - t }
  const walk = async (label, seq, gap = 60) => { await p.evaluate(() => { __l.length = 0; __fr.length = 0 }); for (const k of seq) { await p.keyboard.press(k); await p.waitForTimeout(gap) } await p.waitForTimeout(500); const r = await p.evaluate(() => ({ l: __l, f: __fr })); out[label] = { p50: q(r.l, .5), p95: q(r.l, .95), max: q(r.l, 1), quadros_lentos: r.f.filter(x => x > 34).length, quadros: r.f.length } }
  const R = 'ArrowRight', L = 'ArrowLeft', D = 'ArrowDown', U = 'ArrowUp', rep = (k, n) => Array(n).fill(k)
  await p.keyboard.press(D); await walk('inicio_trilho', [...rep(R, 15), ...rep(L, 15), ...rep(R, 15)])
  await p.evaluate(() => sessionStorage.clear()); await p.goto(url); await p.waitForSelector('.focus')
  for (const k of [U, R, R, 'Enter']) await p.keyboard.press(k)
  await p.waitForSelector('.grid .tile', { timeout: 60000 }); await p.keyboard.press(D); await walk('filmes_grade', [...rep(D, 25), ...rep(R, 3), ...rep(U, 20)])
  await p.evaluate(() => sessionStorage.clear()); await p.goto(url); await p.waitForSelector('.focus')
  for (const k of [U, R, R, R, R, R, 'Enter']) await p.keyboard.press(k)
  await p.waitForSelector('.search'); const t = Date.now(); await p.keyboard.press(R); await p.keyboard.press('Enter')
  await p.waitForFunction(() => document.querySelectorAll('.grid .tile').length > 3 && !document.querySelector('.weekly'), null, { timeout: 60000 }).catch(() => { }); out.busca_ms = Date.now() - t
  const m = await cdp.send('Performance.enable').then(() => cdp.send('Performance.getMetrics')); out.heap_js_mb = +(m.metrics.find(x => x.name === 'JSHeapUsedSize').value / 1048576).toFixed(1)
  try { const { execSync } = require('child_process'); out.rss_processos_mb = +(execSync("ps -eo rss,args | grep -i '[c]hrome-headless\\|[h]eadless_shell' | awk '{s+=$1} END {print s/1024}'").toString()).trim() } catch { }
  console.log(JSON.stringify(out, null, 1)); await b.close()
})().catch(e => { console.error(e); process.exit(1) })
