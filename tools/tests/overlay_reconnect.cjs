// Run with Node 22 on Windows after building. One page, two isolated
// HallJoy hosts on the same loopback port. No devices, profiles or OBS.
'use strict';
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { readFileSync } = require('node:fs');
const { createServer } = require('node:net');
const { resolve } = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const vm = require('node:vm');

const exe = resolve(process.argv[2] || resolve(__dirname, '../../build/obj/ReleaseCandidate/x64/HallJoy.exe'));
const page = readFileSync(resolve(__dirname, '../../src/HallJoyApp/catalog/input_overlay.html'), 'utf8');

async function main() {
  const reservation = createServer().listen(0, '127.0.0.1');
  await once(reservation, 'listening');
  const port = reservation.address().port;
  await new Promise(resolve => reservation.close(resolve));
  let host, exit, frame, cookie = '', streams = 0, renewed = 0, raw, painted;
  function launch() {
    host = spawn(exe, ['--halljoy-test-rust-overlay-server', String(port)],
      {windowsHide:true, stdio:['pipe', 'ignore', 'inherit']});
    exit = once(host, 'exit');
    exit.catch(()=>{});
  }
  async function stop() {
    if (!host || !host.pid) return;
    host.stdin.end();
    const timeout = setTimeout(() => host.kill(), 6000);
    const [code] = await exit;
    clearTimeout(timeout);
    host = null;
    assert.equal(code, 0);
  }
  async function waitFor(test, label) {
    const until = performance.now() + 6000;
    while (!await test()) {
      if (host && !host.pid) await exit;
      if (host && host.exitCode !== null) throw new Error('test server exited ' + host.exitCode);
      if (performance.now() > until) throw new Error('timed out waiting for ' + label);
      await delay(8);
      const draw = frame; frame = undefined; draw?.();
    }
  }
  async function request(url, options = {}) {
    const response = await fetch('http://127.0.0.1:' + port + url,
      {...options, redirect:'error', headers: cookie ? {Cookie:cookie} : {}});
    if (url === '/' && response.ok) {
      const current = response.headers.get('set-cookie').split(';')[0];
      if (cookie && cookie !== current) renewed++;
      cookie = current;
    }
    if (url.startsWith('/stream?') && response.ok) {
      assert(url.endsWith('&delta=1'));
      assert.equal(response.headers.get('X-HallJoy-Delta'), '1');
      streams++;
    }
    return response;
  }
  const ctx = {setTransform(){},save(){},restore(){},translate(){},scale(){},
    beginPath(){},rect(){},clip(){},clearRect(){}};
  const sandbox = {
    document:{getElementById:()=>({getContext:()=>ctx, style:{}})},
    window:{devicePixelRatio:1}, innerWidth:1280, innerHeight:720,
    location:{search:''}, URLSearchParams, ReadableStream, AbortController, performance,
    addEventListener(){}, requestAnimationFrame(fn){frame=fn;}, setTimeout, clearTimeout,
    fetch:request,
    observe(k,value){if(k.hid===44){raw=k.raw;painted=value;}}
  };
  try {
    launch();
    await waitFor(async () => {
      let r;
      try { r = await request('/', {signal:AbortSignal.timeout(1000)}); }
      catch { return false; }
      assert.equal(await r.text(), page, 'embedded page differs from the checked source');
      return true;
    }, 'initial page');
    vm.runInNewContext(page.split('<script>')[1].split('</script>')[0] +
      '\ndrawKey=observe;drawBloomAura=()=>{};', sandbox);
    await waitFor(() => streams === 1 && raw === 0, 'initial stream');
    host.stdin.write('1');
    await waitFor(() => raw === 1000 && painted > 0, 'first press');
    await stop();
    await waitFor(() => raw === 0 && painted === 0, 'release while host offline');
    launch();
    await waitFor(() => renewed === 1 && streams === 2, 'new session and stream without page reload');
    host.stdin.write('1');
    await waitFor(() => raw === 1000 && painted > 0, 'press after restart');
    host.stdin.write('0');
    await waitFor(() => raw === 0 && painted === 0, 'release after restart');
    console.log('OVERLAY_RECONNECT=PASS streams=' + streams + ' session_renewals=' + renewed);
  } finally { await stop(); }
}
main().then(()=>process.exit(0), e=>{console.error(e);process.exit(1);});
