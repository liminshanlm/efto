// 搜索查询代次闸门（纯逻辑）：让成功、失败、忙碌状态、文件追加和回车执行
// 只认当前输入对应的请求与结果。无 DOM 依赖，Node 下可直接断言。
(function (root, factory) {
  'use strict';
  var api = factory();
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  if (root) root.EftoQueryGate = api;
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  function createSearchGate() {
    // gen：查询代次，输入变化时递增；
    // req：请求代次，清空/隐藏/切换面板等让旧请求失效时递增。
    var gen = 0;
    var req = 0;
    var inflight = null; // { gen, req, text }
    var pending = null;  // { gen, req, text } 最多挂起一次回车执行
    var hitsGen = -1;    // 当前结果列表所属的查询代次
    var okGen = -1;      // 最近一次成功主查询的查询代次（失败/非查询结果为 -1）

    function token() { return { gen: gen, req: req }; }

    // 输入变化：旧代次的请求、挂起执行与结果全部作废。
    function bumpQuery() {
      gen++;
      req++;
      inflight = null;
      pending = null;
      return gen;
    }

    // 清空/隐藏/切换面板：旧请求失效（响应、挂起执行作废），
    // 但已经对应当前输入且无新输入时，屏上结果不因"发过请求"而变陈旧。
    function invalidateRequests() {
      req++;
      inflight = null;
      pending = null;
      return req;
    }

    // 发起主查询：同代、同请求、同文本的在途请求复用，不重复发送。
    function begin(text) {
      if (inflight && inflight.gen === gen && inflight.req === req && inflight.text === text) {
        return { reused: true, gen: gen, req: req };
      }
      inflight = { gen: gen, req: req, text: text };
      return { reused: false, gen: gen, req: req };
    }

    function matches(tok, text) {
      if (!tok || tok.gen !== gen || tok.req !== req) return false;
      return !!(inflight && inflight.gen === tok.gen &&
        inflight.req === tok.req && inflight.text === text);
    }

    function succeed(tok, text) {
      if (!matches(tok, text)) return { accepted: false, run: false };
      inflight = null;
      hitsGen = gen;
      okGen = gen;
      var run = !!(pending && pending.gen === gen && pending.req === req);
      pending = null;
      return { accepted: true, run: run };
    }

    function fail(tok, text) {
      if (!matches(tok, text)) return { accepted: false, run: false };
      inflight = null;
      hitsGen = gen;
      okGen = -1;
      pending = null;
      return { accepted: true, run: false };
    }

    // 登记挂起执行：当前请求代次最多一次，重复按回车不叠加。
    function pend(text) {
      if (pending && pending.gen === gen && pending.req === req) return false;
      pending = { gen: gen, req: req, text: text };
      return true;
    }

    // 非主查询结果（窗口操作/插件输出/命令输出）接管列表：当前代次可用，但不具备路径兜底资格。
    function adoptHits() {
      hitsGen = gen;
      okGen = -1;
    }

    function isFresh() { return hitsGen === gen; }
    function canFallback() { return hitsGen === gen && okGen === gen; }
    function isStaleRow(rowGen) {
      return Number(rowGen) !== gen || hitsGen !== gen;
    }
    function acceptFile(tok) {
      return !!tok && tok.gen === gen && tok.req === req && hitsGen === gen;
    }
    function isCurrent(tok) {
      return !!tok && tok.gen === gen && tok.req === req;
    }

    return {
      token: token,
      bumpQuery: bumpQuery,
      invalidateRequests: invalidateRequests,
      begin: begin,
      succeed: succeed,
      fail: fail,
      pend: pend,
      adoptHits: adoptHits,
      isFresh: isFresh,
      canFallback: canFallback,
      isStaleRow: isStaleRow,
      acceptFile: acceptFile,
      isCurrent: isCurrent,
      gen: function () { return gen; },
      req: function () { return req; },
      hitsGen: function () { return hitsGen; },
      okGen: function () { return okGen; },
      hasPending: function () { return !!(pending && pending.gen === gen && pending.req === req); },
      inflightText: function () {
        return inflight && inflight.gen === gen && inflight.req === req ? inflight.text : null;
      }
    };
  }

  // 输入法组合期间的 Enter 只是确认组合，不能执行；keyCode 229 覆盖不走 composition 事件的输入法。
  function enterBlockedByIme(ev, composing) {
    return !!(composing || (ev && (ev.isComposing || ev.keyCode === 229)));
  }

  // 文件行追加：保持当前选中条目（按 id 定位），重复 id 跳过，不变更原结果顺序。
  function appendFileHits(base, extra, active) {
    var list = base || [];
    var add = [];
    var i, j;
    for (i = 0; i < (extra || []).length; i++) {
      var h = extra[i];
      if (!h) continue;
      var dup = false;
      for (j = 0; j < list.length; j++) {
        if (list[j] && list[j].id === h.id) { dup = true; break; }
      }
      for (j = 0; j < add.length; j++) {
        if (add[j].id === h.id) { dup = true; break; }
      }
      if (!dup) add.push(h);
    }
    if (!add.length) return { hits: list, active: active, changed: false };
    var selected = list[active];
    var next = list.concat(add);
    var idx = active;
    if (selected) {
      for (i = 0; i < next.length; i++) {
        if (next[i].id === selected.id) { idx = i; break; }
      }
    }
    if (idx < 0) idx = 0;
    if (idx >= next.length) idx = next.length - 1;
    return { hits: next, active: idx, changed: true };
  }

  return {
    createSearchGate: createSearchGate,
    enterBlockedByIme: enterBlockedByIme,
    appendFileHits: appendFileHits
  };
});
