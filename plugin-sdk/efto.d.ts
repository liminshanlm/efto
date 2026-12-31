// efto 插件 API 类型声明（字段名与运行时一致）。
// 用法：在插件目录放一份，或 tsconfig.json 里 "types": ["./efto.d.ts"]。
// TS 只做类型剥离：不能使用 enum / 带值 namespace / 装饰器 / JSX。

declare const efto: Efto;

type MaybePromise<T> = T | Promise<T>;

interface DbDoc {
  _id: string;
  _rev?: string;
  [key: string]: unknown;
}

interface AllDocsOptions {
  prefix?: string;
  startkey?: string;
  endkey?: string;
  descending?: boolean;
  limit?: number;
  skip?: number;
  include_docs?: boolean;
}

interface AllDocsResult {
  total_rows: number;
  offset: number;
  rows: Array<{ id: string; key: string; value: { rev?: string }; doc?: DbDoc }>;
}

interface ChangeEmitter {
  onChange(cb: (e: { id: string; doc: DbDoc | null; type: 'create' | 'update' | 'delete' }) => void): ChangeEmitter;
  removeListener(cb: unknown): ChangeEmitter;
  start(): ChangeEmitter;
  stop(): ChangeEmitter;
}

interface PluginEnterInfo {
  /** 命中的关键字；系统「打开方式」唤起时为 `open-file` */
  code: string;
  type: string;
  /** 关键字之后的输入内容；`code === 'open-file'` 时是被打开文件的绝对路径 */
  payload: unknown;
  msg: unknown;
}

/**
 * 清单里 `actions` 可声明的一条结果动作（spec 2026-12-26-unified-actions）。
 *
 * 宿主**只读清单**就知道插件提供哪些动作，**不会运行插件做枚举**。
 * 用户执行该动作时，插件的 `onPluginEnter` 收到 `code = "action:<id>"`，
 * `payload` 是动作的目标载荷（例如文件绝对路径）。
 */
interface EftoManifestAction {
  /** 命名空间 ID：`<namespace>.<name>`，全局唯一（与内置动作重复会被拒绝） */
  id: string;
  /** 菜单标题；缺省用 id */
  title: string;
  /** 适用目标类型：app / file / window / selection */
  targets: Array<'app' | 'file' | 'window' | 'selection'>;
  /** 执行所需能力（必须同时在清单 permissions 里声明；可信自带插件（含已登记的开发目录）新增声明默认获批，保留用户撤销和单项限制，第三方插件需用户确认） */
  permission?: 'network' | 'exec' | 'file' | 'clipboard' | 'context' | 'ui';
  /** 可选说明 */
  hint?: string;
}

/**
 * 跨插件显式内容传递的一步（spec 2026-12-26-plugin-pipeline / 2026-12-27-pipeline-next-menu）。
 *
 * 单步、手动：生产者调用 `efto.pipeline.offer` 提交内容 → 用户在结果上按 Tab 打开「下一步」，
 * 从列表里选接收方 → 宿主以 `onPluginEnter({ code: 'pipeline:take', payload: '<引用 id>' })`
 * 唤起接收方**一次** → 接收方 `efto.pipeline.take(Number(info.payload))` 领取**一次**。
 * 不自动串联、不开放任意插件互调。
 *
 * 接收方要求（冻结契约，详见 docs/plugin-development.md「下一步与接收入口」）：
 * - 清单声明 `accepts: ['text' | 'file' | 'image']`、`permissions` 含 `'context'`，且有后端 `main`；
 * - `info.code === 'pipeline:take'` 时只拿到引用 ID（字符串），**拿不到正文或路径**，必须自己 `take`；
 * - 取消 / 过期（60 秒）/ 接收方停用或撤权 / 重复领取都让 Promise reject，带明确原因文案；
 * - 若接收方先调用了 `take` 挂起等待，用户选定后宿主直接结算，不会再次触发 `pipeline:take`。
 */
interface EftoPipelineOfferOptions {
  /** 内容类型 */
  type: 'text' | 'file' | 'image';
  /** `type === 'text'` 时的正文（≤ 1 MiB） */
  text?: string;
  /** `type === 'file' | 'image'` 时的绝对路径（必须是已授权的路径） */
  path?: string;
  /** 展示标签（不含正文） */
  label?: string;
}

interface EftoPipelineOfferResult {
  /** 一次性引用 id（60 秒内有效） */
  id: number;
  kind: 'text' | 'file' | 'image';
  bytes: number;
  ttl_secs: number;
  /** 按 `accepts` 过滤出的候选接收方 */
  receivers: Array<{ plugin: string; name: string; accepts: string[] }>;
}

interface EftoPipelineTaken {
  type: 'text' | 'file' | 'image';
  /** 正文（`type === 'text'`） */
  text?: string;
  /** 路径引用（`type === 'file' | 'image'`，不改原件） */
  path?: string;
}

interface EftoPipeline {
  offer(options: EftoPipelineOfferOptions): EftoPipelineOfferResult;
  /** 领取被指定的内容（Promise；拒绝时带明确原因） */
  take(id: number): Promise<EftoPipelineTaken>;
}

/**
 * 轻量串行工作流（spec 2026-12-26-light-workflows）。
 *
 * 首版不做分支、循环、定时或任意脚本；步骤动作来自宿主的固定可编排目录（`wf.*` 文本变换）。
 * **校验与执行都在宿主**：保存时类型 / 冲突 / 递归由宿主判定，运行前逐步复核权限。
 */
interface EftoWorkflowStep {
  /** 可编排动作 ID（`wf.upper` / `wf.lower` / `wf.trim` / `wf.json.pretty` / `wf.length`） */
  action: string;
  /** 输入：常量文本，或上一步的输出（第一步不能用 `previous`） */
  input: { kind: 'constant'; text: string } | { kind: 'previous' };
}

interface EftoWorkflow {
  /** 名称（唯一标识） */
  name: string;
  /** 触发词（列表里输入它回车即运行） */
  trigger: string;
  /** 1–10 步 */
  steps: EftoWorkflowStep[];
}

interface EftoWorkflowCatalogItem {
  id: string;
  title: string;
  input_kind: string;
  output_kind: string;
}

interface EftoWorkflowState {
  catalog: EftoWorkflowCatalogItem[];
  max_steps: number;
  workflows: EftoWorkflow[];
}

interface EftoWorkflowStepOutcome {
  index: number;
  action: string;
  ok: boolean;
  output: string;
  error: string;
}

interface EftoWorkflowRunOutcome {
  steps: EftoWorkflowStepOutcome[];
  ok: boolean;
  output: string;
  /** 失败停在第几步（0-based）；全成功时不出现 */
  failed_at?: number;
  cancelled: boolean;
}

interface EftoWorkflowApi {
  state(): EftoWorkflowState;
  /** 保存（校验不过就报错且不写入） */
  save(workflow: EftoWorkflow): EftoWorkflow;
  /** 按名称替换（校验不过就报错且不改动既有配置） */
  replace(workflow: EftoWorkflow): EftoWorkflow;
  remove(name: string): boolean;
  /** 运行：逐步复核权限、串行执行；失败或取消即停（后续步骤不执行、不重试） */
  run(name: string): EftoWorkflowRunOutcome;
  cancel(): boolean;
}

interface EftoDb {
  put(doc: DbDoc): { ok: boolean; id: string; rev: string };
  bulkPut(docs: DbDoc[]): Array<{ ok: boolean; id: string; rev: string }>;
  get(id: string): DbDoc | null;
  bulkGet(ids: string[]): Array<DbDoc | null>;
  remove(docOrId: DbDoc | string): { ok: boolean; id: string };
  allDocs(opts?: AllDocsOptions): AllDocsResult;
  info(): { db_name: string; doc_count: number; update_seq: number };
  changes(opts?: { since?: number }): { last_seq: number; results: unknown[] };
  changeEmitter(): ChangeEmitter;
}

interface EftoKv {
  get(key: string): unknown;
  set(key: string, value: unknown): boolean;
  assign(key: string, value: unknown): boolean;
  remove(key: string): boolean;
  all(): Record<string, unknown>;
  keys(): string[];
  size(): { keys: number; size: number };
  read(key: string, cb?: (v: unknown) => void): unknown;
  write(key: string, value: unknown, cb?: (r: unknown) => void): unknown;
}

interface EftoExecOptions {
  /** 白名单里的程序名，按平台生效：'es'（Everything CLI，仅 Windows）、
   * 'mdfind'（Spotlight，仅 macOS）。平台外调用明确报"当前平台不支持"，不会静默成功 */
  name: string;
  /** 参数数组，原样交给 CreateProcess —— 不经过任何 shell */
  args?: string[];
  /** 超时毫秒，默认 3000，上限 15000；超时会 kill 子进程 */
  timeoutMs?: number;
}

interface EftoExecResult {
  ok: true;
  code: number;
  stdout: string;
  stderr: string;
  path: string;
  truncated: boolean;
}

interface EftoScriptOptions {
  /** 脚本源码，通过 node -e / python -c 执行；cwd 固定为插件根目录 */
  code: string;
  /** 追加在脚本之后的参数（Node 在 process.argv[1..]，Python 在 sys.argv[1..]） */
  args?: string[];
  /** 超时毫秒，默认 10000，上限 60000；超时会 kill 子进程并 reject */
  timeoutMs?: number;
}

interface EftoScriptResult {
  runtime: 'node' | 'python';
  /** 进程是否成功启动并拿到输出；脚本自身非零退出时仍可能为 true，需同时检查 code 与 stderr */
  ok: boolean;
  code: number;
  stdout: string;
  stderr: string;
  path: string;
  truncated: boolean;
}

interface EftoHostsRead {
  path: string;
  backup: string;
  text: string;
  encoding: string;
  bytes: number;
}

interface EftoAiTextPart {
  type: 'text';
  text: string;
}

/** 本机图片路径；由宿主读盘并转成 data URL，插件拿不到文件字节。 */
interface EftoAiImagePart {
  type: 'image';
  path: string;
}

type EftoAiContent = string | Array<EftoAiTextPart | EftoAiImagePart>;

interface EftoAiMessage {
  role: 'system' | 'user' | 'assistant';
  content: EftoAiContent;
}

interface EftoAiChatOptions {
  messages: EftoAiMessage[];
  model?: string;
  temperature?: number;
  maxTokens?: number;
  timeoutSecs?: number;
  /** 为 true 时走 SSE 流式接口；传 onDelta 时自动开启 */
  stream?: boolean;
  /** 流式增量：`text` 是正文，`reasoning` 是思考过程（模型支持时） */
  onDelta?: (delta: EftoAiDelta) => void;
  /** 开启 DeepSeek 服务端联网搜索（需要 deepseek-flash 模型） */
  webSearch?: boolean;
  /** 开启 DeepSeek 服务端网页抓取（自动读取消息里的链接） */
  readUrl?: boolean;
}

interface EftoAiDelta {
  text?: string;
  reasoning?: string;
  /** 联网进度：`{ type: 'call_started' | 'call_completed' | 'step_reasoning_done', call?: { action?: { type: string }, kind?: string } }` */
  toolEvent?: unknown;
}

/** DeepSeek 联网工具的一次调用（`message.server_tool_calls` 的一步） */
interface EftoAiToolStep {
  index: number;
  reasoning_content?: string;
  calls: Array<{
    index: number;
    id: string;
    type: 'deepseek_web_search' | 'deepseek_read_url';
    kind: string;
    action?: { type: string; queries?: string[]; url?: string; pattern?: string };
    status: 'completed' | 'failed';
    sources?: Array<{ type: string; url: string; title?: string; snippet?: string; site_name?: string }>;
    page?: { url: string; title?: string; published_at?: string };
    error?: { code?: string };
  }>;
}

interface EftoAiAnnotation {
  type: 'url_citation';
  url_citation: { url: string; title?: string; start_index?: number; end_index?: number };
}

interface EftoAiChatResult {
  content: string;
  /** 思考过程（模型支持时；非流式请求为空字符串） */
  reasoning: string;
  model: string;
  modelId: string;
  modelName: string;
  finishReason: string;
  usage: unknown;
  /** 联网工具调用记录；未开启联网时为 null */
  serverToolCalls: EftoAiToolStep[] | null;
  /** 正文里的引用；未开启联网或没有引用时为 null */
  annotations: EftoAiAnnotation[] | null;
}

interface EftoAiOcrOptions {
  /** 本机文件路径（PDF / Word / PowerPoint / 图片） */
  path: string;
  /** 默认 text_recognition；rich_layout_recognition 会保留版面与图片 */
  purpose?: 'text_recognition' | 'rich_layout_recognition';
  model?: string;
}

interface EftoAiOcrResult {
  id: string;
  purpose: string;
  pageCount: number;
  fileName: string;
  pages: Array<{ index: number; text: string; finishReason: 'stop' | 'length' }>;
}

interface EftoModels {
  default: string;
  models: Array<{ id: string; name: string; model: string; base_url: string; has_api_key: boolean }>;
}

interface EftoOutputRow {
  /** copy 行关联本次 pipeline.offer 返回的 id，过期不回退。 */
  offerId?: number;
  /** 用户主动请求下一步时，输出后直接展开关联行菜单。 */
  openNext?: boolean;
  title: string;
  subtitle?: string;
  /** 回车时复制到剪贴板 */
  copy?: string;
  /** 回车时交给系统打开（文件/目录/URL） */
  open?: string;
}

/**
 * 插件 API。main 进程与 UI 页面共用同名对象：
 * - main：`efto.exec` / `efto.node` / `efto.ai` 等全部能力；
 * - UI：宿主注入的 SDK 只提供通信、kv、窗口与系统能力（见 assets/plugin-sdk.js）。
 */
interface EftoSearchItem {
  /** 搜索结果标题（也用作命中后的 code） */
  title: string;
  /** 回车时回传给 onPluginEnter 的 info.code */
  cmd: string;
}

/** 列表视图的一项。`id` 必须唯一且非空；`title` 必须非空。 */
interface EftoListItem {
  id: string;
  title: string;
  subtitle?: string;
}

/** `efto.ui.showList` 的选项。 */
interface EftoListOptions {
  title?: string;
  items: EftoListItem[];
}

/** 表单字段类型：文本 / 布尔 / 单选。 */
type EftoFieldType = 'text' | 'boolean' | 'radio';

/** 单选选项：字符串或 `{ value, label }`。 */
type EftoRadioOption = string | { value: string; label?: string };

/** 表单字段。`required` 为 true 时缺失或空值会阻止提交。 */
interface EftoFormField {
  id: string;
  label: string;
  type: EftoFieldType;
  required?: boolean;
  /** 默认值：text 为 string、boolean 为 boolean、radio 为某个选项的 value */
  default?: string | boolean;
  /** radio 必填：非空选项列表 */
  options?: EftoRadioOption[];
}

/** `efto.ui.showForm` 的选项。 */
interface EftoFormOptions {
  title?: string;
  fields: EftoFormField[];
}

interface Efto {
  /** 宿主平台：`win32`（Windows）/ `darwin`（macOS）/ `linux`，与清单 `platform.os` 同一套取值 */
  readonly platform: 'win32' | 'darwin' | 'linux';
  readonly version: string;
  readonly locale: string;
  readonly dbPath: string;
  readonly oneId: string;

  /** 文档型存储 */
  db: EftoDb;
  /** 键值存储 */
  kv: EftoKv;

  /** 受限外部程序执行（白名单，目前仅 es） */
  exec(opts: EftoExecOptions): Promise<EftoExecResult>;

  /** 仅 GUI ai-chat 主线程可用。Windows 内置只读查询可免确认，其他命令逐条确认。 */
  terminal: {
    /** 只传当前用户原文与本轮附件列表，供宿主匹配只读范围，不可混入历史、摘要或工具输出。 */
    begin(request?: string, files?: string[]): { localAttachments: true; id: string; platform: string; shell: 'pwsh' | 'bash'; node: string | null; python: string | null };
    /** attachments 为本地绝对路径，最多 7 项，按顺序绑定到 EFTO_ATTACHMENT_1 等子进程环境变量。执行输出自动回传模型，包括免确认的只读结果。5 秒后 onProgress 收到累计秒数与两路输出快照（各最多 8000 字符），每 30 分钟由宿主确认续时。 */
    run(opts: { id: string; command: string; purpose: string; attachments?: string[] }, onProgress?: (progress: { elapsed: number; stdout: string; stderr: string; truncated: boolean }) => void): Promise<{
      code: number; stdout: string; stderr: string; truncated: boolean;
    }>;
    stop(id: string): void;
  };
  /** 列表式输出，最多 50 行 */
  output(rows: EftoOutputRow[]): boolean;
  /** main → UI 页面 */
  ipcMessage(name: string, data?: unknown): Promise<unknown>;
  /** Node.js 脚本（需在 设置 → 运行时 配置解释器） */
  node: { run(opts: EftoScriptOptions): Promise<EftoScriptResult> };
  /** Python 脚本（需在 设置 → 运行时 配置解释器） */
  python: { run(opts: EftoScriptOptions): Promise<EftoScriptResult> };
  /** 系统 hosts 文件（Windows %SystemRoot%\...\hosts / macOS /etc/hosts）。
   * 保存时提权（Windows UAC / macOS 管理员授权）；其它平台调用明确报
   * "当前平台不支持：hosts"。三个方法**都需 `exec` 权限**（读写系统文件）。 */
  hosts: {
    path(): string;
    read(): EftoHostsRead;
    save(opts: { text: string; encoding?: string }): Promise<{ ok: boolean; path: string; backup: string; bytes: number }>;
  };
  /** 大模型（需在 设置 → 模型 配置并设为默认） */
  ai: {
    chat(opts: EftoAiChatOptions): Promise<EftoAiChatResult>;
    models(): EftoModels;
    /** DeepSeek OCR：把本机文件识别成逐页文字（文件不会交给对话模型） */
    ocr(opts: EftoAiOcrOptions): Promise<EftoAiOcrResult>;
  };
  /**
   * 把插件自己的数据挂到启动器搜索。
   * 回车后 cmd 会作为 `info.code` 回传给 onPluginEnter；宿主会落盘，重启后仍能搜到。
   * 传空数组即注销。
   */
  setSearchItems(items: EftoSearchItem[]): void;
  /** 跨插件显式内容传递（单步手动，一次性引用，60 秒有效）。 */
  pipeline: EftoPipeline;
  /** 轻量串行工作流（固定目录的文本变换，1–10 步，逐步复核权限）。 */
  workflow: EftoWorkflowApi;

  onPluginEnter(cb: (info: PluginEnterInfo) => void): (info: PluginEnterInfo) => void;
  onPluginOut(cb: (info?: { code?: string }) => void): unknown;
  onMainMessage(cb: (msg: { name: string; data: unknown }) => void): unknown;
  onMessage(cb: (msg: { name: string; data: unknown }) => void): unknown;
  onUiClosed(cb: () => void): unknown;
  onWindowHide(cb: () => void): unknown;
  onWindowShow(cb: () => void): unknown;
  onDatabaseChange(cb: (e: unknown) => void): unknown;
  removeListener(event: string, cb: unknown): void;

  showUI(options?: { title?: string; width?: number; height?: number }): Promise<{ ok: boolean }>;
  /**
   * 声明式列表视图：宿主打开共享视图窗口，用户选中一项返回它的 `id`，
   * 取消（Esc / 关闭窗口）返回 `null`。
   * 每个 item 的 `id` 必须唯一且非空，`title` 必须非空；文本一律按纯文本显示。
   */
  ui: {
    showList(options: EftoListOptions): Promise<string | null>;
    /**
     * 声明式表单视图：用户确认返回字段值对象（文本 string / 布尔 boolean / 单选 string），
     * 取消返回 `null`。必填项缺失时窗口内提示、不提交。
     */
    showForm(options: EftoFormOptions): Promise<Record<string, string | boolean> | null>;
  };
  hideUI(): Promise<{ ok: boolean }>;
  hideMainWindow(): Promise<{ ok: boolean }>;
  showMainWindow(): Promise<{ ok: boolean }>;
  setSubTitle(text: string): boolean;
  closeWindow(name?: string): boolean;
  /** UI 页面专用：隐藏当前插件窗口 */
  hideWindow(): Promise<unknown>;

  /** 跳转（打开外部 URL 或内置页面）。**需 `file` 权限**（与 `openExternal` 同一类外部打开）。 */
  redirect(label: string, options?: Record<string, unknown>): Promise<unknown>;
  broadcast(channel: string, data?: unknown): boolean;
  sendToDefaultOutput(payload: unknown): boolean;
  sendToFocusWindow(text: string): boolean;

  copyText(text: string): boolean;
  pasteText(): string;
  /** 读剪贴板里的位图（main 进程可用），落成临时 PNG 并返回绝对路径。ai-chat 每次生成独立文件，没有图片时返回空字符串。 */
  pasteImage(): string;
  /** 本地图片预览（main 进程可用）：返回 data URL（大图会缩到 640px 内），空路径返回空字符串。
   * **需 `file` 权限**（宿主按调用方给的路径读盘，任意路径）。 */
  imagePreview(path: string): string;
  showNotification(text: string, sub?: string): boolean;
  hideNotification(): boolean;
  shellOpenPath(path: string): boolean;
  shellShowItemInFolder(path: string): boolean;
  openExternal(url: string): boolean;
  getPathByName(name: 'home' | 'desktop' | 'documents' | 'downloads' | 'data' | 'temp'): string;
  getPathForFile(file: unknown): string;
  quit(): boolean;
  relaunch(): never;

  /** UI 页面专用：原生文件选择框，取消时返回空数组 */
  pickFiles(): Promise<string[]>;
  /** UI 页面专用：文本文件读写。只放行 `pickFiles` 选中或系统拖入的路径。 */
  file: {
    /** 读取 UTF-8 文本；目录、非 UTF-8、超过 8 MiB 的文件会明确报错。 */
    read(path: string): Promise<{ path: string; content: string; bytes: number }>;
    /** 写回已授权的文件（UTF-8；原子写，超过 8 MiB 报错）。 */
    write(path: string, text: string): Promise<{ path: string; bytes: number }>;
    /** 另存为：原生保存框，用户选路径；取消返回 null。保存后该路径获得写权限。 */
    saveAs(name: string, text: string): Promise<string | null>;
  };
  /** UI 页面专用：系统文件拖入松手 */
  onFileDrop(cb: (paths: string[]) => void): unknown;
  /** UI 页面专用：拖拽进入/离开高亮 */
  onFileDrag(cb: (inside: boolean) => void): unknown;

  isDarkMode(): boolean;
  isLightMode(): boolean;
  /** 宿主平台是否为 Windows（等价于 `platform === 'win32'`，main 与 UI 页面均可用） */
  isWindows(): boolean;
  /** 宿主平台是否为 macOS（等价于 `platform === 'darwin'`） */
  isMacOS(): boolean;
  /** 宿主平台是否为 Linux（等价于 `platform === 'linux'`） */
  isLinux(): boolean;
  isMainProcess?(): boolean;
}

/** UI 页面里由宿主注入的 SDK（与 main 同名，实现走 IPC 命令）。 */
interface Window {
  efto: Efto;
}
