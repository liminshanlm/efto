'use strict';

const assert = require('assert');
const ops = require('../editor-ops.js');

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

function enter(value, start, end) {
  return ops.handleEnter(value, start === undefined ? value.length : start, end === undefined ? value.length : end);
}

function tab(value, start, end, shift) {
  return ops.handleTab(value, start, end, !!shift);
}

// 1. 无序列表回车续行
let r = enter('- item');
ok('无序列表续行', r && r.value === '- item\n- ' && r.start === r.value.length, JSON.stringify(r));
r = enter('* item');
ok('* 列表续行保留标记', r && r.value === '* item\n* ', JSON.stringify(r));
r = enter('+ item');
ok('+ 列表续行保留标记', r && r.value === '+ item\n+ ', JSON.stringify(r));
r = enter('  - nested');
ok('缩进列表续行保留缩进', r && r.value === '  - nested\n  - ', JSON.stringify(r));
r = enter('before\n- item\nafter', 13, 13);
ok('行尾之外的后文保留', r && r.value === 'before\n- item\n- \nafter' && r.start === 16, JSON.stringify(r));

// 2. 有序列表递增
r = enter('1. one');
ok('有序列表递增 1->2', r && r.value === '1. one\n2. ', JSON.stringify(r));
r = enter('9. nine');
ok('有序列表递增 9->10', r && r.value === '9. nine\n10. ', JSON.stringify(r));
r = enter('  10. ten');
ok('缩进有序列表递增', r && r.value === '  10. ten\n  11. ', JSON.stringify(r));

// 3. 任务项续行（新项默认未勾选）
r = enter('- [ ] todo');
ok('任务项续行', r && r.value === '- [ ] todo\n- [ ] ', JSON.stringify(r));
r = enter('- [x] done');
ok('已勾选任务项续行为未勾选', r && r.value === '- [x] done\n- [ ] ', JSON.stringify(r));

// 4. 空列表项回车清除前缀退出列表
r = enter('- ');
ok('空无序项退出列表', r && r.value === '' && r.start === 0, JSON.stringify(r));
r = enter('  - ');
ok('缩进的空项保留缩进退出', r && r.value === '  ' && r.start === 2, JSON.stringify(r));
r = enter('- [ ] ');
ok('空任务项退出列表', r && r.value === '' && r.start === 0, JSON.stringify(r));
r = enter('3. ');
ok('空有序项退出列表', r && r.value === '' && r.start === 0, JSON.stringify(r));

// 5. 不接管的情况
ok('非列表行不接管', enter('plain text') === null);
ok('光标不在行尾不接管', enter('- item', 3, 3) === null);
ok('选区非折叠不接管', enter('- item', 2, 5) === null);
ok('空字符串不接管', enter('', 0, 0) === null);
ok('列表标记无空格不接管', enter('-item') === null);

// 6. Tab 与 Shift+Tab
r = tab('hello', 5, 5, false);
ok('无选区 Tab 插入 2 空格', r && r.value === 'hello  ' && r.start === 7 && r.end === 7, JSON.stringify(r));
r = tab('hello', 2, 2, false);
ok('无选区 Tab 在光标处插入', r && r.value === 'he  llo' && r.start === 4, JSON.stringify(r));

r = tab('    indented', 4, 4, true);
ok('无选区 Shift+Tab 反缩进最多 2 空格', r && r.value === '  indented' && r.start === 2, JSON.stringify(r));

r = tab('noindent', 3, 3, true);
ok('行首无缩进 Shift+Tab 不改内容', r && r.value === 'noindent' && r.start === 3 && r.end === 3, JSON.stringify(r));

r = tab('a\nb', 0, 3, false);
ok('选区 Tab 缩进每行', r && r.value === '  a\n  b' && r.start === 0 && r.end === 7, JSON.stringify(r));

r = tab('hello', 1, 3, false);
ok('局部选区 Tab 缩进整行', r && r.value === '  hello' && r.start === 0 && r.end === 7, JSON.stringify(r));

r = tab('  a\n    b\nc', 0, 11, true);
ok('选区 Shift+Tab 每行反缩进最多 2 空格',
  r && r.value === 'a\n  b\nc' && r.start === 0 && r.end === 7, JSON.stringify(r));

r = tab('a\nb', 0, 3, true);
ok('选区无缩进 Shift+Tab 内容不变', r && r.value === 'a\nb', JSON.stringify(r));

r = tab('x\n- a\n- b', 2, 9, false);
ok('选区 Tab 缩进选中行',
  r && r.value === 'x\n  - a\n  - b' && r.start === 2 && r.end === 13, JSON.stringify(r));
r = tab('x\n- a\n- b', 2, 6, false);
ok('选区结束在下一行行首时不缩进下一行',
  r && r.value === 'x\n  - a\n- b' && r.start === 2 && r.end === 7, JSON.stringify(r));

// 7. from/to/insert 与 value 一致（供 replaceSelection 使用）
function checkOp(op, name) {
  const base = name === 'a' ? 'x' : 'x';
  const okShape =
    op &&
    typeof op.from === 'number' &&
    typeof op.to === 'number' &&
    typeof op.insert === 'string' &&
    op.start >= 0 &&
    op.end >= op.start &&
    op.value.length >= 0;
  ok('操作形状完整：' + name, okShape, JSON.stringify(op));
}
checkOp(enter('- item'), '- item');
checkOp(tab('a\nb', 0, 3, false), 'tab');
checkOp(tab('  a', 0, 0, true), 'shift-tab');

// 8. from/to/insert 可还原新值（由调用方传入原值与选区）
const value = '- item';
r = ops.handleEnter(value, value.length, value.length);
ok('from/to/insert 可替换得到新值',
  r && value.slice(0, r.from) + r.insert + value.slice(r.to) === r.value, JSON.stringify(r));

const value2 = '  a\n    b';
r = ops.handleTab(value2, 0, value2.length, true);
ok('Tab 操作 from/to/insert 可替换得到新值',
  r && value2.slice(0, r.from) + r.insert + value2.slice(r.to) === r.value, JSON.stringify(r));

console.log('\n' + pass + ' 项通过');
if (process.exitCode) console.error('有用例失败');
