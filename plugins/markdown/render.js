// Markdown 渲染器（纯函数，无 DOM 依赖）：插件 UI 与 Node 测试共用。
// 覆盖常用 GFM/Obsidian 子集：标题 / 段落 / 嵌套列表与任务 / 嵌套引用 / Alerts /
// Setext / 脚注 / 表格 / 代码围栏 / 分割线 / 链接 / 图片 / 强调 / 高亮 / 行内代码 /
// 自动链接 / 反斜杠转义。安全基线：先转义 HTML 再生成标签，不解析原始 HTML。
(function (root) {
  'use strict';

  function esc(s) {
    return String(s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  // 只放行常规链接协议，javascript:/vbscript:/data: 一律按纯文本处理
  function safeUrl(u) {
    var s = String(u).trim();
    return /^(javascript|vbscript|data):/i.test(s) ? '' : s;
  }

  function getCodeHighlighter() {
    if (root.MarkdownCodeHighlight) return root.MarkdownCodeHighlight;
    if (typeof require === 'function') {
      try {
        return require('./code-highlight.js');
      } catch (e) {
        return null;
      }
    }
    return null;
  }

  function hasOwn(obj, key) {
    return Object.prototype.hasOwnProperty.call(obj, key);
  }

  // 行内格式：输入是原始文本，输出是已转义并带标签的 HTML 片段。
  function inline(raw, ctx) {
    var tokens = [];
    function add(html) {
      tokens.push(html);
      return '\u0001' + (tokens.length - 1) + '\u0001';
    }
    var s = String(raw == null ? '' : raw);

    // 行内代码先占位，内部不再做转义/强调/高亮/链接替换
    s = s.replace(/`([^`]+)`/g, function (_, code) {
      return add('<code>' + esc(code) + '</code>');
    });
    // 反斜杠转义常用 Markdown 标记
    s = s.replace(/\\([\\`*_{}\[\]()#+\-.!~|>])/g, function (_, ch) {
      return add(esc(ch));
    });
    // 自动链接
    s = s.replace(/<((?:https?:\/\/|mailto:)[^\s<>]+)>/gi, function (m, url) {
      var u = safeUrl(url);
      if (!u) return m;
      return add('<a href="' + esc(u) + '" rel="noreferrer noopener">' + esc(url) + '</a>');
    });
    // 脚注引用
    if (ctx && ctx.fnDefs) {
      s = s.replace(/\[\^([^\]\s]+)\]/g, function (m, id) {
        if (!hasOwn(ctx.fnDefs, id)) return m;
        var n = ctx.fnNums[id];
        if (!n) {
          n = ++ctx.fnCount;
          ctx.fnNums[id] = n;
          ctx.fnUsed.push(id);
        }
        return add(
          '<sup class="fn-ref" id="fnref-' + n + '"><a href="#fn-' + n + '">' + n + '</a></sup>'
        );
      });
    }

    s = esc(s);

    s = s.replace(/!\[([^\]]*)\]\(([^)\s]+)\)/g, function (_, alt, src) {
      var u = safeUrl(src);
      return u ? '<img src="' + u + '" alt="' + alt + '" loading="lazy">' : alt;
    });
    s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, function (_, text, href) {
      var u = safeUrl(href);
      return u ? '<a href="' + u + '" rel="noreferrer noopener">' + text + '</a>' : text;
    });
    s = s.replace(/==([^=\n]+)==/g, '<mark>$1</mark>');
    s = s.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
    s = s.replace(/(^|[^*])\*([^*\n]+)\*/g, '$1<em>$2</em>');
    s = s.replace(/~~([^~]+)~~/g, '<del>$1</del>');
    s = s.replace(/\u0001(\d+)\u0001/g, function (_, i) {
      return hasOwn(tokens, +i) ? tokens[+i] : '';
    });
    return s;
  }

  function isHr(line) {
    return /^ {0,3}([-*_])( *\1){2,} *$/.test(line);
  }

  function isList(line) {
    return /^ {0,3}([-*+]|\d+\.)\s+/.test(line);
  }

  function isTableSep(line) {
    var t = line.trim();
    if (!t || !/^[|:\- ]+$/.test(t)) return false;
    return /-{3,}/.test(t);
  }

  function isBlockStart(line) {
    return (
      /^ {0,3}(`{3,}|~{3,})/.test(line) ||
      /^ {0,3}#{1,6}\s+/.test(line) ||
      /^ {0,3}>/.test(line) ||
      isHr(line) ||
      isList(line)
    );
  }

  // 表格行切分：支持 \| 转义与行内代码中的 |；首尾竖线不产生空列。
  function splitRow(line) {
    var s = String(line).trim();
    var cells = [];
    var cur = '';
    var inCode = false;
    var escaped = false;
    var firstDelim = false;
    var lastDelim = false;
    for (var i = 0; i < s.length; i++) {
      var ch = s.charAt(i);
      if (escaped) {
        if (ch === '|') cur += '|';
        else cur += '\\' + ch;
        escaped = false;
        lastDelim = false;
        continue;
      }
      if (ch === '\\') {
        escaped = true;
        continue;
      }
      if (ch === '`') {
        inCode = !inCode;
        cur += ch;
        lastDelim = false;
        continue;
      }
      if (ch === '|' && !inCode) {
        cells.push(cur);
        cur = '';
        if (cells.length === 1) firstDelim = true;
        lastDelim = true;
        continue;
      }
      cur += ch;
      lastDelim = false;
    }
    if (escaped) cur += '\\';
    cells.push(cur);
    if (firstDelim && cells.length && cells[0] === '') cells.shift();
    if (lastDelim && cells.length && cells[cells.length - 1] === '') cells.pop();
    return cells.map(function (c) {
      return c.trim();
    });
  }

  function alignOf(cell) {
    var l = cell.charAt(0) === ':';
    var r = cell.charAt(cell.length - 1) === ':';
    if (l && r) return 'center';
    if (r) return 'right';
    if (l) return 'left';
    return '';
  }

  function parseTable(lines, start, ctx) {
    var header = splitRow(lines[start]);
    var align = splitRow(lines[start + 1]).map(alignOf);
    var rows = [];
    var i = start + 2;
    while (i < lines.length && lines[i].trim() && lines[i].indexOf('|') >= 0) {
      rows.push(splitRow(lines[i]));
      i++;
    }
    var html = '<table><thead><tr>';
    header.forEach(function (c, idx) {
      html += styleCell('th', align[idx]) + inline(c, ctx) + '</th>';
    });
    html += '</tr></thead><tbody>';
    rows.forEach(function (row) {
      html += '<tr>';
      for (var k = 0; k < header.length; k++) {
        html += styleCell('td', align[k]) + inline(row[k] || '', ctx) + '</td>';
      }
      html += '</tr>';
    });
    return { html: html + '</tbody></table>', next: i };
  }

  function styleCell(tag, align) {
    return '<' + tag + (align ? ' style="text-align:' + align + '"' : '') + '>';
  }

  function indentOf(line) {
    var m = /^ */.exec(line);
    return m ? m[0].length : 0;
  }

  function listMarker(line) {
    var m = /^( *)([-*+]|\d+\.)\s+(.*)$/.exec(line);
    if (!m) return null;
    return {
      indent: m[1].length,
      marker: m[2],
      ordered: /^\d+\.$/.test(m[2]),
      body: m[3]
    };
  }

  function parseListAt(lines, start, baseIndent, ctx, depth) {
    depth = depth || 0;
    var first = listMarker(lines[start]);
    var ordered = first ? first.ordered : false;
    var items = [];
    var i = start;
    while (i < lines.length) {
      var m = listMarker(lines[i]);
      if (!m) break;
      if (m.indent !== baseIndent) break;
      if (m.ordered !== ordered) break;
      var textLines = [m.body];
      var childHtml = '';
      i++;
      while (i < lines.length) {
        var raw = lines[i];
        if (!raw.trim()) {
          var j = i + 1;
          while (j < lines.length && !lines[j].trim()) j++;
          if (j < lines.length && indentOf(lines[j]) > baseIndent) {
            textLines.push('');
            i++;
            continue;
          }
          break;
        }
        var lm = listMarker(raw);
        var ind = indentOf(raw);
        if (lm && lm.indent === baseIndent) break;
        if (lm && lm.indent > baseIndent) {
          if (depth >= 32) {
            var cutDeep = Math.min(ind, baseIndent + 2);
            textLines.push(raw.slice(cutDeep));
            i++;
            continue;
          }
          var nested = parseListAt(lines, i, lm.indent, ctx, depth + 1);
          childHtml += nested.html;
          i = nested.next;
          continue;
        }
        if (ind > baseIndent) {
          var cut = Math.min(ind, baseIndent + 2);
          textLines.push(raw.slice(cut));
          i++;
          continue;
        }
        break;
      }
      var fullText = textLines.join('\n').replace(/\n+$/, '');
      var task = /^\[([ xX])\]\s+([\s\S]*)$/.exec(fullText);
      var bodyHtml;
      var li;
      if (task) {
        var checked = task[1].toLowerCase() === 'x' ? ' checked' : '';
        bodyHtml = inline(task[2], ctx).replace(/\n/g, '<br>');
        li =
          '<li class="task"><input type="checkbox" disabled' +
          checked +
          '> ' +
          bodyHtml +
          childHtml +
          '</li>';
      } else {
        bodyHtml = inline(fullText, ctx).replace(/\n/g, '<br>');
        li = '<li>' + bodyHtml + childHtml + '</li>';
      }
      items.push(li);
    }
    var tag = ordered ? 'ol' : 'ul';
    return { html: '<' + tag + '>' + items.join('') + '</' + tag + '>', next: i };
  }

  function renderCode(lang, code, opt) {
    var body;
    var highlighter = opt.codeHighlight ? getCodeHighlighter() : null;
    if (opt.codeHighlight && highlighter && code.length <= 100 * 1024) {
      try {
        body = highlighter.highlightCode(code, lang);
      } catch (e) {
        body = esc(code);
      }
    } else {
      body = esc(code);
    }
    var cls = lang ? ' class="language-' + esc(lang) + '"' : '';
    var pre = '<pre><code' + cls + '>' + body + '</code></pre>';
    if (!opt.decorate) return pre;
    return (
      '<div class="code-block" data-lang="' +
      esc(lang || '') +
      '"><div class="code-head"><span class="code-lang">' +
      esc(lang || 'text') +
      '</span><button class="code-copy" type="button" data-copy-code>复制</button></div>' +
      pre +
      '</div>'
    );
  }

  function plainText(raw) {
    return String(raw)
      .replace(/`([^`]*)`/g, '$1')
      .replace(/!\[([^\]]*)\]\([^)\s]*\)/g, '$1')
      .replace(/\[([^\]]*)\]\([^)\s]*\)/g, '$1')
      .replace(/[*_~]/g, '')
      .replace(/==/g, '')
      .replace(/\\([\\`*_{}\[\]()#+\-.!~|>])/g, '$1')
      .trim();
  }

  function makeSlug(text, ctx) {
    var base;
    try {
      base = String(text)
        .toLowerCase()
        .replace(/[^\p{L}\p{N}\s_-]+/gu, '')
        .trim()
        .replace(/\s+/g, '-');
    } catch (e) {
      base = String(text)
        .toLowerCase()
        .replace(/[^a-z0-9\u4e00-\u9fff\s_-]+/g, '')
        .trim()
        .replace(/\s+/g, '-');
    }
    if (!base) {
      do {
        ctx.sectionN++;
        base = 'section-' + ctx.sectionN;
      } while (hasOwn(ctx.usedSlugs, base));
    }
    var slug = base;
    if (hasOwn(ctx.usedSlugs, slug)) {
      var n = 1;
      while (hasOwn(ctx.usedSlugs, base + '-' + n)) n++;
      slug = base + '-' + n;
    }
    ctx.usedSlugs[slug] = true;
    return slug;
  }

  function headingHtml(level, raw, opt, ctx) {
    var attrs = '';
    if (opt.anchors) {
      attrs = ' id="' + esc(makeSlug(plainText(raw), ctx)) + '"';
    }
    return '<h' + level + attrs + '>' + inline(raw, ctx) + '</h' + level + '>';
  }

  function renderLines(lines, opt, ctx, map, depth) {
    depth = depth || 0;
    var out = [];
    var i = 0;
    // lineMap：给每个顶层块标上它在源码里的起始行号（1 起），供编辑模式左右滚动联动换算
    function push(html, start) {
      out.push(map ? html.replace(/^<([a-z0-9]+)/, '<$1 data-line="' + (start + 1) + '"') : html);
    }
    while (i < lines.length) {
      var line = lines[i];
      if (!line.trim()) {
        i++;
        continue;
      }

      var fence = /^ {0,3}(`{3,}|~{3,})\s*(.*)$/.exec(line);
      if (fence) {
        var start = i;
        var fenceChar = fence[1].charAt(0);
        var fenceLen = fence[1].length;
        var info = fence[2].trim();
        var lang = info ? info.split(/\s+/)[0] : '';
        var buf = [];
        i++;
        var closeRe = new RegExp(
          '^ {0,3}' + (fenceChar === '`' ? '`' : '~') + '{' + fenceLen + ',}\\s*$'
        );
        while (i < lines.length && !closeRe.test(lines[i])) {
          buf.push(lines[i]);
          i++;
        }
        if (i < lines.length) i++;
        push(renderCode(lang, buf.join('\n'), opt), start);
        continue;
      }

      if (isHr(line)) {
        push('<hr>', i);
        i++;
        continue;
      }

      var h = /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
      if (h) {
        var lv = h[1].length;
        push(headingHtml(lv, h[2], opt, ctx), i);
        i++;
        continue;
      }

      if (/^ {0,3}>/.test(line)) {
        var qStart = i;
        var quote = [];
        while (i < lines.length && /^ {0,3}>/.test(lines[i])) {
          quote.push(lines[i].replace(/^ {0,3}> ?/, ''));
          i++;
        }
        var alertType = '';
        if (quote.length) {
          var am = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*$/i.exec(quote[0].trim());
          if (am) {
            alertType = am[1].toLowerCase();
            quote.shift();
          }
        }
        var innerHtml;
        if (depth >= 32) {
          innerHtml = '<p>' + inline(quote.join('\n'), ctx).replace(/\n/g, '<br>') + '</p>';
        } else {
          innerHtml = renderLines(quote, opt, ctx, false, depth + 1).join('\n');
        }
        if (alertType) {
          var titles = {
            note: 'Note',
            tip: 'Tip',
            important: 'Important',
            warning: 'Warning',
            caution: 'Caution'
          };
          push(
            '<blockquote class="alert alert-' +
              alertType +
              '"><p class="alert-title">' +
              titles[alertType] +
              '</p>' +
              innerHtml +
              '</blockquote>',
            qStart
          );
        } else {
          push('<blockquote>' + innerHtml + '</blockquote>', qStart);
        }
        continue;
      }

      if (line.indexOf('|') >= 0 && i + 1 < lines.length && isTableSep(lines[i + 1])) {
        var tStart = i;
        var table = parseTable(lines, i, ctx);
        push(table.html, tStart);
        i = table.next;
        continue;
      }

      if (isList(line)) {
        var lStart = i;
        var lm0 = listMarker(line);
        var list = parseListAt(lines, i, lm0 ? lm0.indent : 0, ctx, 0);
        push(list.html, lStart);
        i = list.next;
        continue;
      }

      var pStart = i;
      var para = [];
      var setextLvl = 0;
      while (i < lines.length) {
        var ln = lines[i];
        if (!ln.trim()) break;
        if (para.length) {
          var sx = /^ {0,3}(=+|-+)\s*$/.exec(ln);
          if (sx) {
            setextLvl = sx[1].charAt(0) === '=' ? 1 : 2;
            i++;
            break;
          }
        }
        if (isBlockStart(ln)) break;
        para.push(ln.trim());
        i++;
      }
      if (!para.length) {
        // 理论到不了这里；兜底消费一行，避免任何情况下死循环
        para.push(lines[i].trim());
        i++;
      }
      if (setextLvl) {
        push(headingHtml(setextLvl, para.join('\n'), opt, ctx), pStart);
      } else {
        push('<p>' + inline(para.join('\n'), ctx).replace(/\n/g, '<br>') + '</p>', pStart);
      }
    }
    return out;
  }

  // ---------- YAML Front Matter ----------
  // 文档以 --- 开头且后面有闭合的 --- / ... 行时按 Front Matter 解析，渲染成元信息卡片；
  // 只支持常见写法（标量、引号、块标量、行内/块列表、一层嵌套映射）；遇到无法识别的行
  // 降级为原文代码块，不丢内容。

  function detectFrontmatter(lines) {
    if (!lines.length) return null;
    var first = lines[0].replace(/^\uFEFF/, '');
    if (!/^---[ \t]*$/.test(first)) return null;
    for (var j = 1; j < lines.length; j++) {
      if (/^(---|\.\.\.)[ \t]*$/.test(lines[j])) {
        return { start: 0, end: j, body: lines.slice(1, j) };
      }
    }
    return null;
  }

  function yamlIndent(line) {
    var m = /^[ \t]*/.exec(line);
    return m ? m[0].length : 0;
  }

  function yamlDedent(lines) {
    var min = Infinity;
    for (var k = 0; k < lines.length; k++) {
      if (lines[k].trim()) min = Math.min(min, yamlIndent(lines[k]));
    }
    if (min === Infinity) min = 0;
    var out = [];
    for (var j = 0; j < lines.length; j++) out.push(lines[j].slice(min));
    return out;
  }

  function yamlLeadingQuote(s) {
    var c = String(s).trim().charAt(0);
    return c === '"' || c === "'" ? c : '';
  }

  // 返回引号闭合位置下标，未闭合返回 -1；双引号跳过转义，单引号跳过 '' 转义
  function yamlQuoteEnd(s, q) {
    for (var k = 1; k < s.length; k++) {
      var ch = s.charAt(k);
      if (q === '"' && ch === '\\') {
        k++;
        continue;
      }
      if (ch === q) {
        if (q === "'" && s.charAt(k + 1) === "'") {
          k++;
          continue;
        }
        return k;
      }
    }
    return -1;
  }

  function yamlUnquote(v) {
    var s = String(v).trim();
    if (s.length >= 2 && s.charAt(0) === '"' && s.charAt(s.length - 1) === '"') {
      return s.slice(1, -1).replace(/\\(u[0-9a-fA-F]{4}|["\\\/bfnrt])/g, function (_, c) {
        if (c.charAt(0) === 'u') return String.fromCharCode(parseInt(c.slice(1), 16));
        return { '"': '"', '\\': '\\', '/': '/', b: '\b', f: '\f', n: '\n', r: '\r', t: '\t' }[c];
      });
    }
    if (s.length >= 2 && s.charAt(0) === "'" && s.charAt(s.length - 1) === "'") {
      return s.slice(1, -1).replace(/''/g, "'");
    }
    return s;
  }

  function yamlStripComment(s) {
    if (yamlLeadingQuote(s)) return String(s).trim();
    return String(s).replace(/[ \t]+#.*$/, '').trim();
  }

  function yamlFlowList(text) {
    var inner = String(text).trim();
    if (inner.charAt(0) === '[') inner = inner.slice(1);
    if (inner.charAt(inner.length - 1) === ']') inner = inner.slice(0, -1);
    var items = [];
    var cur = '';
    var quote = '';
    var depth = 0;
    for (var k = 0; k < inner.length; k++) {
      var ch = inner.charAt(k);
      if (quote) {
        cur += ch;
        if (quote === '"' && ch === '\\' && k + 1 < inner.length) {
          cur += inner.charAt(++k);
          continue;
        }
        if (ch === quote) {
          if (quote === "'" && inner.charAt(k + 1) === "'") {
            cur += inner.charAt(++k);
            continue;
          }
          quote = '';
        }
        continue;
      }
      if (ch === '"' || ch === "'") {
        quote = ch;
        cur += ch;
        continue;
      }
      if (ch === '[' || ch === '{') {
        depth++;
        cur += ch;
        continue;
      }
      if (ch === ']' || ch === '}') {
        depth = Math.max(0, depth - 1);
        cur += ch;
        continue;
      }
      if (ch === ',' && depth === 0) {
        if (cur.trim()) items.push(yamlUnquote(cur));
        cur = '';
        continue;
      }
      cur += ch;
    }
    if (cur.trim()) items.push(yamlUnquote(cur));
    return items;
  }

  function yamlBlockScalar(style, indLines) {
    var lines = yamlDedent(indLines);
    while (lines.length && !lines[lines.length - 1].trim()) lines.pop();
    if (style === '>') {
      var out = [];
      var prevBlank = true;
      for (var k = 0; k < lines.length; k++) {
        var t = lines[k].trim();
        if (!t) {
          out.push('\n');
          prevBlank = true;
          continue;
        }
        if (!prevBlank) out.push(' ');
        out.push(t);
        prevBlank = false;
      }
      return out.join('').replace(/\n+/g, '\n').trim();
    }
    return lines.join('\n');
  }

  function parseYamlList(indLines) {
    var lines = yamlDedent(indLines);
    var items = [];
    var cur = null;
    for (var k = 0; k < lines.length; k++) {
      var ln = lines[k];
      if (!ln.trim() || /^\s*#/.test(ln)) continue;
      var m = /^[ \t]*-(?:[ \t]+(.*)|[ \t]*)$/.exec(ln);
      if (m) {
        if (cur !== null) items.push(yamlUnquote(yamlStripComment(cur)));
        cur = m[1] == null ? '' : m[1];
      } else if (cur !== null) {
        cur += (cur ? ' ' : '') + ln.trim();
      } else {
        return null;
      }
    }
    if (cur !== null) items.push(yamlUnquote(yamlStripComment(cur)));
    return items;
  }

  function parseYamlBody(bodyLines) {
    var entries = [];
    var i = 0;
    var n = bodyLines.length;
    while (i < n) {
      var raw = bodyLines[i];
      if (!raw.trim() || /^\s*#/.test(raw)) {
        i++;
        continue;
      }
      if (/^[ \t]/.test(raw) || /^-[ \t]/.test(raw)) return null;
      var m = /^([^\s:#][^:]*?)\s*:(?:[ \t]+(.*))?$/.exec(raw);
      if (!m) return null;
      var key = yamlUnquote(m[1]);
      if (!key) return null;
      var rest = m[2] == null ? '' : m[2];
      var trimmedRest = rest.trim();
      i++;

      // 收集当前键名下的缩进续行（含中间空行，末尾空行丢弃）
      var ind = [];
      while (i < n) {
        var ln = bodyLines[i];
        if (!ln.trim()) {
          ind.push(ln);
          i++;
          continue;
        }
        if (/^[ \t]/.test(ln)) {
          ind.push(ln);
          i++;
          continue;
        }
        break;
      }
      while (ind.length && !ind[ind.length - 1].trim()) ind.pop();

      var entry = { key: key, kind: 'string', value: '', items: null, children: null };

      if (!trimmedRest || /^#/.test(trimmedRest)) {
        if (!ind.length) {
          entry.kind = 'empty';
        } else {
          var firstInd = '';
          for (var a = 0; a < ind.length; a++) {
            if (ind[a].trim()) {
              firstInd = ind[a].trim();
              break;
            }
          }
          if (/^-(\s|$)/.test(firstInd)) {
            var items = parseYamlList(ind);
            if (!items) return null;
            entry.kind = 'list';
            entry.items = items;
          } else {
            var sub = parseYamlBody(yamlDedent(ind));
            if (sub && sub.length) {
              entry.kind = 'nested';
              entry.children = sub;
            } else {
              entry.kind = 'block';
              entry.value = yamlDedent(ind).join('\n').replace(/\s+$/, '');
            }
          }
        }
      } else if (/^[|>][+-]?[0-9]?[+-]?$/.test(trimmedRest)) {
        entry.kind = 'block';
        entry.value = yamlBlockScalar(trimmedRest.charAt(0), ind);
      } else if (trimmedRest.charAt(0) === '[') {
        var flow = trimmedRest;
        if (flow.charAt(flow.length - 1) !== ']') {
          for (var b = 0; b < ind.length && flow.charAt(flow.length - 1) !== ']'; b++) {
            var part = ind[b].trim();
            if (part) flow += ' ' + part;
          }
        }
        if (flow.charAt(flow.length - 1) === ']') {
          entry.kind = 'list';
          entry.items = yamlFlowList(flow);
        } else {
          entry.value = yamlStripComment(trimmedRest);
        }
      } else {
        var q = yamlLeadingQuote(trimmedRest);
        if (q && yamlQuoteEnd(trimmedRest, q) < 0) {
          var full = trimmedRest;
          for (var c = 0; c < ind.length; c++) {
            var join = ind[c].trim();
            full += join ? ' ' + join : '\n';
            if (yamlQuoteEnd(full, q) >= 0) break;
          }
          var endIdx = yamlQuoteEnd(full, q);
          entry.value = yamlUnquote(endIdx >= 0 ? full.slice(0, endIdx + 1) : full);
        } else if (q) {
          var qi = yamlQuoteEnd(trimmedRest, q);
          entry.value = yamlUnquote(qi >= 0 ? trimmedRest.slice(0, qi + 1) : trimmedRest);
        } else {
          var val = yamlStripComment(trimmedRest);
          for (var d = 0; d < ind.length; d++) {
            var cont = yamlStripComment(ind[d]);
            if (cont) val += ' ' + cont;
            else val += '\n';
          }
          entry.value = val.trim();
        }
      }
      entries.push(entry);
    }
    return entries.length ? entries : null;
  }

  function fmValueHtml(entry) {
    if (entry.kind === 'list') {
      var tags = [];
      for (var k = 0; k < entry.items.length; k++) {
        tags.push('<span class="fm-tag">' + esc(entry.items[k]) + '</span>');
      }
      return tags.length
        ? '<div class="fm-tags">' + tags.join('') + '</div>'
        : '<span class="fm-empty">—</span>';
    }
    if (entry.kind === 'nested') {
      var sub = [];
      for (var s = 0; s < entry.children.length; s++) {
        var child = entry.children[s];
        sub.push(
          '<div class="fm-sub"><span class="fm-sub-key">' +
            esc(child.key) +
            '</span><div class="fm-sub-val">' +
            fmValueHtml(child) +
            '</div></div>'
        );
      }
      return '<div class="fm-nested">' + sub.join('') + '</div>';
    }
    if (entry.kind === 'block') {
      return '<div class="fm-block">' + esc(entry.value) + '</div>';
    }
    if (entry.kind === 'empty' || entry.value === '') {
      return '<span class="fm-empty">—</span>';
    }
    return '<span class="fm-str">' + esc(entry.value).replace(/\n/g, '<br>') + '</span>';
  }

  function renderFrontmatter(block, map) {
    var body = block.body;
    var hasContent = false;
    for (var k = 0; k < body.length; k++) {
      if (body[k].trim() && !/^\s*#/.test(body[k])) {
        hasContent = true;
        break;
      }
    }
    if (!hasContent) return '';
    var entries = parseYamlBody(body);
    var head =
      '<div class="fm-head"><span class="fm-badge">YAML</span>' +
      '<span class="fm-label">Front Matter</span></div>';
    var inner;
    if (entries && entries.length) {
      var rows = [];
      for (var r = 0; r < entries.length; r++) {
        var e = entries[r];
        rows.push(
          '<div class="fm-row"><dt>' + esc(e.key) + '</dt><dd>' + fmValueHtml(e) + '</dd></div>'
        );
      }
      inner = head + '<dl class="fm-list">' + rows.join('') + '</dl>';
    } else {
      inner = head + '<pre class="fm-raw"><code>' + esc(body.join('\n')) + '</code></pre>';
    }
    var cls = entries && entries.length ? 'frontmatter' : 'frontmatter fm-fallback';
    return (
      '<section class="' + cls + '"' + (map ? ' data-line="' + (block.start + 1) + '"' : '') + '>' +
      inner +
      '</section>'
    );
  }

  function render(src, opts) {
    opts = opts || {};
    var map = !!opts.lineMap;
    var opt = {
      anchors: !!opts.anchors,
      codeHighlight: !!opts.codeHighlight,
      decorate: !!opts.decorate
    };
    var lines = String(src == null ? '' : src)
      .replace(/\r\n?/g, '\n')
      .split('\n');
    var fmBlock = detectFrontmatter(lines);
    var fmHtml = '';
    if (fmBlock) {
      fmHtml = renderFrontmatter(fmBlock, map);
      for (var f = fmBlock.start; f <= fmBlock.end; f++) lines[f] = '';
    }
    var ctx = {
      fnDefs: {},
      fnFirstLine: {},
      fnNums: {},
      fnUsed: [],
      fnCount: 0,
      usedSlugs: {},
      sectionN: 0
    };

    // 脚注定义先从原位移出，文末统一渲染
    for (var i = 0; i < lines.length; i++) {
      var m = /^ {0,3}\[\^([^\]\s]+)\]:[ \t]*(.*)$/.exec(lines[i]);
      if (!m) continue;
      var id = m[1];
      if (!hasOwn(ctx.fnDefs, id)) {
        ctx.fnDefs[id] = m[2];
        ctx.fnFirstLine[id] = i;
        lines[i] = '';
        var j = i + 1;
        while (j < lines.length) {
          if (/^(?: {2,}|\t)/.test(lines[j]) && lines[j].trim()) {
            ctx.fnDefs[id] += '\n' + lines[j].trim();
            lines[j] = '';
            j++;
          } else if (!lines[j].trim()) {
            var k = j + 1;
            while (k < lines.length && !lines[k].trim()) k++;
            if (k < lines.length && /^(?: {2,}|\t)/.test(lines[k])) {
              ctx.fnDefs[id] += '\n';
              lines[j] = '';
              j++;
            } else {
              break;
            }
          } else {
            break;
          }
        }
      } else {
        lines[i] = '';
      }
    }

    var out = renderLines(lines, opt, ctx, map);
    if (fmHtml) out.unshift(fmHtml);
    if (ctx.fnUsed.length) {
      var sec = '<section class="footnotes"><ol>';
      var ids = ctx.fnUsed.slice();
      for (var q = 0; q < ids.length; q++) {
        var fid = ids[q];
        var num = ctx.fnNums[fid];
        var body = inline(ctx.fnDefs[fid], ctx).replace(/\n/g, '<br>');
        sec +=
          '<li id="fn-' +
          num +
          '">' +
          body +
          ' <a class="fn-back" href="#fnref-' +
          num +
          '" aria-label="返回正文">↩</a></li>';
      }
      sec += '</ol></section>';
      if (map) {
        var startLine = hasOwn(ctx.fnFirstLine, ids[0]) ? ctx.fnFirstLine[ids[0]] : 0;
        sec = sec.replace(/^<([a-z0-9]+)/, '<$1 data-line="' + (startLine + 1) + '"');
      }
      out.push(sec);
    }
    return out.join('\n');
  }

  var api = { renderMarkdown: render, escapeHtml: esc };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  root.MarkdownRender = api;
})(typeof window !== 'undefined' ? window : globalThis);
