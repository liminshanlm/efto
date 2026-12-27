// 轻量串行工作流插件（spec 2026-12-26-light-workflows）。
//
// 只做编排：工作流的模型与校验、串行执行都在宿主（`core::workflow` + `app::workflow`），
// 这里负责界面与把用户的编辑交给宿主校验保存 —— 保存时类型、冲突、递归都由宿主判定。
//
// 首版没有分支、循环、定时或任意脚本；可编排动作来自宿主的固定目录（wf.* 文本变换）。
//
// TypeScript 说明：只做类型剥离（不用 enum / namespace 值 / 装饰器 / JSX）。

interface WorkflowStep {
  /** 可编排动作 ID（wf.upper 等） */
  action: string;
  /** 输入：常量或上一步输出 */
  input: { kind: 'constant'; text: string } | { kind: 'previous' };
}

interface Workflow {
  name: string;
  trigger: string;
  steps: WorkflowStep[];
}

interface CatalogItem {
  id: string;
  title: string;
  input_kind: string;
  output_kind: string;
}

interface WorkflowState {
  catalog: CatalogItem[];
  max_steps: number;
  workflows: Workflow[];
}

interface StepOutcome {
  index: number;
  action: string;
  ok: boolean;
  output: string;
  error: string;
}

interface RunOutcome {
  steps: StepOutcome[];
  ok: boolean;
  output: string;
  failed_at?: number;
  cancelled: boolean;
}

/** 把工作流列表压成可搜索的行（唤起时列出已保存的工作流）。 */
function rowsFor(list: Workflow[]): unknown[] {
  const rows: unknown[] = [];
  for (let i = 0; i < list.length; i++) {
    const w = list[i];
    const summary: string = w.steps.map((s: WorkflowStep) => s.action).join(' → ');
    rows.push({
      title: w.name,
      subtitle: w.trigger + ' · ' + w.steps.length + ' 步 · ' + summary,
      copy: w.trigger
    });
  }
  return rows;
}

exports.onPluginEnter = function (info: { code: string; payload: string }): void {
  const payload: string = String(info.payload == null ? '' : info.payload).trim();
  // 唤起时列出已保存的工作流；带名字时运行那一个
  const st: WorkflowState = efto.workflow.state();
  const list: Workflow[] = st.workflows || [];
  if (list.length === 0) {
    // 空状态：请设置页切到「工作流」页并打开设置窗口（settings.js 监听 plugin:broadcast）。
    // 插件本身没有设置页权限；广播只是通知，不涉及任何受控能力。
    efto.output([
      { title: '还没有工作流', subtitle: '已打开 设置 → 工作流：新建并保存后回来输入触发词运行', copy: 'workflow' }
    ]);
    try {
      efto.broadcast('settings:page', 'workflows');
      efto.hideMainWindow();
    } catch (e) {
      // 设置窗口不可用时保持搜索框可见，仍保留上面的提示行
    }
    return;
  }
  const picked: Workflow | undefined = list.find((w: Workflow) => w.trigger === payload || w.name === payload);
  if (!picked) {
    efto.output(rowsFor(list));
    return;
  }
  const out: RunOutcome = efto.workflow.run(picked.name);
  if (out.ok) {
    efto.output([{ title: picked.name + '：' + out.output, subtitle: picked.steps.length + ' 步', copy: out.output }]);
    return;
  }
  // 失败或取消：明确指出停在第几步与已完成项
  const done: string = out.steps.filter((s: StepOutcome) => s.ok).length + ' 步已完成';
  const at: number = out.failed_at == null ? out.steps.length : out.failed_at;
  const fail: StepOutcome | undefined = out.steps[out.steps.length - 1];
  efto.output([
    {
      title: picked.name + '：' + (out.cancelled ? '已取消' : '第 ' + (at + 1) + ' 步失败'),
      subtitle: done + (fail && !fail.ok ? ' · ' + fail.error : ''),
      copy: out.cancelled ? 'cancelled' : 'failed'
    }
  ]);
};
