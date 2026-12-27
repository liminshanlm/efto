// Run the real shared-view script against the default Tauri camelCase boundary.
'use strict';
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const path = require('node:path');
const elements = {};
const calls = [];
let render;
function element() {
  return {
    children: [], dataset: {}, classList: { add() {}, remove() {} },
    addEventListener(name, cb) { this[name] = cb; },
    appendChild(child) { this.children.push(child); },
    querySelector() { return this.children.at(-1).children[1]; }
  };
}
const document = Object.assign(element(), {
  getElementById(id) { return elements[id] ||= element(); },
  createElement: element
});
const ipc = {
  transformCallback(cb) { render = payload => cb({ payload }); return 1; },
  invoke(cmd, args) {
    if (!['plugin_view_submit', 'plugin_view_cancel'].includes(cmd)) return Promise.resolve();
    assert.ok(Number.isSafeInteger(args.requestId), 'missing requestId');
    return new Promise((resolve, reject) => calls.push({ cmd, args: JSON.parse(JSON.stringify(args)), resolve, reject }));
  }
};
vm.runInNewContext(fs.readFileSync(path.join(__dirname, '../frontend/plugin-view.js'), 'utf8'),
  { document, window: { __TAURI_INTERNALS__: ipc } });
const key = key => document.keydown({ key, preventDefault() {} });
const tick = () => new Promise(resolve => setImmediate(resolve));
(async () => {
  const spec = { kind: 'list', items: [{ id: 'send-7', title: 'Translate' }] };
  render({ request_id: 41, spec });
  key('Enter');
  elements.pvOk.click();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].cmd, 'plugin_view_submit');
  assert.deepEqual(calls[0].args, { requestId: 41, value: 'send-7' });
  render({ request_id: 42, spec });
  calls[0].resolve();
  await tick();
  key('Escape');
  assert.equal(calls[1].cmd, 'plugin_view_cancel');
  assert.deepEqual(calls[1].args, { requestId: 42 });
  calls[1].reject('retry');
  await tick();
  assert.equal(elements.pvError.textContent, 'retry');
  elements.pvCancel.click();
  assert.deepEqual(calls[2].args, { requestId: 42 });
  calls[2].resolve(true);
  await tick();
  render({ request_id: 43, spec: { kind: 'form', fields: [{id:'x',type:'text',default:'ok'}] } });
  elements.pvOk.click();
  assert.deepEqual(calls[3].args, { requestId: 43, value: { x: 'ok' } });
  console.log('PLUGIN VIEW IPC: PASS');
})().catch(e => { console.error(e); process.exitCode = 1; });
