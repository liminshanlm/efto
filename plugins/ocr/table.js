// ocr/table.js —— 离线 OCR 文本框聚类与 TSV / CSV 输出。
// 零依赖纯函数：Node 里 require 用于单测，插件 UI 里挂到 window.OcrTable 供「复制为 CSV」使用。
//
// item 形态：{ box: { x, y, w, h }, text, score? }，坐标为原图像素。
(function (root, factory) {
  'use strict';
  if (typeof module === 'object' && module.exports) {
    module.exports = factory();
  } else {
    root.OcrTable = factory();
  }
})(typeof self !== 'undefined' ? self : this, function () {
  'use strict';

  function median(values) {
    if (!values.length) return 0;
    var sorted = values.slice().sort(function (a, b) { return a - b; });
    var mid = Math.floor(sorted.length / 2);
    return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  }

  function centerX(item) {
    return item.box.x + item.box.w / 2;
  }

  function centerY(item) {
    return item.box.y + item.box.h / 2;
  }

  function textOf(item) {
    return item && item.text != null ? String(item.text) : '';
  }

  // 连续空行压缩为一行，并去掉首尾空行。
  function collapseBlankLines(text) {
    var lines = String(text == null ? '' : text).split(/\r?\n/);
    var out = [];
    var prevBlank = false;
    for (var i = 0; i < lines.length; i++) {
      var blank = lines[i].trim() === '';
      if (blank && prevBlank) continue;
      if (blank) {
        out.push('');
      } else {
        out.push(lines[i]);
      }
      prevBlank = blank;
    }
    while (out.length && out[out.length - 1] === '') out.pop();
    while (out.length && out[0] === '') out.shift();
    return out.join('\n');
  }

  // 行聚类：按 box 纵向中心排序，阈值 = 中位行高 × 0.5；行内按 x 排序。
  function clusterRows(items) {
    if (!items || !items.length) return [];
    var threshold = median(items.map(function (it) { return it.box.h; })) * 0.5;
    var sorted = items.slice().sort(function (a, b) {
      return centerY(a) - centerY(b) || a.box.x - b.box.x;
    });
    var rows = [];
    var cur = null;
    for (var i = 0; i < sorted.length; i++) {
      var it = sorted[i];
      var cy = centerY(it);
      if (!cur || cy - cur.anchor > threshold) {
        cur = { items: [], sum: 0, anchor: cy };
        rows.push(cur);
      }
      cur.items.push(it);
      cur.sum += cy;
      cur.anchor = cur.sum / cur.items.length;
    }
    rows.forEach(function (row) {
      row.items.sort(function (a, b) { return a.box.x - b.box.x; });
    });
    return rows;
  }

  // 列聚类：优先按 x 区间重叠归列；短字符落在列间空隙时，以「中位列宽 × 0.5」为阈值归最近列。
  function clusterColumns(items) {
    if (!items || !items.length) return [];
    var widthThreshold = median(items.map(function (it) { return it.box.w; })) * 0.5;
    var sorted = items.slice().sort(function (a, b) {
      return a.box.x - b.box.x || a.box.y - b.box.y;
    });
    var cols = [];
    for (var s = 0; s < sorted.length; s++) {
      var item = sorted[s];
      var x0 = item.box.x;
      var x1 = item.box.x + item.box.w;
      var best = null;
      var bestOverlap = 0;
      for (var i = 0; i < cols.length; i++) {
        var c = cols[i];
        var overlap = Math.min(x1, c.x1) - Math.max(x0, c.x0);
        if (overlap > bestOverlap) {
          bestOverlap = overlap;
          best = c;
        }
      }
      if (best) {
        best.items.push(item);
        best.x0 = Math.min(best.x0, x0);
        best.x1 = Math.max(best.x1, x1);
        best.cx = (best.x0 + best.x1) / 2;
        continue;
      }
      var nearest = null;
      var nearestDist = Infinity;
      var cx = (x0 + x1) / 2;
      for (var j = 0; j < cols.length; j++) {
        var dist = Math.abs(cx - cols[j].cx);
        if (dist < nearestDist) {
          nearestDist = dist;
          nearest = cols[j];
        }
      }
      if (nearest && nearestDist <= widthThreshold) {
        nearest.items.push(item);
        nearest.x0 = Math.min(nearest.x0, x0);
        nearest.x1 = Math.max(nearest.x1, x1);
        nearest.cx = (nearest.x0 + nearest.x1) / 2;
        continue;
      }
      cols.push({ items: [item], x0: x0, x1: x1, cx: cx });
    }
    cols.sort(function (a, b) { return a.x0 - b.x0; });
    return cols;
  }

  function layout(items) {
    var rows = clusterRows(items);
    var columns = clusterColumns(items);
    var colOf = new Map();
    columns.forEach(function (col, idx) {
      col.items.forEach(function (it) { colOf.set(it, idx); });
    });
    var matrix = rows.map(function (row) {
      var cells = [];
      for (var i = 0; i < columns.length; i++) cells.push([]);
      row.items.forEach(function (it) {
        var ci = colOf.get(it);
        if (ci === undefined) return;
        var t = textOf(it).trim();
        if (t) cells[ci].push(t);
      });
      return cells.map(function (parts) { return parts.join(' '); });
    });
    return { rows: rows, columns: columns, matrix: matrix };
  }

  // 文字模式：行内按 x 排序并用空格连接，行间用换行；无文字返回空串。
  function toText(items) {
    var rows = clusterRows(items || []);
    var lines = rows.map(function (row) {
      return row.items
        .map(function (it) { return textOf(it).trim(); })
        .filter(function (s) { return s !== ''; })
        .join(' ');
    });
    return collapseBlankLines(lines.join('\n'));
  }

  // 表格模式：输出 Tab 分隔文本，列数按全局列对齐（空单元格保留空串）。
  function toTSV(items) {
    if (!items || !items.length) return '';
    var lay = layout(items);
    if (!lay.matrix.length) return '';
    var lines = lay.matrix.map(function (cells) {
      return cells.map(function (cell) {
        return String(cell).replace(/\t/g, ' ').replace(/\r?\n/g, ' ').trim();
      }).join('\t');
    });
    return collapseBlankLines(lines.join('\n'));
  }

  function csvCell(value) {
    var s = String(value == null ? '' : value);
    if (/[",\t\r\n]/.test(s)) return '"' + s.replace(/"/g, '""') + '"';
    return s;
  }

  function tsvToCsv(tsv) {
    var lines = String(tsv == null ? '' : tsv).split(/\r?\n/);
    return lines.map(function (line) {
      return line.split('\t').map(csvCell).join(',');
    }).join('\n');
  }

  function toCSV(items) {
    return tsvToCsv(toTSV(items));
  }

  return {
    median: median,
    collapseBlankLines: collapseBlankLines,
    clusterRows: clusterRows,
    clusterColumns: clusterColumns,
    layout: layout,
    toText: toText,
    toTSV: toTSV,
    tsvToCsv: tsvToCsv,
    toCSV: toCSV,
  };
});
