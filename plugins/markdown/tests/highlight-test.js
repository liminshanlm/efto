'use strict';

// 源码高亮：转义、各类标记、边界（未闭合标记、空文档）用例。
const assert = require('assert');
const hl = require('../highlight.js');

let pass = 0;
function ok(name, cond, extra) {
  if (!cond) {
    console.error('FAIL: ' + name + (extra ? '\n' + extra : ''));
    process.exitCode = 1;
  } else {
    pass++;
    console.log('ok   ' + name);
  }
}

// 文本部分必须原样保留：去掉 span 标签并反转义后应与原文一致
function plain(html) {
  return html
    .replace(/<span class="tok-[a-z]+">/g, '')
    .replace(/<\/span>/g, '')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, '&');
}

const CASES = [
  '# 标题',
  '###### 六级',
  '正文 **粗** 与 *斜* 与 ~~删~~ 与 `code *x*`',
  '- a\n- b\n\n1. x\n2. y',
  '- [x] done\n- [ ] todo',
  '> 引用 **加粗**',
  '```js\nvar a = 1 < 2;\n```',
  '| a | b |\n| :--- | ---: |\n| 1 | 2 |',
  '---\n\n[efto](https://example.com) ![图](https://example.com/a.png)',
  '',
  '<script>alert(1)</script>',
  '未闭合 **标记 与 ` 一个',
  '![无地址]()'
];

for (const src of CASES) {
  const html = hl.highlightMarkdown(src);
  ok('文本往返一致：' + JSON.stringify(src.slice(0, 24)), plain(html) === src, html);
}

const html = (s) => hl.highlightMarkdown(s);

ok('只产出 span 标签', !/<(?!\/?span)/.test(html(CASES.join('\n'))), html(CASES.join('\n')));
ok('原始 HTML 被转义', html('<script>alert(1)</script>').includes('&lt;script&gt;'));
ok('标题标记与文字分色',
  /tok-mark">#<\/span> <span class="tok-heading">标题/.test(html('# 标题')));
ok('粗体标记与文字分色',
  /tok-mark">\*\*<\/span><span class="tok-strong">粗<\/span>/.test(html('**粗**')));
ok('行内代码标记与内容分色',
  /tok-mark">`<\/span><span class="tok-code">code \*x\*<\/span><span class="tok-mark">`/.test(
    html('`code *x*`')));
ok('代码块围栏整行回退为原文字符', plain(html('```js\nx\n```')) === '```js\nx\n```');
ok('围栏内代码行整行代码色',
  /<span class="tok-block">var a = 1 &lt; 2;<\/span>/.test(html('```js\nvar a = 1 < 2;\n```')));
ok('列表圆点是标记色', /tok-mark">- <\/span>a/.test(html('- a')));
ok('任务框是标记色', /tok-mark">- \[x\] <\/span>done/.test(html('- [x] done')));
ok('引用符号是标记色', /tok-mark">&gt; <\/span>引用/.test(html('> 引用')));
ok('表格竖线是标记色', /tok-mark">\|<\/span>/.test(html('| a | b |')));
ok('链接括号是标记色、地址是链接色',
  /tok-mark">\[<\/span>efto<span class="tok-mark">\]\(<\/span><span class="tok-link">https:\/\/example.com<\/span>/.test(
    html('[efto](https://example.com)')));
ok('空输入返回空串', html('') === '' && html(null) === '');
ok('未闭合标记不抛错', typeof html('**a') === 'string');

// 嵌套列表缩进行与 ~~~ 围栏
const plainNested = (s) =>
  s
    .replace(/<\/?span[^>]*>/g, '')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, '&');
let nestedSrc = '- a\n  - b\n    - c\n  1. x\n- [ ] t\n  - [x] u';
let nestedOut = html(nestedSrc);
ok('嵌套列表文本往返一致', plainNested(nestedOut) === nestedSrc, nestedOut);
ok('嵌套列表缩进标记分色',
  nestedOut.includes('<span class="tok-mark">  - </span>') &&
    nestedOut.includes('<span class="tok-mark">  1. </span>'),
  nestedOut);
let tildeSrc = '~~~python\nprint(1 < 2)\n~~~';
let tildeOut = html(tildeSrc);
ok('~~~ 围栏文本往返一致', plainNested(tildeOut) === tildeSrc, tildeOut);
ok('~~~ 围栏内代码行代码色', tildeOut.includes('<span class="tok-block">print(1 &lt; 2)</span>'), tildeOut);

for (const fence of ['~~~', '```']) {
  const rows = hl.highlightLines(fence + '\na\n\n\nb\n' + fence + '\n');
  ok(fence + ' 围栏空行使用编辑器占位，末尾换行只产生一行',
    rows.length === 7 && rows[2] === '' && rows[3] === '' && rows[6] === '' &&
    rows[4].includes('tok-block'));
}
console.log('\n' + pass + ' 项通过');
if (process.exitCode) console.error('有用例失败');
