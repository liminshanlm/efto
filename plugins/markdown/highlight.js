// Markdown 源码高亮（纯函数，无 DOM 依赖）：插件 UI 与 Node 测试共用。
// 只做「把标记和内容分开染色」，不改变原文字符，也不解析原始 HTML。
(function (root) {
  'use strict';

  function esc(s) {
    return String(s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function span(cls, text) {
    return '<span class="tok-' + cls + '">' + esc(text) + '</span>';
  }

  // 行内：先占位行内代码（内部不再解析），再处理链接 / 强调，最后回填代码
  function inline(raw) {
    var codes = [];
    var s = String(raw).replace(/`([^`]*)`/g, function (_, code) {
      codes.push(code);
      return '\u0000' + (codes.length - 1) + '\u0000';
    });

    var re = /(!?)\[([^\]]*)\]\(([^)\s]*)\)|\*\*([^*]+)\*\*|~~([^~]+)~~|(^|[^\w*])\*([^*\n]+)\*/g;
    var out = '';
    var last = 0;
    var m;
    while ((m = re.exec(s)) !== null) {
      out += esc(s.slice(last, m.index));
      last = re.lastIndex;
      if (m[2] !== undefined) {
        out += span('mark', m[1] + '[') + inline(m[2]) + span('mark', '](') +
          span('link', m[3]) + span('mark', ')');
      } else if (m[4] !== undefined) {
        out += span('mark', '**') + span('strong', m[4]) + span('mark', '**');
      } else if (m[5] !== undefined) {
        out += span('mark', '~~') + span('del', m[5]) + span('mark', '~~');
      } else {
        out += esc(m[6] || '') + span('mark', '*') + span('em', m[7]) + span('mark', '*');
      }
    }
    out += esc(s.slice(last));

    return out.replace(/\u0000(\d+)\u0000/g, function (_, i) {
      return span('mark', '`') + span('code', codes[+i]) + span('mark', '`');
    });
  }

  // 行级：识别结构标记，把标记与内容分开
  function line(src) {
    var fence = /^( *)(`{3,}|~{3,})(.*)$/.exec(src);
    if (fence) {
      return span('mark', fence[1] + fence[2]) + span('lang', fence[3]);
    }

    if (/^ *([-*_])( *\1){2,} *$/.test(src)) return span('mark', src);

    var head = /^( *)(#{1,6})( +)(.*)$/.exec(src);
    if (head) {
      return esc(head[1]) + span('mark', head[2]) + esc(head[3]) + span('heading', head[4]);
    }

    var quote = /^( *(?:> ?)+)(.*)$/.exec(src);
    if (quote) return span('mark', quote[1]) + inline(quote[2]);

    var task = /^( *(?:[-*+]|\d+\.) +)(\[[ xX]\] +)(.*)$/.exec(src);
    if (task) return span('mark', task[1] + task[2]) + inline(task[3]);

    var item = /^( *(?:[-*+]|\d+\.) +)(.*)$/.exec(src);
    if (item) return span('mark', item[1]) + inline(item[2]);

    if (src.indexOf('|') >= 0) {
      var t = src.trim();
      if (/^\|?[\s:|-]+\|?$/.test(t) && /-{3,}/.test(t)) return span('mark', src);
      return src
        .split('|')
        .map(function (seg, i) {
          return (i ? span('mark', '|') : '') + inline(seg);
        })
        .join('');
    }

    return inline(src);
  }

  // 逐行返回 HTML 片段（围栏状态在行间延续），供按行包 <span class="cline"> 使用
  function highlightLines(src) {
    var text = String(src == null ? '' : src).replace(/\r\n?/g, '\n');
    if (!text) return [];
    var inFence = false;
    return text.split('\n').map(function (l) {
      // 空 span 会让整行高度归零，交给 paintHighlight 统一补零宽空格。
      if (!l) return '';
      if (/^ *(`{3,}|~{3,})/.test(l)) {
        inFence = !inFence;
        return line(l);
      }
      // 围栏内的代码行整行用代码色，便于和正文区分
      if (inFence) return span('block', l);
      return line(l);
    });
  }

  function highlight(src) {
    return highlightLines(src).join('\n');
  }

  var api = {
    highlightMarkdown: highlight,
    highlightLines: highlightLines,
    escapeHtml: esc
  };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  root.MarkdownHighlight = api;
})(typeof window !== 'undefined' ? window : globalThis);
