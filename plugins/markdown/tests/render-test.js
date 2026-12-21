'use strict';

const assert = require('assert');
const md = require('../render.js');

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

function render(src) {
  return md.renderMarkdown(src);
}

// 1. 原始 HTML 一律转义，不生成可执行标签
let html = render('<script>alert(1)</script>');
ok('HTML 被转义', html.includes('&lt;script&gt;') && !html.includes('<script>'), html);

// 1b. 危险协议不出链接标签
html = render('[x](javascript:alert(1)) ![y](data:text/html;base64,xx)');
ok('javascript/data 链接降级为文本', !html.includes('<a') && !html.includes('<img'), html);

// 2. 标题
html = render('# 标题\n\n### 三级');
ok('h1', html.includes('<h1>标题</h1>'), html);
ok('h3', html.includes('<h3>三级</h3>'), html);

// 3. 段落软换行变 <br>
html = render('第一行\n第二行');
ok('段落内软换行', html.includes('第一行<br>第二行'), html);

// 4. 行内格式
html = render('**粗** *斜* ~~删~~ `code *x*`');
ok('粗体', html.includes('<strong>粗</strong>'), html);
ok('斜体', html.includes('<em>斜</em>'), html);
ok('删除线', html.includes('<del>删</del>'), html);
ok('行内代码不被强调', html.includes('<code>code *x*</code>'), html);

// 5. 列表与任务项
html = render('- a\n- b\n\n1. x\n2. y\n\n- [x] done\n- [ ] todo');
ok('无序列表', html.includes('<ul><li>a</li><li>b</li></ul>'), html);
ok('有序列表', html.includes('<ol><li>x</li><li>y</li></ol>'), html);
ok('任务项勾选', html.includes('disabled checked'), html);
ok('任务项未勾选', html.includes('disabled> todo'), html);

// 6. 引用与代码块
html = render('> 引用 **加粗**\n\n```js\nvar a = 1 < 2;\n```');
ok('引用内渲染', html.includes('<blockquote><p>引用 <strong>加粗</strong></p></blockquote>'), html);
ok('代码块语言类名', html.includes('<pre><code class="language-js">'), html);
ok('代码块内容转义', html.includes('var a = 1 &lt; 2;'), html);

// 7. 未闭合围栏延伸到文末（与常见实现一致），且不能死循环
html = render('```\ncode\n\n# 标题');
ok('未闭合围栏延伸到文末', html === '<pre><code>code\n\n# 标题</code></pre>', html);

// 8. 表格与对齐
html = render('| a | b |\n| :--- | ---: |\n| 1 | 2 |');
ok('表格结构', html.includes('<table><thead><tr><th style="text-align:left">a</th>'), html);
ok('表格右对齐', html.includes('<th style="text-align:right">b</th>'), html);
ok('表格数据行', html.includes('<td style="text-align:left">1</td>'), html);

// 9. 分割线、链接、图片
html = render('---\n\n[efto](https://example.com) ![图](https://example.com/a.png)');
ok('分割线', html.includes('<hr>'), html);
ok('链接', html.includes('<a href="https://example.com" rel="noreferrer noopener">efto</a>'), html);
ok('图片', html.includes('<img src="https://example.com/a.png" alt="图"'), html);

// 10. 空输入不报错
ok('空输入返回空串', render('') === '' && render(null) === '');

// 11. lineMap：默认输出不带 data-line（既有调用方零影响），开启后每个顶层块带源码行号
const SRC = '# A\n\n段落一\n\n- x\n- y\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n> 引用\n\n```js\nvar a = 1;\n```\n\n---';
ok('默认不带 data-line', render(SRC).indexOf('data-line') < 0, render(SRC));

const mapped = md.renderMarkdown(SRC, { lineMap: true });
const rows = [];
mapped.replace(/<(p|h[1-6]|ul|ol|table|blockquote|pre|hr) data-line="(\d+)"/g, function (_, tag, line) {
  rows.push(tag + ':' + line);
});
ok('lineMap 覆盖全部顶层块',
  rows.join(',') === 'h1:1,p:3,ul:5,table:8,blockquote:12,pre:14,hr:18', rows.join(','));
ok('lineMap 不改变块顺序与内容',
  render(SRC).replace(/ data-line="\d+"/g, '') === mapped.replace(/ data-line="\d+"/g, ''));

// 12. 嵌套列表与任务项
html = render('- a\n  - b\n    - c\n- d');
ok('嵌套无序列表',
  html.includes('<ul><li>a<ul><li>b<ul><li>c</li></ul></li></ul></li><li>d</li></ul>'), html);
html = render('- a\n  1. x\n  2. y\n- b');
ok('无序内嵌套有序列表',
  html.includes('<li>a<ol><li>x</li><li>y</li></ol></li><li>b</li>'), html);
html = render('- [ ] parent\n  - [x] child');
ok('嵌套任务项',
  html.includes('<li class="task"><input type="checkbox" disabled> parent<ul><li class="task"><input type="checkbox" disabled checked> child</li></ul></li>'),
  html);
html = render('- a\n  continued');
ok('列表项续行', html.includes('<li>a<br>continued</li>'), html);

// 13. 嵌套引用与 Alerts
html = render('> a\n> > b');
ok('嵌套引用',
  /<blockquote><p>a<\/p>\s*<blockquote><p>b<\/p><\/blockquote><\/blockquote>/.test(html), html);
html = render('> [!NOTE]\n> 内容');
ok('GitHub Alert NOTE',
  html.includes('<blockquote class="alert alert-note"><p class="alert-title">Note</p><p>内容</p></blockquote>'),
  html);
html = render('> [!WARNING]\n> 小心');
ok('GitHub Alert WARNING',
  html.includes('class="alert alert-warning"') && html.includes('>Warning</p>'), html);
html = render('> [!FOO]\n> 普通引用');
ok('未知 Alert 按普通引用',
  html.includes('<blockquote><p>[!FOO]<br>普通引用</p></blockquote>') && !html.includes('alert-'),
  html);

// 14. Setext 标题
html = render('标题\n===');
ok('Setext h1', html.includes('<h1>标题</h1>'), html);
html = render('副标题\n---');
ok('Setext h2', html.includes('<h2>副标题</h2>'), html);
ok('单独 --- 仍是分割线', render('---') === '<hr>', render('---'));

// 15. 脚注
html = render('正文[^a] 再次[^a] 与[^b]\n\n[^a]: 脚注A\n[^b]: 脚注B');
ok('脚注引用上标与去重',
  (html.match(/id="fnref-1"/g) || []).length === 2 &&
    (html.match(/href="#fn-1">1<\/a><\/sup>/g) || []).length === 2 &&
    html.includes('<sup class="fn-ref" id="fnref-2"><a href="#fn-2">2</a></sup>'),
  html);
ok('脚注文末小节与返回链接',
  html.includes('<section class="footnotes"><ol>') &&
    html.includes('<li id="fn-1">脚注A <a class="fn-back" href="#fnref-1"') &&
    html.includes('<li id="fn-2">脚注B'),
  html);
ok('脚注定义从原位移出', !html.includes('<p>脚注A') && !html.includes('<p>脚注B'), html);
html = render('未定义[^nope]');
ok('脚注无定义保留普通文本',
  html.includes('[^nope]') && !html.includes('class="footnotes"'), html);
html = render('引用[^x]\n\n[^x]: 一\n[^x]: 二');
ok('多个脚注定义只取第一个',
  html.includes('<li id="fn-1">一 ') && !html.includes('>二 '), html);
ok('无脚注不输出空容器', !render('普通文本').includes('class="footnotes"'));

// 16. 行内高亮、转义、自动链接
html = render('==重点== 与 `==代码==`');
ok('==高亮==', html.includes('<mark>重点</mark>') && html.includes('<code>==代码==</code>'), html);
html = render('\\*不是斜体\\* 和 \\[链接\\](https://x.test)');
ok('反斜杠转义', !html.includes('<em>') && !html.includes('<a ') && html.includes('*不是斜体*'), html);
html = render('<https://example.com/a?b=1&c=2>');
ok('自动链接与属性转义',
  html.includes('<a href="https://example.com/a?b=1&amp;c=2" rel="noreferrer noopener">https://example.com/a?b=1&amp;c=2</a>'),
  html);

// 17. 表格转义竖线与行列容错
html = render('| a | b |\n| --- | --- |\n| x \\| y | `p|q` |\n| only |\n| 1 | 2 | 3 |');
ok('表格转义竖线与行内代码竖线',
  html.includes('<td>x | y</td><td><code>p|q</code></td>'), html);
ok('表格缺列补空、多列截断',
  html.includes('<td>only</td><td></td>') && html.includes('<td>1</td><td>2</td></tr>') &&
    !html.includes('>3</td>'),
  html);

// 18. 代码围栏 ~~~ 与 info string 取第一段
html = render('~~~python extra info\nprint(1 < 2)\n~~~');
ok('~~~ 围栏',
  html.includes('<pre><code class="language-python">print(1 &lt; 2)</code></pre>'), html);
html = render('```js title="a"\nvar x = 1;\n```');
ok('info string 取第一段作为语言',
  html.includes('<pre><code class="language-js">var x = 1;</code></pre>'), html);
ok('默认围栏输出保持不变',
  render('```js\nvar a = 1;\n```') === '<pre><code class="language-js">var a = 1;</code></pre>');

// 19. 标题锚点
html = md.renderMarkdown('# 你好，世界!\n\n# 你好，世界!\n\n## Hello World\n\n## Hello World\n\n# \n', {
  anchors: true
});
ok('anchors 生成中文与英文 id',
  html.includes('<h1 id="你好世界">') && html.includes('<h2 id="hello-world">'), html);
ok('anchors 重名追加 -1 后缀',
  html.includes('<h1 id="你好世界-1">') && html.includes('<h2 id="hello-world-1">'), html);
ok('anchors 空标题回退 section-N', html.includes('<h1 id="section-1"></h1>'), html);
ok('不传 anchors 不输出 id', !render('# 标题').includes('<h1 id='));

// 20. 代码高亮与装饰选项
html = md.renderMarkdown('```js\nvar a = 1 < 2;\n```', { codeHighlight: true });
ok('codeHighlight token 化且转义',
  html.includes('tok-kw') && html.includes('tok-num') && html.includes('&lt;') &&
    !html.includes('<script') && html.includes('class="language-js"'),
  html);
html = md.renderMarkdown('```js\nvar a = 1;\n```', { codeHighlight: true, decorate: true });
ok('decorate 输出语言头与复制按钮',
  html.includes('<div class="code-block" data-lang="js">') &&
    html.includes('<span class="code-lang">js</span>') &&
    html.includes('data-copy-code') &&
    html.includes('>复制</button>'),
  html);
html = md.renderMarkdown('```\nplain\n```', { codeHighlight: true, decorate: true });
ok('无语言代码块也能装饰', html.includes('<span class="code-lang">text</span>'), html);

// 21. YAML Front Matter
const FM = '---\nname: expert-manager\nversion: 1.0.0\ntags: [agent, expert]\nalias:\n  - tpt\n  - ag\ndesc: "line one"\nnote: |\n  line a\n  line b\n---\n\n# 标题';
const fmHtml = render(FM);
ok('frontmatter 渲染为元信息卡片',
  fmHtml.includes('<section class="frontmatter"><div class="fm-head">') &&
    fmHtml.includes('<div class="fm-row"><dt>name</dt><dd><span class="fm-str">expert-manager</span></dd></div>') &&
    fmHtml.includes('<dt>version</dt>') &&
    !fmHtml.includes('<hr>') && !fmHtml.includes('<h2>') && fmHtml.includes('<h1>标题</h1>'),
  fmHtml);
ok('frontmatter 行内与块列表',
  fmHtml.includes('<div class="fm-tags"><span class="fm-tag">agent</span><span class="fm-tag">expert</span></div>') &&
    fmHtml.includes('<dt>alias</dt><dd><div class="fm-tags"><span class="fm-tag">tpt</span><span class="fm-tag">ag</span></div></dd>'),
  fmHtml);
ok('frontmatter 引号与块标量',
  fmHtml.includes('<span class="fm-str">line one</span>') &&
    fmHtml.includes('<div class="fm-block">line a\nline b</div>'),
  fmHtml);
html = render('---\ntitle: "<b>x</b> **y**"\n---\n\n正文');
ok('frontmatter 不解析 Markdown 强调且转义 HTML',
  html.includes('&lt;b&gt;x&lt;/b&gt; **y**') && !html.includes('<strong>') && !html.includes('<b>'),
  html);
html = render('---\ndesc: "hello\n  world"\nmeta:\n  author: efto\n  year: 2026\n---\n\n正文');
ok('frontmatter 多行引号与嵌套映射',
  html.includes('<span class="fm-str">hello world</span>') &&
    html.includes('<div class="fm-sub"><span class="fm-sub-key">author</span>') &&
    html.includes('<span class="fm-sub-key">year</span>'),
  html);
html = render('---\nname: ok\nnot a pair line\n---\n\n正文');
ok('frontmatter 非法行降级为原文代码块',
  html.includes('class="frontmatter fm-fallback"') &&
    html.includes('<pre class="fm-raw"><code>name: ok') &&
    !html.includes('<dt>'),
  html);
html = render('---\nname: x');
ok('未闭合 --- 不当成 frontmatter', !html.includes('frontmatter'), html);
const fmMapped = md.renderMarkdown('---\nname: x\n---\n\n段落', { lineMap: true });
const fmPlain = md.renderMarkdown('---\nname: x\n---\n\n段落');
ok('frontmatter lineMap 行号正确',
  fmMapped.includes('<section class="frontmatter" data-line="1">') &&
    fmMapped.includes('<p data-line="5">段落</p>') &&
    fmPlain.replace(/ data-line="\d+"/g, '') === fmMapped.replace(/ data-line="\d+"/g, ''),
  fmMapped);
ok('空 frontmatter 不输出卡片',
  render('---\n# 只是注释\n---\n\n正文') === '<p>正文</p>',
  render('---\n# 只是注释\n---\n\n正文'));

// 22. 极端输入不抛错、不死循环
let threw = false;
try {
  render('>'.repeat(200) + ' deep');
  render('- a\n' + Array.from({ length: 80 }, (_, idx) => ' '.repeat(idx * 2 + 2) + '- x').join('\n'));
  render('[^a]'.repeat(200) + '\n[^a]: x');
  render('`'.repeat(300));
} catch (e) {
  threw = true;
  console.error(e);
}
ok('极端嵌套/超长单行不抛错', !threw);

console.log('\n' + pass + ' 项通过');
if (process.exitCode) console.error('有用例失败');
