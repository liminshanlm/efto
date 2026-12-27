'use strict';
const $ = id => document.getElementById(id);
const source = $('source'), from = $('from'), to = $('to');
let session = 0, revision = 0, busy = false, loading = true, manual = false;
function status(text, error) {
  $('status').textContent = text;
  $('status').className = error ? 'error' : '';
}
function update() {
  source.disabled = loading;
  from.disabled = to.disabled = loading;
  $('send').disabled = loading || busy || !source.value.trim() || from.value === to.value;
  $('send').textContent = busy ? '翻译中…' : '翻译';
  $('copy').disabled = !$('result').textContent;
  $('count').textContent = source.value.length + ' 字符';
  if (from.value && from.value === to.value) status('请选择不同的语言', true);
}
function post(name, data) {
  const token = {session, revision};
  Promise.resolve(efto.ipcMessage(name, Object.assign({}, token, data))).catch(e => {
    if (token.session !== session || token.revision !== revision) return;
    busy = false;
    status(String(e), true);
    update();
  });
}
function clear() {
  $('result').textContent = '';
  $('details').replaceChildren();
}
function edit() {
  revision++;
  busy = false;
  clear();
  if (!manual) {
    const n = re => (source.value.match(re) || []).length;
    to.value = from.value === '英语' || (from.value === '自动检测' && n(/[一-鿿]/g) <= n(/[a-z]/gi)) ? '简体中文' : '英语';
  }
  status('Ctrl + Enter 翻译');
  update();
}
function submit() {
  if ($('send').disabled) return;
  revision++;
  busy = true;
  clear();
  status('正在翻译…');
  update();
  post('translate', {text:source.value, from:from.value, to:to.value});
}
efto.onMessage('translation', s => {
  if (s.session < session || (s.session === session && s.revision < revision)) return;
  if (s.session !== session || loading) {
    manual = false;
    source.value = s.text;
    from.replaceChildren(...['自动检测', ...s.languages].map(x => new Option(x,x)));
    to.replaceChildren(...s.languages.map(x => new Option(x,x)));
    from.value = s.from;
    to.value = s.to;
  }
  session = s.session;
  revision = s.revision;
  busy = s.busy;
  loading = s.loading;
  $('service').textContent = s.service.ok ? [s.service.name,s.service.baseUrl].filter(Boolean).join(' · ') : '未配置模型';
  clear();
  $('result').textContent = s.result;
  for (const row of s.details) {
    const p = document.createElement('p'), sub = document.createElement('small');
    p.textContent = row.title;
    sub.textContent = row.subtitle;
    p.append(sub);
    $('details').append(p);
  }
  const error = s.error || s.service.error;
  status(error || (loading ? '正在读取原文…' : busy ? '正在翻译…' : s.result ? '翻译完成' : 'Ctrl + Enter · 翻译时将原文发送至上方服务'), !!error);
  update();
  if (!loading && !revision && !busy && !s.result) source.focus();
});
efto.onMessage('copied', d => {
  if (d.session === session && d.revision === revision) status(d.status, d.status !== '已复制译文');
});
source.oninput = from.onchange = edit;
to.onchange = () => { manual = true; edit(); };
$('send').onclick = submit;
$('copy').onclick = () => post('copy');
$('close').onclick = () => post('close');
document.addEventListener('keydown', e => {
  if (e.isComposing || e.keyCode === 229) return;
  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); submit(); }
  if (e.key === 'Escape' && e.target.tagName !== 'SELECT') post('close');
});
post('init');
