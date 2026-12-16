// 编辑辅助纯函数（无 DOM 依赖）：列表回车续行、Tab / Shift+Tab 缩进。
// 返回 null 表示不接管（交给浏览器默认行为）；否则返回新的文本与选区，
// 并带 from/to/insert 便于 UI 用 replaceSelection 保留撤销栈。
(function (root) {
  'use strict';

  function lineStartOf(text, pos) {
    var i = text.lastIndexOf('\n', pos - 1);
    return i < 0 ? 0 : i + 1;
  }

  function lineEndOf(text, pos) {
    var i = text.indexOf('\n', pos);
    return i < 0 ? text.length : i;
  }

  function parseItemLine(line) {
    var indentM = /^[ \t]*/.exec(line);
    var indent = indentM ? indentM[0] : '';
    var rest = line.slice(indent.length);
    var task = /^([-*+]|\d+\.)(\s+)\[([ xX])\](\s*)(.*)$/.exec(rest);
    if (task) {
      return {
        kind: 'task',
        indent: indent,
        marker: task[1],
        spaces: task[2],
        body: task[5],
        prefixLen: indent.length + task[1].length + task[2].length + 3 + task[4].length
      };
    }
    var item = /^([-*+]|\d+\.)(\s+)(.*)$/.exec(rest);
    if (item) {
      var ordered = /^\d+\.$/.test(item[1]);
      return {
        kind: ordered ? 'ordered' : 'bullet',
        indent: indent,
        marker: item[1],
        spaces: item[2],
        body: item[3],
        prefixLen: indent.length + item[1].length + item[2].length
      };
    }
    return null;
  }

  // 回车：在列表项行尾续同类前缀；空列表项清除前缀退出列表。
  function handleEnter(value, start, end) {
    if (typeof value !== 'string') return null;
    if (start !== end) return null;
    var ls = lineStartOf(value, start);
    var le = lineEndOf(value, start);
    if (start !== le) return null;
    var line = value.slice(ls, le);
    var info = parseItemLine(line);
    if (!info) return null;

    if (!info.body.trim()) {
      var removeFrom = ls + info.indent.length;
      var removeTo = Math.min(le, ls + info.prefixLen);
      var next = value.slice(0, removeFrom) + value.slice(removeTo);
      var caret = removeFrom;
      return {
        value: next,
        start: caret,
        end: caret,
        from: removeFrom,
        to: removeTo,
        insert: ''
      };
    }

    var prefix;
    if (info.kind === 'task') {
      prefix = info.indent + info.marker + info.spaces + '[ ] ';
    } else if (info.kind === 'ordered') {
      var n = parseInt(info.marker, 10);
      if (!isFinite(n) || n < 0) n = 0;
      prefix = info.indent + (n + 1) + '.' + info.spaces;
    } else {
      prefix = info.indent + info.marker + info.spaces;
    }
    var insert = '\n' + prefix;
    var value2 = value.slice(0, start) + insert + value.slice(end);
    var c2 = start + insert.length;
    return {
      value: value2,
      start: c2,
      end: c2,
      from: start,
      to: end,
      insert: insert
    };
  }

  // Tab / Shift+Tab：选区按整行缩进 2 空格或反缩进最多 2 空格；
  // 无选区时 Tab 在光标处插 2 空格，Shift+Tab 反缩进当前行（无缩进不改内容）。
  function handleTab(value, start, end, shift) {
    if (typeof value !== 'string') return null;
    shift = !!shift;
    if (start > end) {
      var t = start;
      start = end;
      end = t;
    }
    if (start === end) {
      if (!shift) {
        var ins = '  ';
        var v0 = value.slice(0, start) + ins + value.slice(end);
        return {
          value: v0,
          start: start + 2,
          end: start + 2,
          from: start,
          to: end,
          insert: ins
        };
      }
      var ls = lineStartOf(value, start);
      var le = lineEndOf(value, start);
      var line = value.slice(ls, le);
      var lead = /^( {1,2})/.exec(line);
      if (!lead) {
        return { value: value, start: start, end: end, from: start, to: start, insert: '' };
      }
      var cut = lead[1].length;
      var v1 = value.slice(0, ls) + value.slice(ls + cut);
      var caret = Math.max(ls, start - cut);
      return {
        value: v1,
        start: caret,
        end: caret,
        from: ls,
        to: ls + cut,
        insert: ''
      };
    }

    var firstStart = lineStartOf(value, start);
    var lastEnd;
    if (value.charAt(end - 1) === '\n') lastEnd = end - 1;
    else lastEnd = lineEndOf(value, end);
    var block = value.slice(firstStart, lastEnd);
    var lines = block.split('\n');
    var outLines = [];
    var changed = false;
    for (var i = 0; i < lines.length; i++) {
      var ln = lines[i];
      if (!shift) {
        outLines.push('  ' + ln);
        changed = true;
      } else {
        var m = /^ {1,2}/.exec(ln);
        if (m) {
          outLines.push(ln.slice(m[0].length));
          changed = true;
        } else {
          outLines.push(ln);
        }
      }
    }
    var newBlock = outLines.join('\n');
    if (!changed) {
      return {
        value: value,
        start: start,
        end: end,
        from: firstStart,
        to: lastEnd,
        insert: block
      };
    }
    var v2 = value.slice(0, firstStart) + newBlock + value.slice(lastEnd);
    return {
      value: v2,
      start: firstStart,
      end: firstStart + newBlock.length,
      from: firstStart,
      to: lastEnd,
      insert: newBlock
    };
  }

  var api = { handleEnter: handleEnter, handleTab: handleTab };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  root.MarkdownEditorOps = api;
})(typeof window !== 'undefined' ? window : globalThis);
