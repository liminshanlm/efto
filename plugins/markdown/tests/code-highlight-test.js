'use strict';

const assert = require('assert');
const ch = require('../code-highlight.js');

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

function unescapeHtml(s) {
  return s
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, '&');
}

// 校验：只允许 <span class="tok-xxx"> 与 </span>，去掉标签后反转义必须与源码逐字符一致
function roundtrip(name, code, lang) {
  let out;
  let threw = false;
  try {
    out = ch.highlightCode(code, lang);
  } catch (e) {
    threw = true;
    console.error(e);
  }
  const stripped =
    typeof out === 'string'
      ? out.replace(/<span class="tok-[a-z]+">/g, '').replace(/<\/span>/g, '')
      : '';
  const allowedOk = typeof out === 'string' && stripped.indexOf('<') < 0 && stripped.indexOf('>') < 0;
  const back = unescapeHtml(stripped);
  ok(
    '往返一致：' + name,
    !threw && typeof out === 'string' && back === code && allowedOk,
    'out=' + String(out).slice(0, 300) + '\nback=' + JSON.stringify(back)
  );
}

const JS = "function f(a) {\n  // note <script>x</script>\n  const s = \"hi & bye\";\n  return a > 1 ? 0x10 : `t${a}`;\n}\n";
roundtrip('js', JS, 'js');
roundtrip('js 恶意 HTML 与尖括号', '<script>alert("x")</script>\n</div>', 'javascript');
roundtrip('ts', 'interface A { x: number }\nconst a: A = { x: 1 };\n', 'ts');
roundtrip('jsx', 'const el = <div className="a">{x}</div>;\n', 'jsx');
roundtrip('tsx', 'const el: JSX.Element = <div title="x">{1 + 2}</div>;\n', 'tsx');
roundtrip('json', '{"a": 1, "b": [true, null, "x&y"]}\n', 'json');
roundtrip('html', '<!DOCTYPE html>\n<div class="a" data-x=\'1\'>x &amp; y</div>\n<!-- c -->', 'html');
roundtrip('xml', '<?xml version="1.0"?>\n<root a="b"><child/></root>', 'xml');
roundtrip('css', '/* c */\n.a > .b { color: #ff0000; margin: 1.5em; content: "x"; }\n', 'css');
roundtrip('scss', '$x: 1px; // line\n.a { &:hover { width: $x; } }\n', 'scss');
roundtrip('rust', 'fn main() {\n    let s: &str = "a\\\\b";\n    println!("hi <x> {}", 42);\n}\n', 'rust');
roundtrip('python', 'def f(x):\n    """doc <x>"""\n    # note\n    return x + 1 if x else None\n', 'python');
roundtrip('go', 'package main\n\nimport "fmt"\n\nfunc main() {\n\tfmt.Println(`raw <x>`)\n}\n', 'go');
roundtrip('java', 'public class A {\n    public static void main(String[] args) {\n        int x = 1; // c\n    }\n}\n', 'java');
roundtrip('c', '#include <stdio.h>\nint main(void) { char *s = "a<b"; return 0; }\n', 'c');
roundtrip('cpp', 'std::vector<int> v;\n// c++\nint main() { return sizeof(int); }\n', 'cpp');
roundtrip('bash', '#!/bin/bash\n# note\necho "hi $USER <x>"\nfor i in 1 2; do echo $i; done\n', 'bash');
roundtrip('sh', 'if [ -f "$x" ]; then\n  cat "$x"\nfi\n', 'sh');
roundtrip('powershell', '$x = Get-ChildItem -Path "C:/a"\n# note\nif ($x) { Write-Host $x }\n', 'powershell');
roundtrip('sql', "SELECT a, COUNT(*) FROM t WHERE b = 'x''y' -- note\nAND c > 1;\n", 'sql');
roundtrip('yaml', 'key: value # c\nlist:\n  - 1\n  - "two"\n  - true\n', 'yaml');
roundtrip('markdown', '# 标题\n\n- **粗** *斜* `code`\n\n> 引用\n```js\nvar a = 1;\n```\n[文本](https://x.test)\n', 'markdown');
roundtrip('未知语言回退纯文本', '<div class="x">hi & bye</div>', 'nosuchlang');
roundtrip('缺少语言回退纯文本', 'a < b && c > d', '');
roundtrip('空输入', '', 'js');
roundtrip('只有空白', '  \n\t\n', 'js');
roundtrip('null 输入', '', 'js');

// 详细断言
ok('空输入与空语言', ch.highlightCode('', 'js') === '' && ch.highlightCode('abc', '') === 'abc');
ok('null/undefined 不抛错', ch.highlightCode(null, 'js') === '' && ch.highlightCode(undefined, undefined) === '');
ok('未知语言不含 span', ch.highlightCode('<b>x</b>', 'nope') === '&lt;b&gt;x&lt;/b&gt;');
let out = ch.highlightCode(JS, 'js');
ok('js 产出关键字/字符串/注释/数字 token',
  out.includes('tok-kw') && out.includes('tok-str') && out.includes('tok-com') && out.includes('tok-num'),
  out);
ok('恶意 HTML 不产生可执行标签', !ch.highlightCode('<script>alert(1)</script>', 'js').includes('<script>'));
ok('不抛错：奇怪入参', typeof ch.highlightCode({ a: 1 }, 'js') === 'string' && typeof ch.highlightCode(123, 'unknown') === 'string');

// 只产出允许的 span 类名
const allClasses = new Set();
const langs = ['js', 'json', 'html', 'css', 'rust', 'python', 'go', 'java', 'c', 'bash', 'powershell', 'sql', 'yaml', 'markdown'];
langs.forEach((lang) => {
  const h = ch.highlightCode(JS + '\n#if X\n<tag a="1"/>\nselect * from t -- c\n- item\n', lang);
  (h.match(/class="([^"]+)"/g) || []).forEach((m) => allClasses.add(m));
});
ok('token 类名均为 tok-[a-z]+',
  Array.from(allClasses).every((c) => /^class="tok-[a-z]+"$/.test(c)),
  Array.from(allClasses).join(','));

// 极端输入不抛错
let threw = false;
try {
  ch.highlightCode('/*'.repeat(5000), 'js');
  ch.highlightCode('"'.repeat(5000), 'python');
  ch.highlightCode('<'.repeat(5000), 'html');
  ch.highlightCode('-'.repeat(5000), 'markdown');
} catch (e) {
  threw = true;
  console.error(e);
}
ok('极端输入不抛错', !threw);

console.log('\n' + pass + ' 项通过');
if (process.exitCode) console.error('有用例失败');
