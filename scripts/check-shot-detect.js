const fs = require('node:fs');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const src = fs.readFileSync(__dirname + '/../frontend/screenshot.js', 'utf8');
const calls = [];
let timer, resolve, now = 0;
const ctx = {
  detectMode: 'window', scale: 1, offX: 0, offY: 0, performance: { now: () => now },
  dragging: false, moving: false, resizing: false, cur: null, tool: null, longMode: false,
  detectPending: null, detectRect: null, detectKind: '', detectNotice: '',
  setTimeout(fn, ms) { timer = () => { now += ms; fn(); }; return 1; },
  clearTimeout() { timer = null; },
  invoke(_, p) { calls.push(p.x); return new Promise(r => { resolve = r; }); },
  requestDraw() {}, refreshHint() {}
};
vm.runInNewContext(src.slice(src.indexOf('var detectInFlight'), src.indexOf('var detectPending')) +
  src.slice(src.indexOf('function queryDetect'), src.indexOf('function recordPerf')), ctx);
async function reply(x) {
  resolve({kind: 'window', x, y: 0, w: 10, h: 10});
  await new Promise(setImmediate);
}
(async () => {
  const move = x => ctx.queryDetect({x, y: 1});
  move(1); move(2); move(3);
  assert.deepEqual(calls, [1]);
  await reply(1);
  move(4);
  timer();
  assert.equal(now, 80);
  assert.deepEqual(calls, [1, 4]);
  await reply(4);
  assert.equal(ctx.detectRect.x, 4);
  now = 200;
  move(5); move(6);
  ctx.cancelDetect();
  await reply(5);
  assert.equal(ctx.detectRect.x, 4);
  assert.deepEqual(calls, [1, 4, 5]);
  console.log('shot detect trailing hover and cancellation OK');
})().catch(e => { console.error(e); process.exitCode = 1; });
