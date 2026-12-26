'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {run} = require('../agent');
const command = {tool:'terminal', purpose:'列目录', command:'ls'};
const answer = {answer:'完成'};
const user = content => ({role:'user',content});
function fixture(responses, history = []) {
  const calls = [], commands = [], events = [];
  const turn = {session:{id:'host', shell:'bash'}};
  const data = {id:'a',messages:history.concat(user('当前任务'))};
  const api = {
    ipcMessage: (_, e) => events.push(e),
    ai:{chat:async opts => {
      calls.push(opts.messages);
      const response = responses.shift();
      if (response instanceof Error) throw response;
      return {content:typeof response === 'string' ? response : JSON.stringify(response)};
    }},
    terminal:{run:async opts => {
      commands.push(opts);
      return {stdout:'file.txt',stderr:'',code:0,truncated:false};
    }}
  };
  return {calls,commands,events,turn,data,api,start:()=>run(api,data,turn)};
}

test('direct answer never invokes terminal',async()=>{
  const f = fixture([answer]);
  assert.equal(await f.start(),'完成');
  assert.equal(f.commands.length,0);
});
test('tool results are paired and a model checkpoint preserves recent calls',async()=>{
  const f = fixture([command,{...command,command:'cat file.txt',summary:'进度'},answer],[user('旧记录ABC')]);
  await f.start();
  assert.equal(f.turn.checkpoint,'进度');
  const tail = JSON.stringify(f.calls[2]);
  assert.match(tail,/进度/);
  assert.match(tail,/当前任务/);
  assert.doesNotMatch(tail,/旧记录ABC/);
  assert.equal(f.commands.length,2);
  assert.equal(f.commands[0].id,'host');
  assert.match(f.calls[1].at(-1).content,/file.txt/);
  assert.match(f.events.find(e=>e.trace).trace,/file.txt/);
  const other = fixture([answer]);
  await other.start();
  assert.doesNotMatch(JSON.stringify(other.calls),/file.txt/);
});
test('budget and overflow each trigger a summary, failed compression preserves original',async()=>{
  const overflow = new Error('context_length_exceeded');
  const f = fixture([overflow,'压缩成功',answer],[user('很早以前')]);
  await f.start();
  assert.match(JSON.stringify(f.calls.at(-1)),/压缩成功/);
  const long = fixture(['1','2','3','4',answer],[user('a'.repeat(49000))]);
  await long.start();
  assert.equal(long.calls.length,5);
  const bad = fixture([overflow,''],[user('旧记录')]);
  await assert.rejects(bad.start(),/摘要/);
  assert.equal(bad.data.messages[0].content,'旧记录');
});
test('refusal, unknown tool, invalid JSON, conflict, and exhaustion fail closed',async()=>{
  for (const value of ['{bad',{tool:'file'},{...command,answer:'x'}]) {
    const f = fixture([value]);
    await assert.rejects(f.start());
    assert.equal(f.commands.length,0);
  }
  const conflict = fixture([command]);
  conflict.data.messages[0].content = [{type:'image'}];
  await assert.rejects(conflict.start(),/文本/);
  const deny = fixture([command,answer]);
  deny.api.terminal.run = async()=>{throw Error('已拒绝执行');};
  await assert.rejects(deny.start(),/拒绝/);
  assert.equal(deny.calls.length,1);
  const endless = fixture(Array(13).fill(command));
  await assert.rejects(endless.start(),/上限/);
  assert.equal(endless.commands.length,12);
});
test('stop during model or terminal drops late replies',async()=>{
  const f = fixture([command]);
  const pending = f.start();
  f.turn.stopped = true;
  await assert.rejects(pending,/已停止/);
  assert.equal(f.commands.length,0);
  const g = fixture([command,answer]);
  g.api.terminal.run = async()=>{g.turn.stopped = true;return {};};
  await assert.rejects(g.start(),/已停止/);
  assert.equal(g.calls.length,1);
});
test('real plugin entry keeps streaming chat separate from agent requests',async()=>{
  const events = [];
  let receive;
  global.efto = {
    onUiClosed:()=>{}, onPluginEnter:()=>{}, onMainMessage:fn=>{receive=fn;},
    ipcMessage:(name,payload)=>events.push([name,payload]),
    terminal:{begin:()=>({id:'1'}),stop:()=>{}},
    ai:{chat:async opts=>{
      if (opts.onDelta) opts.onDelta({text:'普通'});
      return {content:opts.onDelta?'普通':JSON.stringify(answer)};
    }}
  };
  try {
    require('../main');
    for (const agent of [false,true]) {
      receive({name:'ask',data:{agent,id:'id',messages:[user('test')]}});
      await new Promise(resolve=>setImmediate(resolve));
    }
    assert.equal(events[0][1].text,'普通');
    assert.deepEqual(events.filter(([name])=>name==='done').map(([,v])=>v.content),['普通','完成']);
  } finally { delete global.efto; }
});

test('terminal follow-up accepts Markdown, wrapped JSON and literal newlines without replay',async()=>{
  const markdown = '目录如下\n- Documents\n- Downloads';
  for (const response of [markdown, '```json\n' + JSON.stringify({answer:markdown}) + '\n```',
    '{"answer":"' + markdown + '"}']) {
    const f = fixture([command,response]);
    assert.equal(await f.start(),markdown);
    assert.equal(f.commands.length,1);
    assert.equal(f.calls.length,2);
  }
  for (const response of ['', '{"tool":"terminal","command":"ls', '说明 ' + JSON.stringify(command)]) {
    const f = fixture([command,response]);
    await assert.rejects(f.start());
    assert.equal(f.commands.length,1);
  }
});

const vm = require('node:vm');
const read = path => require('node:fs').readFileSync(require.resolve(path),'utf8');
test('only an explicit matching ai query is marked for immediate delivery',()=>{
  const app = read('../../../frontend/app.js');
  const mark = vm.runInNewContext(app.slice(app.indexOf('  function searchInvocation'),app.indexOf('  function run(i)'))+';searchInvocation');
  const hit = {payload:{plugin_id:'ai-chat',cmd:'ai',feature:'hello'}};
  assert.equal(mark(hit,'ai hello').payload.cmd,'ai-search');
  for (const q of ['ai','ai  ','','ai stale','other hello']) assert.equal(mark(hit,q),hit);
  assert.equal(hit.payload.cmd,'ai');
  const recent = mark(mark(hit,'ai hello'),'');
  assert.equal(recent.payload.cmd,'ai');
  assert.equal(recent.payload.feature,'');
});

test('selection only prefills, repeated ready signals consume each search once',()=>{
  let enter, receive;
  const events = [];
  vm.runInNewContext(read('../main.js'),{efto:{
    onUiClosed(){},onPluginEnter(fn){enter=fn;},onMainMessage(fn){receive=fn;},
    showUI(){},ipcMessage:(name,data)=>events.push({name,data})
  }});
  enter({code:'ai',payload:'selected'});
  enter({code:'ai-search',payload:'  '});
  enter({code:'ai-search',payload:'question'});
  receive({name:'takeSearch'});
  receive({name:'takeSearch'});
  assert.deepEqual(events.map(e=>e.name),['prefill','searchAvailable','questions']);
  assert.deepEqual([...events.at(-1).data],['question']);
});

function chatFixture() {
  const events = [];
  const node = () => ({value:'',style:{},children:[],focus(){},append(...items){this.children.push(...items);},
    appendChild(item){this.children.push(item);},remove(){},get childElementCount(){return this.children.length;}});
  const ui = {document:{getElementById:node,createElement:node},efto:{ipcMessage:(name,data)=>events.push({name,data})}};
  const source = read('../ui.js');
  vm.runInNewContext(source.slice(0,source.lastIndexOf('  bind();'))+`
    renderAll = autoGrow = updateSendState = function(){};
    globalThis.chat = {state,el,takeSearch,receiveSearch};
  })();`,ui);
  const {state,el} = ui.chat;
  state.currentId='active';
  state.conversations=[{id:'active',title:'current',messages:[{role:'user',text:'previous'}]}];
  state.models=[{id:'model'}];
  return {...ui.chat,events};
}
test('both readiness orders, active conversation and no web parameters',()=>{
  for (const first of ['historyReady','modelsReady']) {
    const f=chatFixture();
    f.state[first]=true;
    f.takeSearch();
    assert.equal(f.events.length,0);
    f.state.historyReady=f.state.modelsReady=true;
    f.takeSearch();
    assert.equal(f.events[0].name,'takeSearch');
    f.state.webSearch=true;
    f.receiveSearch('hello');
    assert.equal(f.state.streaming.convId,'active');
    const ask=f.events[1].data;
    assert.equal(ask.messages.map(m=>m.content).join(','),'previous,hello');
    assert.ok(!('webSearch' in ask) && !('readUrl' in ask));
  }
  assert.doesNotMatch(read('../index.html'),/联网|id="web"/);
});
test('busy, draft, attachment and missing model never auto-send',()=>{
  for (const mode of ['busy','draft','attachment','missing']) {
    const f=chatFixture();
    if(mode==='busy') f.state.streaming={id:'existing'};
    if(mode==='draft') f.el.input.value='draft';
    if(mode==='attachment') f.state.attachments=[{path:'private'}];
    if(mode==='missing') f.state.models=[];
    f.receiveSearch('question');
    assert.equal(f.events.length,0);
    if(mode==='missing') assert.equal(f.el.input.value,'question');
    else assert.equal(f.el.questions.childElementCount,1);
    if(mode==='draft'||mode==='attachment'){
      f.el.questions.children[0].children[1].onclick();
      assert.equal(f.events[0].data.messages.at(-1).content,'question');
      if(mode==='draft') assert.equal(f.el.input.value,'draft');
      else assert.equal(f.state.attachments.length,1);
    }
  }
});

test('switching from ordinary chat preserves context and accepts a first-turn Markdown reply',async()=>{
  const history = [user('上一个问题'), {role:'assistant',content:'普通 **回答**'}];
  const f = fixture(['请先确认你的 **系统版本**。'],history);
  assert.equal(await f.start(),'请先确认你的 **系统版本**。');
  assert.equal(f.commands.length,0);
  assert.equal(f.calls.length,1);
  assert.equal(JSON.parse(f.calls[0][2].content).answer,history[1].content);
  assert.equal(history[1].content,'普通 **回答**');
  const g = fixture([command,answer],history);
  assert.equal(await g.start(),'完成');
  assert.equal(g.commands.length,1);
  for (const raw of ['', '{"command":"ls"', '说明 ' + JSON.stringify(command)]) {
    const invalid = fixture([raw],history);
    await assert.rejects(invalid.start());
    assert.equal(invalid.commands.length,0);
  }
});

test('conversation × waits for confirmation, deletes by id and resets cancellation',()=>{
  const src=read('../ui.js');
  const dialog={showModal(){this.open=true;},close(value){
    this.open=false;
    if(value) this.returnValue=value;
    this.onclose();
  }};
  const handlers={};
  const nodes={'delete-dialog':dialog,'delete-question':{},conversations:{
    addEventListener(name,fn){handlers[name]=fn;}
  }};
  const ctx={document:{getElementById:id=>nodes[id]}};
  vm.runInNewContext(src.slice(0,src.lastIndexOf('  bind();'))+`
    renderAll = saveSoon = function(){};
    globalThis.chat = state;
    bindConversationEvents();
  })();`,ctx);
  const state=ctx.chat;
  state.currentId='a';
  state.conversations=['a','b'].map(id=>({id,title:'同名'}));
  const click=id=>handlers.click({stopPropagation(){},target:{closest:()=>({dataset:{id}})}});
  click('b');
  assert.equal(dialog.open,true);
  assert.equal(state.conversations.length,2);
  dialog.close('cancel');
  assert.equal(state.conversations.length,2);
  click('b');
  dialog.close('delete');
  assert.equal(state.conversations.length,1);
  assert.equal(state.conversations[0].id,'a');
  click('a');
  dialog.close();
  assert.equal(state.conversations.length,1);
});
