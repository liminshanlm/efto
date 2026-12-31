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
    terminal:{begin:(text,files)=>{assert.equal(text,'test');assert.deepEqual(files,[]);return {id:'1'};},stop:()=>{}},
    ai:{chat:async opts=>{
      if (opts.onDelta) opts.onDelta({text:'普通'});
      return {content:opts.onDelta?'普通':JSON.stringify(answer)};
    }}
  };
  try {
    require('../main');
    for (const agent of [false,true]) {
      receive({name:'ask',data:{agent,id:'id',messages:[user('旧请求'),user('test')]}});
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
  const mark = vm.runInNewContext(app.slice(app.indexOf('  function searchInvocation'),app.indexOf('  function run('))+';searchInvocation');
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
  const node = () => ({value:'',addEventListener(){},setAttribute(){},style:{},children:[],focus(){},append(...items){this.children.push(...items);},
    appendChild(item){this.children.push(item);},remove(){},get childElementCount(){return this.children.length;}});
  const ui = {document:{getElementById:node,createElement:node},efto:{ipcMessage:(name,data)=>events.push({name,data})}};
  const source = read('../ui.js');
  vm.runInNewContext(source.slice(0,source.lastIndexOf('  bind();'))+`
    renderMessages = renderAll = autoGrow = updateSendState = function(){};
    globalThis.chat = {state,el,takeSearch,receiveSearch,addPaths,addDocPaths,send,regenerate,buildApiMessages,persistable,normalizeConv,renderModels};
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
    assert.equal(ask.agent,true,'新窗口未手动切换时，搜索直发也应由默认 Agent 发起');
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
  state.conversations.unshift({id:'empty',title:'新对话',messages:[]});
  state.currentId='empty';
  click('empty');
  dialog.close('delete');
  assert.equal(state.currentId,'a');
  assert.equal(state.conversations.length,1);
  click('a');
  dialog.close('delete');
  assert.equal(state.conversations.length,1);
  assert.equal(state.currentId,state.conversations[0].id);
  assert.equal(state.conversations[0].messages.length,0);
});

test('local images and documents never enter cloud OCR, normal history or search sends',()=>{
  const f=chatFixture();
  f.state.agent=true;
  f.addPaths(['/private/photo.png','/private/report.pdf']);
  f.addDocPaths(['/private/report.pdf','/private/data.xlsx']);
  assert.equal(f.state.docs.length,3);
  assert.equal(f.events.length,0);
  f.receiveSearch('separate');
  assert.equal(f.events.length,0);
  f.el.questions.children[0].children[1].onclick();
  assert.equal(f.events[0].data.localFiles.length,0);
  f.state.streaming=null;
  f.el.input.value='count pages';
  f.send();
  const ask=f.events[1].data;
  assert.equal(ask.localFiles.length,3);
  assert.doesNotMatch(JSON.stringify(ask.messages),/private|photo|report|xlsx/);
  const restored=f.normalizeConv(f.persistable()[0]);
  assert.equal(restored.messages.at(-1).docs[0].local,true);
  f.state.agent=false;
  assert.doesNotMatch(JSON.stringify(f.buildApiMessages(restored,-1)),/private|photo|report|xlsx/);
  f.addDocPaths(['/normal.pdf']);
  assert.equal(f.events.at(-1).name,'ocr');
});

test('attachment-only question retains references and enforces limits',()=>{
  const f=chatFixture();
  f.state.agent=true;
  f.addPaths(['a.png','b.png','c.png','d.png','e.png','a.pdf','b.doc','c.xls','d.pdf']);
  f.send();
  assert.equal(f.events[0].data.localFiles.length,7);
  assert.match(f.events[0].data.messages.at(-1).content,/询问/);
  assert.equal(f.state.docs.length,7);
});

test('only aliases reach the model and approved output is automatically returned',async()=>{
  const f=fixture([command,answer]);
  f.turn.session.localAttachments=true;
  f.data.localFiles=['/private/我的图片.png','/private/秘密.pdf'];
  f.api.terminal.run=async opts=>{
    assert.deepEqual(opts.attachments,f.data.localFiles);
    return {code:0,stdout:'pages=7',stderr:opts.attachments[0]};
  };
  assert.equal(await f.start(),'完成');
  const sent=JSON.stringify(f.calls);
  assert.doesNotMatch(sent,/private|我的图片|秘密|data:image/);
  assert.match(sent,/EFTO_ATTACHMENT_1 图片 png/);
  assert.match(sent,/EFTO_ATTACHMENT_2 文档 pdf/);
  assert.match(f.calls[1].at(-1).content,/pages=7/);
});

test('unsupported hosts and rejected or failed local commands never fall back to upload',async()=>{
  for (const reason of ['旧版','拒绝','超时','文件失效']) {
    const f=fixture([command,answer]);
    f.data.localFiles=['/private/photo.png'];
    f.turn.session.localAttachments=reason!=='旧版';
    f.api.terminal.run=async()=>{throw Error(reason);};
    await assert.rejects(f.start());
    assert.equal(f.calls.length,reason==='旧版'?0:1);
    assert.doesNotMatch(JSON.stringify(f.calls),/private/);
  }
});

test('pasting in Agent mode sends a local reference without reading a preview',()=>{
  let receive;
  const events=[];
  vm.runInNewContext(read('../main.js'),{efto:{
    onUiClosed(){},onPluginEnter(){},onMainMessage(fn){receive=fn;},
    pasteImage:()=>'/tmp/paste.png',ipcMessage:(name,data)=>events.push({name,data})
  }});
  receive({name:'paste-image',data:{local:true}});
  assert.equal(events[0].data.local,true);
  assert.equal(events[0].data.path,'/tmp/paste.png');
  assert.equal(events[0].data.preview,undefined);
});

test('regeneration in another mode preserves the answer and never uploads a local file',()=>{
  const f=chatFixture();
  f.state.agent=true;
  f.addPaths(['/private/sample.png']);
  f.el.input.value='size';
  f.send();
  const last=f.state.conversations[0].messages.at(-1);
  last.pending=false;
  last.content='200px';
  f.state.streaming=null;
  f.state.agent=false;
  f.regenerate();
  assert.equal(f.events.length,1);
  assert.equal(f.state.conversations[0].messages.at(-1).content,'200px');
  f.state.agent=true;
  f.regenerate();
  assert.equal(f.events[1].data.localFiles[0],'/private/sample.png');
  assert.doesNotMatch(JSON.stringify(f.events[1].data.messages),/sample.png/);
});

test('summary requests contain no attachment path or raw attachment metadata',async()=>{
  const f=fixture([new Error('context_length_exceeded'),'摘要',answer],[user('earlier')]);
  f.turn.session.localAttachments=true;
  f.data.localFiles=['/private/payroll.xlsx'];
  await f.start();
  assert.equal(f.calls.length,3);
  assert.doesNotMatch(JSON.stringify(f.calls),/payroll|private/);
  assert.doesNotMatch(JSON.stringify(f.calls[1]),/EFTO_ATTACHMENT/);
});

test('review page displays ordered local bindings as text before explicit consent',async()=>{
  const page=read('../../../frontend/agent-review.html');
  const nodes={}, decisions=[];
  const plan={command:'wc -c "$EFTO_ATTACHMENT_1"',attachments:['/tmp/报告 1.pdf','/tmp/<img>.png']};
  vm.runInNewContext(page.split('<script>')[1].split('</script>')[0],{
    document:{getElementById:id=>nodes[id] ||= {}},
    window:{__TAURI_INTERNALS__:{invoke:async(name,{decision})=>{
      assert.equal(name,'agent_review');
      decisions.push(decision);
      return {purpose:'count',plan};
    }}}
  });
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(decisions,[null]);
  assert.equal(nodes.files.textContent,'EFTO_ATTACHMENT_1 = "/tmp/报告 1.pdf"\nEFTO_ATTACHMENT_2 = "/tmp/<img>.png"');
  assert.equal(nodes.command.textContent,plan.command);
  nodes.allow.onclick();
  assert.deepEqual(decisions,[null,true]);
});

test('models permission failure reaches the UI instead of an empty model list',()=>{
  let receive;
  const events = [];
  vm.runInNewContext(read('../main.js'),{efto:{
    onUiClosed(){},onPluginEnter(){},onMainMessage(fn){receive=fn;},
    ipcMessage:(name,data)=>events.push({name,data}),
    ai:{models(){throw new Error('权限 network（访问网络（AI 对话 / OCR 上传））尚未授权：请在 设置 → 插件 里确认该插件的请求范围');}}
  }});
  receive({name:'init'});
  assert.equal(events.length,1);
  assert.equal(events[0].name,'models');
  assert.match(events[0].data.error,/尚未授权/);
  assert.equal(events[0].data.models.length,0);
  const f = chatFixture();
  f.renderModels(events[0].data);
  assert.equal(f.el.model.disabled,true);
  assert.equal(f.el.modelState.textContent,'模型不可用');
  assert.match(f.el.modelState.title,/尚未授权/);
  assert.match(f.el.hint.textContent,/尚未授权/);
});

function freshWindow(saved) {
  const els=Object.create(null), events=[], listeners={};
  const makeNode=()=>{
    const classes=new Set(), attrs={}, handlers={};
    let html='';
    return {value:'',hidden:false,disabled:false,textContent:'',style:{},children:[],dataset:{},
      get innerHTML(){return html;},set innerHTML(value){html=String(value);if(!html)this.children=[];},
      classList:{toggle(name,on){if(on===undefined) on=!classes.has(name);if(on) classes.add(name);else classes.delete(name);},
        contains(name){return classes.has(name);}},
      addEventListener(name,fn){handlers[name]=fn;},click(){if(handlers.click)handlers.click({target:this,stopPropagation(){},preventDefault(){}});},
      setAttribute(name,value){attrs[name]=String(value);},getAttribute(name){return attrs[name];},
      focus(){},append(...items){this.children.push(...items);},appendChild(item){this.children.push(item);},remove(){},
      get childElementCount(){return this.children.length;}};
  };
  const doc={getElementById:id=>els[id] ||= makeNode(),createElement:makeNode,createDocumentFragment:makeNode,documentElement:{dataset:{}}};
  const api={document:doc,window:{confirm:()=>{throw Error('不应弹出浏览器原生确认');}},
    setTimeout(fn){fn();return 0;},clearTimeout(){},
    efto:{isDarkMode:()=>false,
      kv:{get:key=>saved.get(key),set:(key,value)=>{saved.set(key,value);return Promise.resolve();}},
      ipcMessage:(name,data)=>events.push({name,data}),onFileDrag(){},onFileDrop(){},
      onMessage(name,fn){(listeners[name] ||= []).push(fn);},
      pickFiles:()=>Promise.reject(Error('不应打开文件对话框')),ai:{models:()=>({models:[{id:'model'}],default:'model'})}}};
  const source=read('../ui.js'), marker='})();', at=source.lastIndexOf(marker);
  assert.ok(at>0);
  vm.runInNewContext(source.slice(0,at)+'globalThis.__windowTest={state,el,addPaths,persistable,saveSoon,send};'+source.slice(at),api);
  return {ui:api.__windowTest,els,events,listeners};
}

const flush=()=>new Promise(resolve=>setImmediate(resolve));
const asks=f=>f.events.filter(e=>e.name==='ask');
const finish=(f,data)=>f.listeners.done.forEach(fn=>fn(data));

test('a new window starts in Agent without sending or OCR; the choice lasts only for that window',async()=>{
  const firstScreen=read('../index.html').replace(/<script\b[\s\S]*?<\/script>/gi,'');
  const button=(id,pattern)=>new RegExp('<button\\b[^>]*\\bid="'+id+'"[^>]*>').exec(firstScreen)?.[0];
  const agent=button('agent');
  assert.ok(agent && /\bclass="[^"]*\bon\b[^"]*"/.test(agent) && /\baria-pressed="true"/.test(agent),agent);
  const pick=button('pick-file');
  assert.ok(pick && /\btitle="添加本地文档，不上传原文件"/.test(pick),pick);
  const saved=new Map([['ai-chat.v1',{conversations:[{id:'old',title:'旧会话',messages:[user('旧问题'),{role:'assistant',content:'旧回答'}]}],currentId:'old',model:'model'}]]);
  // 加载真实 UI 脚本与事件绑定；历史里没有模式字段，不调用模型/终端。
  const first=freshWindow(saved);
  await flush();
  first.listeners.models.forEach(fn=>fn({models:[{id:'model'}],default:'model'}));
  assert.equal(first.ui.state.agent,true);
  assert.equal(first.els.agent.getAttribute('aria-pressed'),'true');
  assert.equal(first.els.agent.classList.contains('on'),true);
  assert.equal(first.els['pick-file'].title,'添加本地文档，不上传原文件');
  assert.deepEqual(first.events.map(e=>e.name),['init','takeSearch']);
  assert.equal(first.ui.state.conversations[0].id,'old');
  assert.equal(first.ui.state.conversations[0].messages[1].content,'旧回答');

  // 窗口内主动切到普通聊天；保存正文与模型，不保存模式。
  first.els.agent.click();
  assert.equal(first.ui.state.agent,false);
  assert.equal(first.els.agent.getAttribute('aria-pressed'),'false');
  assert.equal(first.els.agent.classList.contains('on'),false);
  assert.equal(first.els['pick-file'].title,'识别 PDF / Word / PPT / 图片中的文字');
  first.ui.saveSoon();
  assert.equal(saved.get('ai-chat.v1').conversations[0].messages[1].content,'旧回答');
  assert.equal(saved.get('ai-chat.v1').model,'model');
  assert.ok(!Object.hasOwn(saved.get('ai-chat.v1'),'agent'));
  assert.ok(first.events.every(e=>!['ask','ocr','preview','terminal'].includes(e.name)));

  const again=freshWindow(saved);
  await flush();
  assert.equal(again.ui.state.agent,true);
  assert.equal(again.els.agent.getAttribute('aria-pressed'),'true');
  assert.equal(again.els['pick-file'].title,'添加本地文档，不上传原文件');
  assert.equal(again.ui.state.conversations[0].messages[1].content,'旧回答');
  assert.ok(again.events.every(e=>!['ask','ocr','preview','terminal'].includes(e.name)));
});

test('default Agent keeps ordinary chat available after an explicit switch',async()=>{
  const f=freshWindow(new Map());
  await flush();
  f.listeners.models.forEach(fn=>fn({models:[{id:'model'}],default:'model'}));
  assert.equal(f.ui.state.agent,true);
  f.els.input.value='hello';
  f.ui.send();
  const first=asks(f).at(-1).data;
  assert.equal(first.agent,true);
  assert.equal(first.localFiles.length,0);
  assert.equal(first.messages.at(-1).content,'hello');
  finish(f,{id:first.id,content:'streamed'});
  assert.equal(f.ui.state.conversations[0].messages.at(-1).content,'streamed');

  // 手动切回普通聊天后，沿用流式链路和正文历史。
  f.els.agent.click();
  assert.equal(f.ui.state.agent,false);
  f.els.input.value='ordinary';
  f.ui.send();
  const second=asks(f).at(-1).data;
  assert.equal(second.agent,false);
  assert.match(JSON.stringify(second.messages.at(-2)),/streamed/);
  finish(f,{id:second.id,content:'普通回答'});
  f.listeners.questions.forEach(fn=>fn(['ordinary search']));
  const searched=asks(f).at(-1).data;
  assert.equal(searched.agent,false,'手动切回普通聊天后，当前窗口的搜索直发沿用普通模式');
  assert.equal(searched.messages.at(-1).content,'ordinary search');
  finish(f,{id:searched.id,content:'搜索结果回答'});

  // 普通模式仍通过原路径预览图片；待发普通图片阻止切回 Agent，不会被误传。
  f.ui.addPaths(['/private/normal.png']);
  const preview=f.events.at(-1);
  assert.equal(preview.name,'preview');
  f.listeners.previews.forEach(fn=>fn({id:preview.data.id,items:[{path:'/private/normal.png',preview:'data:image/png;base64,AA'}]}));
  assert.equal(f.ui.state.attachments.length,1);
  f.els.agent.click();
  assert.equal(f.ui.state.agent,false);
  assert.match(f.els.hint.textContent,/请先移除附件/);
  assert.equal(asks(f).length,3);
  f.els.input.value='use ordinary image';
  f.ui.send();
  const third=asks(f).at(-1).data;
  assert.equal(third.agent,false);
  assert.match(JSON.stringify(third.messages.at(-1)),/normal\.png/);
  assert.equal(third.localFiles.length,0);
});

test('long command streams without model calls and resumes once', async () => {
  const f = fixture([command, answer]);
  let runs = 0;
  f.api.terminal.run = async (_, progress) => {
    runs++;
    progress({elapsed:5,stdout:'',stderr:''});
    assert.equal(f.events.at(-1).live,'');
    progress({elapsed:61,stdout:'<data>',stderr:'warning',truncated:true});
    assert.match(f.events.at(-1).status,/后台运行中 · 1:01/);
    assert.match(f.events.at(-1).live,/<data>[\s\S]*warning[\s\S]*截断/);
    assert.equal(f.calls.length,1);
    return {stdout:'finished',stderr:'',code:0,truncated:false};
  };
  assert.equal(await f.start(),'完成');
  assert.equal(runs,1);
  assert.equal(f.calls.length,2);
  assert.match(f.calls[1].at(-1).content,/finished/);
});

test('renewal only extends the current command on explicit approval', async () => {
  for (const choice of ['allow', 'deny']) {
    const nodes = {}, decisions = [];
    const element = key => nodes[key] ||= {};
    const page = read('../../../frontend/agent-review.html');
    vm.runInNewContext(page.split('<script>')[1].split('</script>')[0], {
      document: {getElementById:element, querySelector:element},
      window: {__TAURI_INTERNALS__: {invoke: async (_, {decision}) => {
        decisions.push(decision);
        return {renew:true, purpose:'测试', plan:{command:'echo test'}};
      }}}
    });
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(decisions,[null]);
    assert.match(nodes.allow.textContent,/继续 30 分钟/);
    assert.match(nodes['body > div'].textContent,/120 秒/);
    assert.equal(nodes.deny.textContent,'停止命令');
    nodes[choice].onclick();
    assert.deepEqual(decisions,[null,choice === 'allow']);
  }
});

test('fresh execution separates prior answers and retries only the decision',async()=>{
  for (const q of ['再查一次','查询当前 IP 地址','重新运行测试','检查磁盘剩余空间','再来一遍']) {
    const f = fixture([answer,command,answer],[user(q),{role:'assistant',content:'旧结果'}]);
    f.data.messages.at(-1).content = q;
    assert.equal(await f.start(),'完成');
    assert.equal(f.commands.length,1);
    assert.match(f.calls[1][0].content,/本轮尚未执行/);
    assert.match(f.calls[2][0].content,/本轮已执行命令次数 1/);
    assert.equal(f.data.messages.at(-1).content,q);
  }
});

test('fresh execution blocks two unsupported answers including plain text',async()=>{
  const f = fixture(['旧答案',answer]);
  f.data.messages[0].content = '请帮我执行测试';
  await assert.rejects(f.start(),/本轮任务未执行/);
  assert.equal(f.calls.length,2);
  assert.equal(f.commands.length,0);
});

test('history, instructions and no-execution requests allow direct answers',async()=>{
  for (const q of ['解释一下上次的结果','上次查询的 IP 是多少','帮我写一个查询脚本','检查磁盘空间怎么做','不要执行，只给命令','运行时是什么']) {
    const f = fixture([answer]);
    f.data.messages[0].content = q;
    assert.equal(await f.start(),'完成');
    assert.equal(f.commands.length,0);
  }
});

test('nonzero exit cannot be replaced by stale success',async()=>{
  const f = fixture([command,answer]);
  f.data.messages[0].content = '重新执行';
  f.api.terminal.run = async opts => { f.commands.push(opts); return {code:1,stdout:'',stderr:'failed'}; };
  await assert.rejects(f.start(),/退出码 1/);
  assert.equal(f.commands.length,1);
});
