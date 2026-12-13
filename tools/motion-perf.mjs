// Frame-time check for the UI motion (docs/MIKROANIMACJE-PLAN.md, G4). Not part of the app or the build.
//   node tools/motion-perf.mjs <url> <folder-with-copies-of-photos> [path-to-msedge-or-chrome]
// It drives the running Restcull with headless Edge/Chrome over the DevTools protocol and records requestAnimationFrame
// intervals while it (1) holds an arrow key (scrolling the grid), (2) rates photos in a quick series, (3) opens and closes
// the large view. It RATES PHOTOS (writes XMP files): give it a folder of COPIES, never your originals.
// Result per scenario: frames, median and 95th percentile frame time, and frames longer than 50 ms ("long frames").
import { spawn } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [url, folder, browser = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'] = process.argv.slice(2);
if (!url || !folder) { console.error('usage: node tools/motion-perf.mjs <url> <folder-of-copies> [browser]'); process.exit(2); }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const proc = spawn(browser, ['--headless=new', '--remote-debugging-port=9334', `--user-data-dir=${mkdtempSync(join(tmpdir(), 'rc-perf-'))}`,
  '--window-size=1280,800', '--no-first-run', '--disable-gpu', 'about:blank'], { stdio: 'ignore' });
let targets;
for (let i = 0; i < 40; i++) { try { targets = await (await fetch('http://127.0.0.1:9334/json')).json(); if (targets.length) break; } catch {} await sleep(250); }
const ws = new WebSocket(targets.find((t) => t.type === 'page').webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const pend = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pend.has(d.id)) { pend.get(d.id)(d); pend.delete(d.id); } };
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const ev = async (expression) => (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })).result.result?.value;
const key = async (k, code, vk) => { for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: k, code, windowsVirtualKeyCode: vk, text: type === 'keyDown' && k.length === 1 ? k : undefined }); };
await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
await send('Page.navigate', { url }); await sleep(1500);
await ev(`fetch('/api/dirs',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({path:${JSON.stringify(folder)}})}).then(r=>r.status)`);
await send('Page.navigate', { url }); await sleep(2500); await key('Escape', 'Escape', 27); await sleep(500);
for (let i = 0; i < 60 && !(await ev(`document.querySelectorAll('figure[data-id]').length`)); i++) await sleep(500);
await ev(`document.querySelector('figure[data-id]').click()`); await sleep(300);
const rec = (name) => ev(`window.__f=[]; (function(){let last=performance.now(); window.__run=true; (function f(n){ if(!window.__run) return; window.__f.push(n-last); last=n; requestAnimationFrame(f)})(last); })(); 1`);
const stat = async (name) => {
  const d = await ev(`window.__run=false; window.__f.slice(1)`);
  d.sort((a, b) => a - b);
  const q = (p) => d[Math.min(d.length - 1, Math.floor(p * d.length))] ?? 0;
  console.log(`${name.padEnd(26)} frames ${String(d.length).padStart(4)}  median ${q(0.5).toFixed(1)} ms  p95 ${q(0.95).toFixed(1)} ms  max ${(d.at(-1) ?? 0).toFixed(1)} ms  long(>50ms) ${d.filter((x) => x > 50).length}`);
};
await rec(); for (let i = 0; i < 40; i++) { await key('ArrowDown', 'ArrowDown', 40); await sleep(30); } await sleep(300); await stat('hold arrow (scroll)');
await rec(); for (let i = 0; i < 20; i++) { await key(String(1 + (i % 5)), 'Digit' + (1 + (i % 5)), 49 + (i % 5)); await key('ArrowRight', 'ArrowRight', 39); await sleep(60); } await sleep(300); await stat('quick rating series');
await rec(); await key('Enter', 'Enter', 13); await sleep(700); await key('Escape', 'Escape', 27); await sleep(700); await stat('open + close large view');
ws.close(); proc.kill(); process.exit(0);
