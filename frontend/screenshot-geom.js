// 截图选区几何纯函数：手柄命中、八向缩放（含翻转）、方向键微调。
// 零依赖，浏览器挂到 window.ShotGeom，Node 下走 module.exports，便于直接断言。
(function (root, factory) {
  'use strict';
  var api = factory();
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  if (root) root.ShotGeom = api;
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  var MIN_SEL = 3;

  function inCircle(cx, cy, x, y, r) {
    var dx = x - cx;
    var dy = y - cy;
    return dx * dx + dy * dy <= r * r;
  }

  // 手柄命中：角优先于边；返回 'nw'|'n'|'ne'|'e'|'se'|'s'|'sw'|'w' 或 null。
  function hitHandle(rect, x, y, grip) {
    if (!rect) return null;
    var g = grip == null ? 6 : grip;
    var l = rect.x, t = rect.y, r = rect.x + rect.w, b = rect.y + rect.h;
    var mx = rect.x + rect.w / 2, my = rect.y + rect.h / 2;
    var corners = [
      ['nw', l, t], ['ne', r, t], ['sw', l, b], ['se', r, b]
    ];
    for (var i = 0; i < corners.length; i++) {
      if (inCircle(corners[i][1], corners[i][2], x, y, g)) return corners[i][0];
    }
    var edges = [
      ['n', mx, t], ['e', r, my], ['s', mx, b], ['w', l, my]
    ];
    for (var j = 0; j < edges.length; j++) {
      if (inCircle(edges[j][1], edges[j][2], x, y, g)) return edges[j][0];
    }
    return null;
  }

  function maxSize(bounds) {
    var w = bounds && bounds.w != null ? bounds.w : (bounds && bounds.width != null ? bounds.width : Infinity);
    var h = bounds && bounds.h != null ? bounds.h : (bounds && bounds.height != null ? bounds.height : Infinity);
    return { w: w, h: h };
  }

  function fixSize(start, end, max, min) {
    if (end - start < min) {
      if (start <= max - min) {
        end = start + min;
      } else {
        start = Math.max(0, max - min);
        end = start + min;
      }
    }
    return { start: start, size: end - start };
  }

  function resizeBox(rect, handle, dx, dy, bounds) {
    var min = MIN_SEL;
    var l = rect.x, r = rect.x + rect.w;
    var t = rect.y, b = rect.y + rect.h;

    if (handle && handle.indexOf('w') >= 0) {
      var fixedR = r;
      var desiredL = l + dx;
      var rawW = fixedR - desiredL;
      if (rawW >= min) { l = desiredL; r = fixedR; }
      else if (rawW <= -min) { l = fixedR; r = desiredL; }
      else if (rawW >= 0) { l = fixedR - min; r = fixedR; }
      else { l = fixedR; r = fixedR + min; }
    } else if (handle && handle.indexOf('e') >= 0) {
      var fixedL = l;
      var desiredR = r + dx;
      var rawW2 = desiredR - fixedL;
      if (rawW2 >= min) { l = fixedL; r = desiredR; }
      else if (rawW2 <= -min) { l = desiredR; r = fixedL; }
      else if (rawW2 >= 0) { l = fixedL; r = fixedL + min; }
      else { l = fixedL - min; r = fixedL; }
    }

    if (handle && handle.indexOf('n') >= 0) {
      var fixedB = b;
      var desiredT = t + dy;
      var rawH = fixedB - desiredT;
      if (rawH >= min) { t = desiredT; b = fixedB; }
      else if (rawH <= -min) { t = fixedB; b = desiredT; }
      else if (rawH >= 0) { t = fixedB - min; b = fixedB; }
      else { t = fixedB; b = fixedB + min; }
    } else if (handle && handle.indexOf('s') >= 0) {
      var fixedT = t;
      var desiredB = b + dy;
      var rawH2 = desiredB - fixedT;
      if (rawH2 >= min) { t = fixedT; b = desiredB; }
      else if (rawH2 <= -min) { t = desiredB; b = fixedT; }
      else if (rawH2 >= 0) { t = fixedT; b = fixedT + min; }
      else { t = fixedT - min; b = fixedT; }
    }

    var ms = maxSize(bounds);
    var maxW = isFinite(ms.w) ? Math.max(0, ms.w) : Infinity;
    var maxH = isFinite(ms.h) ? Math.max(0, ms.h) : Infinity;
    l = Math.max(0, Math.min(maxW, l));
    r = Math.max(0, Math.min(maxW, r));
    t = Math.max(0, Math.min(maxH, t));
    b = Math.max(0, Math.min(maxH, b));

    var xr = fixSize(l, r, maxW, Math.min(min, maxW));
    var yr = fixSize(t, b, maxH, Math.min(min, maxH));
    return { x: xr.start, y: yr.start, w: xr.size, h: yr.size };
  }

  function nudge(rect, dx, dy, bounds) {
    var ms = maxSize(bounds);
    var maxX = isFinite(ms.w) ? Math.max(0, ms.w - rect.w) : Infinity;
    var maxY = isFinite(ms.h) ? Math.max(0, ms.h - rect.h) : Infinity;
    var x = Math.max(0, Math.min(maxX, rect.x + dx));
    var y = Math.max(0, Math.min(maxY, rect.y + dy));
    return { x: x, y: y, w: rect.w, h: rect.h };
  }

  // 直线 Shift 吸附：以 (x1,y1) 为圆心，角度吸附到 45° 倍数，长度保持不变。
  function snapAngle(x1, y1, x2, y2) {
    var dx = x2 - x1;
    var dy = y2 - y1;
    var len = Math.hypot(dx, dy);
    if (!len) return { x: x2, y: y2 };
    var step = Math.PI / 4;
    var angle = Math.round(Math.atan2(dy, dx) / step) * step;
    return { x: x1 + Math.cos(angle) * len, y: y1 + Math.sin(angle) * len };
  }

  // 矩形并集 / 外扩 / 交集：脏矩形重绘与命中高亮共用。
  function unionRect(a, b) {
    if (!a) return b ? { x: b.x, y: b.y, w: b.w, h: b.h } : null;
    if (!b) return { x: a.x, y: a.y, w: a.w, h: a.h };
    var x1 = Math.min(a.x, b.x);
    var y1 = Math.min(a.y, b.y);
    var x2 = Math.max(a.x + a.w, b.x + b.w);
    var y2 = Math.max(a.y + a.h, b.y + b.h);
    return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
  }

  function inflateRect(r, pad) {
    if (!r) return null;
    return { x: r.x - pad, y: r.y - pad, w: r.w + pad * 2, h: r.h + pad * 2 };
  }

  function intersectRect(a, b) {
    if (!a || !b) return null;
    var x1 = Math.max(a.x, b.x);
    var y1 = Math.max(a.y, b.y);
    var x2 = Math.min(a.x + a.w, b.x + b.w);
    var y2 = Math.min(a.y + a.h, b.y + b.h);
    if (x2 < x1 || y2 < y1) return null;
    return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
  }

  // 序号输入解析：纯数字 / 数字+空格+注释 / 普通文本 / 空。
  // 返回 { number, note, next }；空输入返回 null。
  function nextNumber(input, counter) {
    var raw = String(input == null ? '' : input).replace(/^\s+|\s+$/g, '');
    if (!raw) return null;
    var c = counter > 0 ? counter : 1;
    var m = raw.match(/^([1-9]\d{0,2})(?:\s+([\s\S]+))?$/);
    if (m) {
      var num = parseInt(m[1], 10);
      var note = m[2] ? m[2].replace(/^\s+|\s+$/g, '') : '';
      return { number: num, note: note, next: num + 1 };
    }
    return { number: c, note: raw, next: c + 1 };
  }

  function barArea(sel, areas, view) {
    var best = view, score = -1;
    areas.forEach(function (area) {
      var visible = intersectRect(area, view);
      if (!visible) return;
      var overlap = intersectRect(visible, sel);
      var size = overlap ? overlap.w * overlap.h : 0;
      if (size > score) { best = visible; score = size; }
    });
    return best;
  }

  function barPosition(sel, area, w, h) {
    var right = area.x + area.w - 4, bottom = area.y + area.h - 4;
    var x = Math.min(sel.x + sel.w - w, right - w);
    var y = sel.y + sel.h + 6;
    if (y + h > bottom) y = sel.y - h - 6;
    if (y < area.y + 4) y = sel.y + sel.h - h - 6;
    return {
      x: Math.max(area.x + 4, x),
      y: Math.max(area.y + 4, Math.min(y, bottom - h))
    };
  }

  return {
    barArea: barArea,
    barPosition: barPosition,
    MIN_SEL: MIN_SEL,
    hitHandle: hitHandle,
    resizeBox: resizeBox,
    nudge: nudge,
    snapAngle: snapAngle,
    unionRect: unionRect,
    inflateRect: inflateRect,
    intersectRect: intersectRect,
    nextNumber: nextNumber
  };
});
