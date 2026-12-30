// Monta o IPK. uso: node tools/package.mjs <binário ARM> <SDL_WEBOS> <ares-package.js> [id] [versão] [título]
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
const root = path.resolve(import.meta.dirname, '..')
const [bin, sdl, ares, id = 'com.monscriser.lgiptv.rust', version = '0.1.0', title = 'LGIPTV Rust (teste)'] = process.argv.slice(2)
const elf = f => { const b = fs.readFileSync(f); if (b.subarray(0, 4).toString('hex') !== '7f454c46' || b[4] !== 1 || b.readUInt16LE(18) !== 40 || b.readUInt32LE(36) & 0x400) throw new Error('não é ARM soft-float: ' + f); return b }
const stage = fs.mkdtempSync(path.join(os.tmpdir(), 'lgiptv-pacote-')), out = path.join(root, 'dist')
fs.mkdirSync(path.join(stage, 'lib')); fs.mkdirSync(out, { recursive: true })
fs.writeFileSync(path.join(stage, 'lgiptv'), elf(bin), { mode: 0o755 })
fs.writeFileSync(path.join(stage, 'lib/libSDL2-2.0.so.0'), elf(path.join(sdl, 'lib/libSDL2-2.0.so.0')), { mode: 0o755 })
for (const f of ['icon.png', 'icon_large.png']) fs.copyFileSync(path.join(root, 'assets', f), path.join(stage, f))
fs.cpSync(path.join(root, 'licencas'), path.join(stage, 'licencas'), { recursive: true })
fs.writeFileSync(path.join(stage, 'appinfo.json'), JSON.stringify({ id, version, vendor: 'Monscriser', type: 'native', main: 'lgiptv', title, icon: 'icon.png', largeIcon: 'icon_large.png', iconColor: '#0b0f18', bgColor: '#080b12', resolution: '1920x1080', handlesRelaunch: true, nativeLifeCycleInterfaceVersion: 2, noSplashOnLaunch: true, spinnerOnLaunch: false, requiredPermissions: ['com.webos.media', 'applications', 'applications.launcher'] }, null, 2))
const r = spawnSync(process.execPath, [fs.realpathSync(ares), '--no-minify', '--outdir', out, stage], { stdio: 'inherit', env: { ...process.env, HOME: stage + '-cli', APPDATA: stage + '-cli' }, timeout: 60000 })
fs.rmSync(stage, { recursive: true, force: true }); fs.rmSync(stage + '-cli', { recursive: true, force: true })
if (r.status) process.exit(r.status)
const f = `${id}_${version}_arm.ipk`, b = fs.readFileSync(path.join(out, f))
console.log(f, (b.length / 1048576).toFixed(1) + ' MB', createHash('sha256').update(b).digest('hex'))
