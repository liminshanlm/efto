'use strict';
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const path = require('node:path');
const calls = [], copied = [], takes = [];
let enter, message, closed, state, status, endpoint = 'https://example.invalid', denied = false;
const efto = {
  onPluginEnter(fn) { enter = fn; },
  onMainMessage(fn) { message = fn; },
  onUiClosed(fn) { closed = fn; },
  ipcMessage(name, data) {
    if (name === 'translation') state = structuredClone(data);
    else status = data.status;
  },
  copyText(text) { if (denied) throw Error('denied'); copied.push(text); },
  ai: {
    models: () => ({default:'m',models:[{id:'m',name:'Demo',base_url:endpoint}]}),
    chat: o => new Promise((resolve,reject) => calls.push({o,resolve,reject}))
  },
  pipeline: {take(id) {
    takes.push(id);
    if (id === 9) return Promise.reject(Error('expired'));
    return Promise.resolve({type:'text',text:'hello world'});
  }}
};
vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../main.js'),'utf8'), {efto});
const tick = () => new Promise(r => setImmediate(r));
function send(revision, to='日语', text='edited', from='自动检测') {
  message({name:'translate', data:{session:state.session, revision, text, from, to}});
}
(async () => {
  enter({code:'fy',payload:''});
  assert.equal(state.languages.length,9);
  for (const id of [9,7,7]) {
    enter({code:'pipeline:take',payload:String(id)});
    await tick();
    if (id === 9) assert.match(state.error,/expired/);
  }
  assert.deepEqual(takes,[9,7]);
  assert.equal(calls.length,0);
  assert.equal(state.text,'hello world');
  send(1); send(1);
  assert.equal(calls.length,1);
  assert.match(calls[0].o.messages[0].content,/日语/);
  assert.equal(calls[0].o.messages[1].content,'edited');
  send(2,'法语','hello','英语');
  assert.match(calls[1].o.messages[0].content,/英语.*法语/);
  calls[1].resolve({content:'Bonjour'});
  await tick();
  calls[0].resolve({content:'stale'});
  await tick();
  assert.equal(state.result,'Bonjour');
  const copy = () => message({name:'copy',data:state});
  copy();
  assert.deepEqual(copied,['Bonjour']);
  denied = true;
  copy();
  assert.match(status,/失败/);
  send(3,'日语','a','日语');
  send(4,'俄语',' ');
  send(5,'俄语','x'.repeat(1048577));
  endpoint += '/new';
  send(6);
  assert.match(state.error,/更新/);
  assert.equal(calls.length,2);
  send(7);
  calls[2].reject(Error('offline'));
  await tick();
  assert.equal(state.error,'offline');
  assert.equal(state.text,'edited');
  enter({code:'翻译',payload:'确认发送'});
  assert.equal(calls[3].o.messages[1].content,'确认发送');
  assert.equal(state.to,'英语');
  enter({code:'fy',payload:'hello'});
  calls[4].resolve({content:JSON.stringify({kind:'word',headword:'hello',meanings_zh:['你好']})});
  await tick();
  assert.equal(state.result,'你好');
  assert.ok(state.details.length);
  send(1);
  closed();
  calls[5].resolve({content:'too late'});
  await tick();
  assert.notEqual(state.result,'too late');
  console.log('Translation workspace: PASS');
})().catch(e=>{console.error(e);process.exitCode=1});
