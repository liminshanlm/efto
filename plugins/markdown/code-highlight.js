// 轻量代码块语法高亮（纯函数，无 DOM 依赖）：插件 UI 与 Node 测试共用。
// 先按语言规则切分 token，再把每段文本转义后包进 <span class="tok-*">，
// 任何输入都不抛错；未知语言/空语言直接返回转义后的纯文本，文本往返一致。
(function (root) {
  'use strict';

  function esc(s) {
    return String(s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function words(list) {
    return '\\b(?:' + list.join('|') + ')\\b';
  }

  var RE_BLOCK_C = '\\/\\*[\\s\\S]*?\\*\\/';
  var RE_LINE_SLASH = '\\/\\/[^\\n]*';
  var RE_LINE_HASH = '#[^\\n]*';
  var RE_STR_D = '"(?:\\\\.|[^"\\\\\\n])*"';
  var RE_STR_S = "'(?:\\\\.|[^'\\\\\\n])*'";
  var RE_STR_BT = '`(?:\\\\.|[^`\\\\])*`';
  var RE_NUM = '\\b(?:0[xX][0-9a-fA-F]+|0[bB][01]+|\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?)\\b';
  var RE_CHAR = "'(?:\\\\.|[^'\\\\\\n])'";

  var JS_KW = words([
    'break', 'case', 'catch', 'class', 'const', 'continue', 'debugger', 'default',
    'delete', 'do', 'else', 'export', 'extends', 'finally', 'for', 'from', 'function',
    'get', 'if', 'import', 'in', 'instanceof', 'let', 'new', 'of', 'return', 'set',
    'static', 'super', 'switch', 'this', 'throw', 'try', 'typeof', 'var', 'void',
    'while', 'with', 'yield', 'async', 'await', 'as', 'interface', 'type', 'enum',
    'namespace', 'declare', 'readonly', 'abstract', 'implements', 'private', 'protected',
    'public', 'keyof', 'infer', 'any', 'unknown', 'never', 'number', 'string', 'boolean',
    'object', 'symbol', 'bigint', 'satisfies'
  ]);
  var JS_LIT = words(['true', 'false', 'null', 'undefined', 'NaN', 'Infinity']);

  var JS_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['str', RE_STR_D],
    ['str', RE_STR_S],
    ['str', RE_STR_BT],
    ['num', RE_NUM],
    ['kw', JS_KW],
    ['lit', JS_LIT],
    ['fn', '[A-Za-z_$][\\w$]*(?=\\s*\\()'],
    ['var', '\\$[A-Za-z_$][\\w$]*'],
    ['op', '[+\\-*/%=!<>&|^~?:]+'],
    ['punc', '[{}()\\[\\];,.]']
  ];

  var JSON_RULES = [
    ['str', RE_STR_D],
    ['num', '-?\\b\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?\\b'],
    ['lit', words(['true', 'false', 'null'])],
    ['punc', '[{}\\[\\]:,]']
  ];

  var HTML_RULES = [
    ['com', '<!--[\\s\\S]*?-->'],
    ['tag', '<![A-Za-z][^>]*>'],
    ['tag', '<\\/?[A-Za-z][\\w:-]*'],
    ['attr', '\\b[A-Za-z_:][-A-Za-z0-9_:.]*(?=\\s*=)'],
    ['str', RE_STR_D],
    ['str', RE_STR_S],
    ['punc', '<\\/?|\\/?>']
  ];

  var CSS_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['str', RE_STR_D],
    ['str', RE_STR_S],
    ['num', '#[0-9a-fA-F]{3,8}\\b'],
    ['kw', '@[A-Za-z-]+'],
    ['prop', '[-A-Za-z]+(?=\\s*:)'],
    ['num', '-?\\d+(?:\\.\\d+)?(?:%|px|em|rem|vh|vw|vmin|vmax|s|ms|deg|fr)?'],
    ['lit', words(['important', 'none', 'inherit', 'initial', 'unset', 'auto'])]
  ];

  var RUST_KW = words([
    'as', 'async', 'await', 'break', 'const', 'continue', 'crate', 'dyn', 'else', 'enum',
    'extern', 'fn', 'for', 'if', 'impl', 'in', 'let', 'loop', 'match', 'mod', 'move',
    'mut', 'pub', 'ref', 'return', 'self', 'Self', 'static', 'struct', 'super', 'trait',
    'type', 'unsafe', 'use', 'where', 'while', 'true', 'false'
  ]);
  var RUST_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['str', RE_STR_D],
    ['str', RE_CHAR],
    ['num', RE_NUM],
    ['kw', RUST_KW],
    ['lit', words(['None', 'Some', 'Ok', 'Err'])],
    ['var', "'[A-Za-z_][\\w]*"],
    ['fn', '[A-Za-z_][\\w]*(?=\\s*!?\\()'],
    ['op', '[+\\-*/%=!<>&|^~?:]+'],
    ['punc', '[{}()\\[\\];,.]']
  ];

  var PY_RULES = [
    ['com', RE_LINE_HASH],
    ['str', '"""[\\s\\S]*?"""'],
    ['str', "'''[\\s\\S]*?'''"],
    ['str', RE_STR_D],
    ['str', RE_STR_S],
    ['num', RE_NUM],
    ['kw', words([
      'False', 'None', 'True', 'and', 'as', 'assert', 'async', 'await', 'break', 'class',
      'continue', 'def', 'del', 'elif', 'else', 'except', 'finally', 'for', 'from',
      'global', 'if', 'import', 'in', 'is', 'lambda', 'nonlocal', 'not', 'or', 'pass',
      'raise', 'return', 'try', 'while', 'with', 'yield', 'self'
    ])],
    ['lit', words(['True', 'False', 'None'])],
    ['fn', '@[A-Za-z_][\\w.]*'],
    ['fn', '[A-Za-z_][\\w]*(?=\\s*\\()']
  ];

  var GO_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['str', '`[^`]*`'],
    ['str', RE_STR_D],
    ['str', RE_CHAR],
    ['num', RE_NUM],
    ['kw', words([
      'break', 'case', 'chan', 'const', 'continue', 'default', 'defer', 'else',
      'fallthrough', 'for', 'func', 'go', 'goto', 'if', 'import', 'interface', 'map',
      'package', 'range', 'return', 'select', 'struct', 'switch', 'type', 'var'
    ])],
    ['lit', words(['true', 'false', 'nil', 'iota'])],
    ['fn', '[A-Za-z_][\\w]*(?=\\s*\\()']
  ];

  var JAVA_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['str', RE_STR_D],
    ['str', RE_CHAR],
    ['num', RE_NUM],
    ['kw', words([
      'abstract', 'assert', 'boolean', 'break', 'byte', 'case', 'catch', 'char', 'class',
      'const', 'continue', 'default', 'do', 'double', 'else', 'enum', 'extends', 'final',
      'finally', 'float', 'for', 'goto', 'if', 'implements', 'import', 'instanceof', 'int',
      'interface', 'long', 'native', 'new', 'package', 'private', 'protected', 'public',
      'return', 'short', 'static', 'strictfp', 'super', 'switch', 'synchronized', 'this',
      'throw', 'throws', 'transient', 'try', 'void', 'volatile', 'while', 'var', 'record',
      'sealed', 'permits'
    ])],
    ['lit', words(['true', 'false', 'null'])],
    ['fn', '@[A-Za-z_][\\w.]*'],
    ['fn', '[A-Za-z_$][\\w$]*(?=\\s*\\()']
  ];

  var C_RULES = [
    ['com', RE_BLOCK_C],
    ['com', RE_LINE_SLASH],
    ['kw', '^\\s*#\\s*[A-Za-z][^\\n]*'],
    ['str', RE_STR_D],
    ['str', RE_CHAR],
    ['num', RE_NUM],
    ['kw', words([
      'auto', 'bool', 'break', 'case', 'catch', 'char', 'class', 'const', 'continue',
      'default', 'delete', 'do', 'double', 'else', 'enum', 'explicit', 'extern', 'false',
      'float', 'for', 'friend', 'goto', 'if', 'inline', 'int', 'long', 'mutable',
      'namespace', 'new', 'nullptr', 'operator', 'override', 'private', 'protected',
      'public', 'register', 'return', 'short', 'signed', 'sizeof', 'static', 'struct',
      'switch', 'template', 'this', 'throw', 'true', 'try', 'typedef', 'typename',
      'union', 'unsigned', 'using', 'virtual', 'void', 'volatile', 'while', 'NULL', 'std'
    ])],
    ['fn', '[A-Za-z_][\\w]*(?=\\s*\\()']
  ];

  var BASH_RULES = [
    ['com', RE_LINE_HASH],
    ['str', '"(?:\\\\.|[^"\\\\])*"'],
    ['str', "'[^']*'"],
    ['var', '\\$(?:\\{[^}]*\\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@#?*!$-])'],
    ['kw', words([
      'if', 'then', 'else', 'elif', 'fi', 'for', 'in', 'do', 'done', 'while', 'until',
      'case', 'esac', 'function', 'return', 'exit', 'local', 'export', 'readonly',
      'declare', 'typeset', 'echo', 'cd', 'set', 'unset', 'source', 'trap', 'shift', 'test'
    ])],
    ['num', RE_NUM]
  ];

  var PS_RULES = [
    ['com', '<#[\\s\\S]*?#>'],
    ['com', RE_LINE_HASH],
    ['str', '"(?:`.|[^"`])*"'],
    ['str', "'(?:''|[^'])*'"],
    ['var', '\\$[A-Za-z_][\\w:]*'],
    ['fn', '\\b[A-Za-z]+-[A-Za-z][\\w-]*'],
    ['kw', words([
      'begin', 'break', 'catch', 'class', 'continue', 'data', 'define', 'do', 'dynamicparam',
      'else', 'elseif', 'end', 'enum', 'exit', 'filter', 'finally', 'for', 'foreach',
      'from', 'function', 'if', 'in', 'param', 'process', 'return', 'switch', 'throw',
      'trap', 'try', 'until', 'using', 'var', 'while'
    ])],
    ['lit', words(['true', 'false', 'null'])],
    ['num', RE_NUM]
  ];

  var SQL_KW = words([
    'add', 'all', 'alter', 'and', 'any', 'as', 'asc', 'avg', 'between', 'by', 'case',
    'check', 'column', 'constraint', 'count', 'create', 'default', 'delete', 'desc',
    'distinct', 'drop', 'else', 'end', 'exists', 'foreign', 'from', 'full', 'group',
    'having', 'in', 'index', 'inner', 'insert', 'into', 'is', 'join', 'key', 'left',
    'like', 'limit', 'max', 'min', 'not', 'null', 'offset', 'on', 'or', 'order', 'outer',
    'primary', 'references', 'right', 'select', 'set', 'sum', 'table', 'then', 'union',
    'unique', 'update', 'values', 'view', 'when', 'where'
  ]);
  var SQL_RULES = [
    ['com', '--[^\\n]*'],
    ['com', RE_BLOCK_C],
    ['str', "'(?:''|[^'])*'"],
    ['num', '\\b\\d+(?:\\.\\d+)?\\b'],
    ['kw', SQL_KW],
    ['lit', words(['true', 'false', 'null'])],
    ['fn', '[A-Za-z_][\\w]*(?=\\s*\\()']
  ];

  var YAML_RULES = [
    ['com', RE_LINE_HASH],
    ['str', RE_STR_D],
    ['str', RE_STR_S],
    ['prop', '\\b[A-Za-z0-9_.-]+(?=\\s*:)'],
    ['lit', words(['true', 'false', 'null', 'yes', 'no', 'on', 'off'])],
    ['num', '-?\\b\\d+(?:\\.\\d+)?\\b']
  ];

  var MD_RULES = [
    ['com', '^\\s*(?:`{3,}|~{3,})[^\\n]*'],
    ['heading', '^\\s*#{1,6}[^\\n]*'],
    ['com', '^\\s*(?:> ?)+[^\\n]*'],
    ['str', '`[^`\\n]*`'],
    ['kw', '\\*\\*[^*\\n]+\\*\\*|__[^_\\n]+__'],
    ['str', '!?\\[[^\\]\\n]*\\]\\([^)\\n]*\\)'],
    ['op', '^\\s*(?:[-*_]\\s*){3,}$'],
    ['op', '^\\s*(?:[-*+]|\\d+\\.)\\s'],
    ['str', '\\*[^*\\n]+\\*|_[^_\\n]+_']
  ];

  function langDef(rules, flags) {
    return { rules: rules, flags: flags || 'gm' };
  }

  var LANGS = {
    js: langDef(JS_RULES), javascript: langDef(JS_RULES), jsx: langDef(JS_RULES),
    mjs: langDef(JS_RULES), cjs: langDef(JS_RULES),
    ts: langDef(JS_RULES), typescript: langDef(JS_RULES), tsx: langDef(JS_RULES),
    json: langDef(JSON_RULES),
    html: langDef(HTML_RULES), xml: langDef(HTML_RULES), svg: langDef(HTML_RULES),
    vue: langDef(HTML_RULES),
    css: langDef(CSS_RULES), scss: langDef(CSS_RULES), less: langDef(CSS_RULES),
    sass: langDef(CSS_RULES),
    rust: langDef(RUST_RULES), rs: langDef(RUST_RULES),
    python: langDef(PY_RULES), py: langDef(PY_RULES),
    go: langDef(GO_RULES), golang: langDef(GO_RULES),
    java: langDef(JAVA_RULES),
    c: langDef(C_RULES), h: langDef(C_RULES), cpp: langDef(C_RULES), 'c++': langDef(C_RULES),
    cc: langDef(C_RULES), cxx: langDef(C_RULES), hpp: langDef(C_RULES),
    bash: langDef(BASH_RULES), sh: langDef(BASH_RULES), shell: langDef(BASH_RULES),
    zsh: langDef(BASH_RULES),
    powershell: langDef(PS_RULES), ps1: langDef(PS_RULES), pwsh: langDef(PS_RULES),
    sql: langDef(SQL_RULES, 'gmi'),
    yaml: langDef(YAML_RULES), yml: langDef(YAML_RULES),
    markdown: langDef(MD_RULES), md: langDef(MD_RULES)
  };

  function tokenize(code, def) {
    var combined;
    try {
      combined = new RegExp(
        def.rules
          .map(function (r) {
            return '(' + r[1] + ')';
          })
          .join('|'),
        def.flags
      );
    } catch (e) {
      return esc(code);
    }
    var out = '';
    var last = 0;
    var m;
    while ((m = combined.exec(code)) !== null) {
      if (!m[0].length) {
        combined.lastIndex++;
        continue;
      }
      if (m.index > last) out += esc(code.slice(last, m.index));
      var cls = '';
      for (var i = 0; i < def.rules.length; i++) {
        if (m[i + 1] !== undefined) {
          cls = def.rules[i][0];
          break;
        }
      }
      if (cls) {
        out += '<span class="tok-' + cls + '">' + esc(m[0]) + '</span>';
      } else {
        out += esc(m[0]);
      }
      last = combined.lastIndex;
    }
    out += esc(code.slice(last));
    return out;
  }

  function highlightCode(code, lang) {
    var text;
    try {
      text = code == null ? '' : String(code);
    } catch (e) {
      return '';
    }
    if (!text) return '';
    try {
      var key = lang == null ? '' : String(lang).trim().toLowerCase();
      var def = LANGS[key];
      if (!def) return esc(text);
      return tokenize(text, def);
    } catch (e) {
      return esc(text);
    }
  }

  var api = { highlightCode: highlightCode, escapeHtml: esc };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  root.MarkdownCodeHighlight = api;
})(typeof window !== 'undefined' ? window : globalThis);
