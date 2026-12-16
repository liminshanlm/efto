'use strict';

const assert = require('assert');
const T = require('../table.js');

function box(x, y, w, h) {
  return { box: { x, y, w, h } };
}

// 1) 空输入
assert.strictEqual(T.toText([]), '');
assert.strictEqual(T.toTSV([]), '');
assert.strictEqual(T.toTSV(null), '');
assert.strictEqual(T.tsvToCsv(''), '');

// 2) 文字模式：行内按 x 排序，行间换行，连续空行压缩
assert.strictEqual(
  T.toText([
    Object.assign({ text: 'world' }, box(120, 10, 50, 20)),
    Object.assign({ text: 'Hello' }, box(20, 12, 50, 20)),
    Object.assign({ text: 'second line' }, box(20, 60, 80, 20)),
  ]),
  'Hello world\nsecond line'
);
assert.strictEqual(T.collapseBlankLines('\n\nA\n\n\nB\n\n'), 'A\n\nB');

// 3) 行列聚类：乱序输入的 3 列 5 行
const raw = [
  ['设备名称', 40, 20], ['读数', 240, 20], ['备注', 430, 22],
  ['泵A', 40, 72], ['12.5', 240, 70], ['正常', 430, 73],
  ['泵B', 40, 124], ['108.0', 240, 123], ['偏高', 430, 125],
  ['阀V1', 40, 176], ['3.2', 240, 177], ['关闭', 430, 176],
  ['电机 M2', 40, 228], ['56.7', 240, 228], ['运行', 430, 229],
];
const items = raw.map(([text, x, y]) => Object.assign({ text, score: 0.99 }, box(x, y, text.length * 14, 22)));
// 打乱顺序，验证排序不依赖输入顺序
const shuffled = items.slice().reverse();
const tsv = T.toTSV(shuffled);
const expectedTsv = [
  '设备名称\t读数\t备注',
  '泵A\t12.5\t正常',
  '泵B\t108.0\t偏高',
  '阀V1\t3.2\t关闭',
  '电机 M2\t56.7\t运行',
].join('\n');
assert.strictEqual(tsv, expectedTsv);
assert.strictEqual(T.toText(shuffled).split('\n').length, 5);
assert.strictEqual(T.toCSV(shuffled), expectedTsv.replace(/\t/g, ','));

// 4) 列内空单元格保留占位，列不串位
const sparse = [
  Object.assign({ text: 'A1' }, box(20, 20, 20, 20)),
  Object.assign({ text: 'C1' }, box(300, 20, 20, 20)),
  Object.assign({ text: 'B2' }, box(160, 70, 20, 20)),
  Object.assign({ text: 'C2' }, box(300, 70, 20, 20)),
];
assert.strictEqual(T.toTSV(sparse), 'A1\t\tC1\n\tB2\tC2');

// 5) CSV 转义：含逗号 / Tab / 引号 / 换行的单元格用双引号包裹
assert.strictEqual(T.tsvToCsv('a\tb,c'), 'a,"b,c"');
assert.strictEqual(T.tsvToCsv('say "hi"\tx'), '"say ""hi""",x');
assert.strictEqual(T.tsvToCsv('a\tb\nc\td'), 'a,b\nc,d');

console.log('table-test: ok');
