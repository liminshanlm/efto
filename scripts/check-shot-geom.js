// 截图选区几何纯函数直跑断言：8 方向缩放、翻转、夹紧、方向键微调。
// 用法：node scripts/check-shot-geom.js   （非零退出表示有问题）
'use strict';

const path = require('path');
const assert = require('assert');

const g = require(path.join(__dirname, '..', 'frontend', 'screenshot-geom.js'));

let passed = 0;
function ok(name, fn) {
  fn();
  passed++;
  console.log('  ok  ' + name);
}

const R = { x: 100, y: 80, w: 200, h: 120 };
const B = { w: 1000, h: 800 };

ok('8 个手柄命中且角优先', () => {
  assert.strictEqual(g.hitHandle(R, 100, 80, 6), 'nw');
  assert.strictEqual(g.hitHandle(R, 300, 80, 6), 'ne');
  assert.strictEqual(g.hitHandle(R, 100, 200, 6), 'sw');
  assert.strictEqual(g.hitHandle(R, 300, 200, 6), 'se');
  assert.strictEqual(g.hitHandle(R, 200, 80, 6), 'n');
  assert.strictEqual(g.hitHandle(R, 300, 140, 6), 'e');
  assert.strictEqual(g.hitHandle(R, 200, 200, 6), 's');
  assert.strictEqual(g.hitHandle(R, 100, 140, 6), 'w');
  assert.strictEqual(g.hitHandle(R, 200, 140, 6), null);
  assert.strictEqual(g.hitHandle(R, 109, 89, 6), null);
  // 小选区角与边重叠时角优先
  const small = { x: 10, y: 10, w: 10, h: 10 };
  assert.strictEqual(g.hitHandle(small, 15, 10, 6), 'nw');
});

ok('8 方向缩放语义', () => {
  let r = g.resizeBox(R, 'e', 20, 15, B);
  assert.deepStrictEqual(r, { x: 100, y: 80, w: 220, h: 120 });
  r = g.resizeBox(R, 's', 20, 15, B);
  assert.deepStrictEqual(r, { x: 100, y: 80, w: 200, h: 135 });
  r = g.resizeBox(R, 'w', -20, 0, B);
  assert.deepStrictEqual(r, { x: 80, y: 80, w: 220, h: 120 });
  r = g.resizeBox(R, 'n', 0, -10, B);
  assert.deepStrictEqual(r, { x: 100, y: 70, w: 200, h: 130 });
  r = g.resizeBox(R, 'nw', -5, -7, B);
  assert.deepStrictEqual(r, { x: 95, y: 73, w: 205, h: 127 });
  r = g.resizeBox(R, 'ne', 10, -10, B);
  assert.deepStrictEqual(r, { x: 100, y: 70, w: 210, h: 130 });
  r = g.resizeBox(R, 'sw', -10, 10, B);
  assert.deepStrictEqual(r, { x: 90, y: 80, w: 210, h: 130 });
  r = g.resizeBox(R, 'se', 15, 25, B);
  assert.deepStrictEqual(r, { x: 100, y: 80, w: 215, h: 145 });
});

ok('越过对边翻转且不塌成 0', () => {
  const base = { x: 10, y: 10, w: 40, h: 30 };
  // 左边界拖过右边界（fixedR=50）：dx=45 -> [50,55]
  let r = g.resizeBox(base, 'w', 45, 0, B);
  assert.strictEqual(r.x, 50);
  assert.strictEqual(r.w, 5);
  // 继续往右拖，右边跟手
  r = g.resizeBox(base, 'w', 70, 0, B);
  assert.strictEqual(r.x, 50);
  assert.strictEqual(r.w, 30);
  // 右边界拖过左边界（fixedL=10）：dx=-60 -> [0,10]
  r = g.resizeBox({ x: 10, y: 10, w: 40, h: 30 }, 'e', -60, 0, B);
  assert.strictEqual(r.x, 0);
  assert.strictEqual(r.w, 10);
  // 全程扫过翻转点，宽高始终 >= MIN_SEL
  for (let dx = -120; dx <= 120; dx += 0.5) {
    const a = g.resizeBox(base, 'w', dx, 0, B);
    assert.ok(a.w >= g.MIN_SEL, 'w too small at dx=' + dx);
    const b = g.resizeBox(base, 'e', dx, 0, B);
    assert.ok(b.w >= g.MIN_SEL, 'e w too small at dx=' + dx);
    const c = g.resizeBox(base, 'n', 0, dx, B);
    assert.ok(c.h >= g.MIN_SEL, 'n h too small at dy=' + dx);
    const d = g.resizeBox(base, 's', 0, dx, B);
    assert.ok(d.h >= g.MIN_SEL, 's h too small at dy=' + dx);
  }
});

ok('夹紧在窗口内且最小 3px', () => {
  let r = g.resizeBox({ x: 5, y: 5, w: 20, h: 20 }, 'w', -50, 0, B);
  assert.strictEqual(r.x, 0);
  assert.strictEqual(r.w, 25);
  r = g.resizeBox({ x: 150, y: 80, w: 40, h: 15 }, 'se', 200, 200, { w: 200, h: 100 });
  assert.deepStrictEqual(r, { x: 150, y: 80, w: 50, h: 20 });
  r = g.resizeBox({ x: 0, y: 0, w: 10, h: 10 }, 'nw', 50, 50, { w: 100, h: 100 });
  assert.strictEqual(r.x, 10);
  assert.strictEqual(r.y, 10);
  assert.strictEqual(r.w, 40);
  assert.strictEqual(r.h, 40);
  r = g.resizeBox({ x: 10, y: 10, w: 20, h: 20 }, 'w', 25, 0, B);
  assert.ok(r.w >= g.MIN_SEL);
});

ok('方向键微调与边界停住', () => {
  let r = g.nudge({ x: 10, y: 10, w: 20, h: 20 }, 1, 0, B);
  assert.deepStrictEqual(r, { x: 11, y: 10, w: 20, h: 20 });
  r = g.nudge({ x: 10, y: 10, w: 20, h: 20 }, 10, -10, B);
  assert.deepStrictEqual(r, { x: 20, y: 0, w: 20, h: 20 });
  r = g.nudge({ x: 5, y: 5, w: 20, h: 20 }, -10, -10, B);
  assert.deepStrictEqual(r, { x: 0, y: 0, w: 20, h: 20 });
  r = g.nudge({ x: 975, y: 775, w: 20, h: 20 }, 10, 10, B);
  assert.deepStrictEqual(r, { x: 980, y: 780, w: 20, h: 20 });
  // 小于 MIN_SEL 的选区照常平移
  r = g.nudge({ x: 50, y: 50, w: 2, h: 1 }, 1, 1, B);
  assert.deepStrictEqual(r, { x: 51, y: 51, w: 2, h: 1 });
});

function angleDeg(x1, y1, x2, y2) {
  let a = Math.atan2(y2 - y1, x2 - x1) * 180 / Math.PI;
  if (a < 0) a += 360;
  return a;
}

ok('snapAngle 吸附到 45 度倍数并保持长度', () => {
  const cases = [
    [100, 10, 0],
    [100, 95, 45],
    [5, 100, 90],
    [-100, -95, 225]
  ];
  for (const [x2, y2, expect] of cases) {
    const r = g.snapAngle(0, 0, x2, y2);
    const a = angleDeg(0, 0, r.x, r.y);
    assert.ok(Math.abs(a - expect) < 1e-6, 'expect ' + expect + ' got ' + a);
    const l1 = Math.hypot(x2, y2);
    const l2 = Math.hypot(r.x, r.y);
    assert.ok(Math.abs(l1 - l2) < 1e-6);
  }
  const z = g.snapAngle(5, 5, 5, 5);
  assert.deepStrictEqual(z, { x: 5, y: 5 });
});

ok('nextNumber 覆盖四种输入形态', () => {
  assert.deepStrictEqual(g.nextNumber('7', 1), { number: 7, note: '', next: 8 });
  assert.deepStrictEqual(g.nextNumber('3 关小回流阀', 1), { number: 3, note: '关小回流阀', next: 4 });
  assert.deepStrictEqual(g.nextNumber('备用泵', 5), { number: 5, note: '备用泵', next: 6 });
  assert.strictEqual(g.nextNumber('', 1), null);
  assert.strictEqual(g.nextNumber('   ', 1), null);
  // 非法数字按普通文本处理
  assert.deepStrictEqual(g.nextNumber('0', 2), { number: 2, note: '0', next: 3 });
  assert.deepStrictEqual(g.nextNumber('-3', 2), { number: 2, note: '-3', next: 3 });
  assert.deepStrictEqual(g.nextNumber('1.5', 2), { number: 2, note: '1.5', next: 3 });
  assert.deepStrictEqual(g.nextNumber('1234', 2), { number: 2, note: '1234', next: 3 });
});

ok('矩形并集/外扩/交集（脏矩形重绘）', () => {
  assert.deepStrictEqual(g.unionRect(null, { x: 1, y: 2, w: 3, h: 4 }), { x: 1, y: 2, w: 3, h: 4 });
  assert.deepStrictEqual(
    g.unionRect({ x: 0, y: 0, w: 10, h: 10 }, { x: 5, y: 6, w: 10, h: 2 }),
    { x: 0, y: 0, w: 15, h: 10 }
  );
  assert.deepStrictEqual(g.inflateRect({ x: 2, y: 2, w: 4, h: 4 }, 3), { x: -1, y: -1, w: 10, h: 10 });
  assert.deepStrictEqual(
    g.intersectRect({ x: 0, y: 0, w: 10, h: 10 }, { x: 8, y: 5, w: 10, h: 10 }),
    { x: 8, y: 5, w: 2, h: 5 }
  );
  assert.strictEqual(g.intersectRect({ x: 0, y: 0, w: 4, h: 4 }, { x: 5, y: 5, w: 4, h: 4 }), null);
  assert.strictEqual(g.intersectRect(null, { x: 0, y: 0, w: 1, h: 1 }), null);
});

ok('错位双屏：大选区工具栏留在所在屏工作区，避开任务栏', () => {
  const view = { x: 0, y: 0, w: 3840, h: 1281 };
  const left = { x: 0, y: 201, w: 1920, h: 1040 };
  const right = { x: 1920, y: 0, w: 1920, h: 1040 };
  const sel = { x: 0, y: 201, w: 1920, h: 1078 };
  assert.deepStrictEqual(g.barArea(sel, [right, left], view), left);
  assert.deepStrictEqual(g.barPosition(sel, left, 700, 44), { x: 1216, y: 1193 });
  const across = { x: 1850, y: 0, w: 1990, h: 1080 };
  assert.deepStrictEqual(g.barArea(across, [left, right], view), right);
  assert.deepStrictEqual(g.barPosition(across, right, 700, 44), { x: 3136, y: 992 });
});

ok('工具栏依次放下方、上方、内侧，缺少屏幕信息时夹在视口内', () => {
  const v = { x: 0, y: 0, w: 1000, h: 800 };
  assert.deepStrictEqual(g.barArea(R, [], v), v);
  assert.equal(g.barPosition(R, v, 600, 44).y, 206);
  assert.equal(g.barPosition({ ...R, y: 670 }, v, 600, 44).y, 620);
  assert.deepStrictEqual(g.barPosition(v, v, 992, 96), { x: 4, y: 698 });
});

console.log('截图选区几何检查通过（' + passed + ' 组）');
