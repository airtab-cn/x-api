import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { confirm, open, save } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronRight, CircleHelp, Code2, Database, Download, Palette, Plus, RefreshCw, Save, Settings2, Shield, Trash2, Upload } from "lucide-react";
import { useEffect, useLayoutEffect, useState } from "react";
import { AppearanceFields, type AppearancePreview } from "./appearance";
import { defaultAppearance, type BackupPreview, type Initial, type Preferences, type Project, type Rule, type RuleKind, type Update, defaults, environment, kinds, platforms, ruleKindLabels, ruleSamples, ruleTemplate, tag, uid } from "../shared/model";
import { EnvironmentMark, Method, Modal, PlatformIcon, RequestOptions, TransformRuleFields, Variables, verbatimInput } from "./widgets";
import { SelectMenu } from "./select-menu";

export type Run = (action: () => Promise<void>) => Promise<void>;
type UpdateProgress = { phase: "downloading"; loaded: number; total: number | null } | { phase: "installing" };
const confirmAction = (message: string, okLabel = "继续") => confirm(message, { title: "x-api", kind: "warning", okLabel, cancelLabel: "取消" });

const languages = [
  { value: "js", label: "JavaScript · 受限" }, { value: "python", label: "Python 3 · 本机" }, { value: "bash", label: "Bash · 本机" },
];

export function ProjectEditor({ initial, close, commit, remove, rules, openRules, run }: {
  initial: Project; close: () => void; commit: (project: Project) => Promise<void>; remove?: () => Promise<void>;
  rules: Rule[]; openRules: (project: Project) => void; run: Run;
}) {
  const [draft, setDraft] = useState(initial);
  const [tagId, setTagId] = useState(initial.defaultTag ?? initial.tags[0]?.id);
  const [variables, setVariables] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const selected = draft.tags.find((item) => item.id === tagId);
  const patch = (values: Partial<Project>) => setDraft((project) => ({ ...project, ...values }));
  const patchTag = (changes: Partial<NonNullable<typeof selected>>) => setDraft((project) => ({
    ...project, tags: project.tags.map((item) => item.id === tagId ? { ...item, ...changes } : item),
  }));
  const saveProject = async () => {
    setBusy(true);
    try { await run(() => commit({ ...draft, name: draft.name.trim() })); }
    finally { setBusy(false); }
  };
  return <Modal title={remove ? "项目设置" : "新建项目"} close={close} drawer={!!remove}>
    <form className="dialog-form" onSubmit={(event) => { event.preventDefault(); void saveProject(); }}>
      <div className="dialog-scroll form-stack">
        <label className="form-row">项目名称 <input required maxLength={120} value={draft.name} onChange={(event) => patch({ name: event.target.value })} placeholder="例如：商城开放平台" /></label>
        <div className="form-row"><span>默认标签</span><SelectMenu label="默认标签" value={draft.defaultTag ?? ""} change={(tagId) => patch({ defaultTag: tagId || null })}
          options={[{ value: "", label: "新建接口时手动选择" }, ...draft.tags.map((item) => ({
            value: item.id, label: item.name, icon: <PlatformIcon icon={item.icon} label={item.name} />,
          }))]} /></div>
        <section className="settings-section">
          <h3>标签与环境</h3>
          <p className="muted">同一项目的不同终端可使用独立的 Base URL。</p>
          <div className="tag-row">{draft.tags.map((item) => <button type="button" key={item.id} className={item.id === tagId ? "chip selected" : "chip"} onClick={() => { setTagId(item.id); setVariables(null); }}>
            <PlatformIcon icon={item.icon} label={item.name} /> {item.name || "未命名"}
          </button>)}
          <button type="button" className="chip" onClick={() => {
            const added = tag("自定义", "cube");
            patch({ tags: [...draft.tags, added] }); setTagId(added.id); setVariables(null);
          }}><Plus size={14} /> 标签</button></div>
          {selected && <>
            <div className="tag-edit">
              <input aria-label="标签名称" value={selected.name} onChange={(event) => patchTag({ name: event.target.value })} required />
              <SelectMenu label="标签图标" value={selected.icon} change={(icon) => patchTag({ icon })}
                options={platforms.map(([icon, name]) => ({ value: icon, label: name, icon: <PlatformIcon icon={icon} label={name} /> }))} />
              <button type="button" className="icon-button" aria-label="删除标签" title="删除标签" onClick={() => {
                const remaining = draft.tags.filter((item) => item.id !== tagId);
                patch({ tags: remaining, defaultTag: draft.defaultTag === tagId ? null : draft.defaultTag });
                setTagId(remaining[0]?.id);
              }}><Trash2 size={15} /></button>
            </div>
            {selected.environments.map((item) => {
              const update = (patch: Partial<typeof item>) => patchTag({ environments: selected.environments.map((entry) => entry.id === item.id ? { ...entry, ...patch } : entry) });
              return <div className="env-card" key={item.id}>
                <div className="env-row">
                  <EnvironmentMark environment={item} />
                  <input aria-label="环境名称" required value={item.name} onChange={(event) => update({ name: event.target.value })} />
                  <input aria-label={`${item.name} Base URL`} type="url" placeholder="https://api.example.com/v1" value={item.baseUrl} onChange={(event) => update({ baseUrl: event.target.value })} />
                  <button type="button" className="icon-button" title="移除环境" aria-label="移除环境" onClick={() => patchTag({
                    environments: selected.environments.filter((entry) => entry.id !== item.id),
                    activeEnvironment: selected.activeEnvironment === item.id ? null : selected.activeEnvironment,
                  })}><Trash2 size={14} /></button>
                </div>
                <div className="env-meta">
                  <SelectMenu label="环境类型" value={item.kind} change={(kind) => update({ kind })}
                    options={kinds.map(([kind, label]) => ({ value: kind, label, icon: <EnvironmentMark environment={{ ...item, kind, name: label }} /> }))} />
                  <button type="button" className="subtle" onClick={() => setVariables(variables === item.id ? null : item.id)}>{item.variables.length ? `变量 · ${item.variables.length}` : "环境变量"}</button>
                  {item.id === selected.activeEnvironment && <span className="muted">当前使用</span>}
                </div>
                {variables === item.id && <Variables values={item.variables} change={(values) => update({ variables: values })} />}
              </div>;
            })}
            <div className="between"><button type="button" disabled={selected.environments.length >= 10} onClick={() => {
              const added = environment("自定义环境");
              patchTag({ environments: [...selected.environments, added], activeEnvironment: selected.activeEnvironment ?? added.id });
            }}><Plus size={15} /> 添加环境</button><span className="muted">{selected.environments.length} / 10 个环境</span></div>
          </>}
        </section>
        <section className="settings-section"><h3>请求默认值</h3><RequestOptions options={draft.options} change={(options) => patch({ options })} /></section>
        <section className="settings-section"><h3>项目变量</h3><Variables values={draft.variables} change={(values) => patch({ variables: values })} /></section>
        <section className="settings-section form-stack">
          <h3>默认前置规则</h3>
          <p className="muted">每类可选一条，按下方顺序执行。接口可以覆盖项目的默认选择。</p>
          <TransformRuleFields value={draft.transforms} rules={rules} change={(transforms) => patch({ transforms })} />
          <button type="button" className="subtle" onClick={() => openRules(draft)}>打开规则库</button>
        </section>
      </div>
      <footer className="dialog-footer">
        {remove && <button type="button" className="danger-text" disabled={busy} onClick={() => void run(remove)}>删除项目</button>}
        <div className="spacer" /><button type="button" onClick={close}>取消</button><button className="primary" type="submit" disabled={busy}>{busy ? "保存中…" : "保存项目"}</button>
      </footer>
    </form>
  </Modal>;
}

const ruleExamples = {
  header: {
    output: '{"x-client":"mobile", "x-token":"sample-only", "x-mode":"debug"}',
    change: "替换 x-client，保留 x-token，新增 x-mode。",
  },
  params: {
    output: '{"params":[["page","2"]], "body":{"item":"demo", "check":"demo"}}',
    change: "把 Params 的 page 改成 2，在 Body 中保留 item 并新增 check。",
  },
  form: {
    output: '{"body":{"userId":43,"tag":["green","blue"],"active":true}}',
    change: "发送 userId=43、两条 tag 和 active=true，查询参数沿用原值。",
  },
};

function RuleExample({ kind, formKind = "form" }: { kind: keyof typeof ruleSamples; formKind?: string }) {
  const example = ruleExamples[kind];
  const input = kind === "form" ? { ...ruleSamples.form, bodyKind: formKind } : ruleSamples[kind];
  return <dl className="rule-example">
    <dt>传给规则</dt><dd><code>{JSON.stringify(input)}</code></dd>
    <dt>规则返回</dt><dd><code>{example.output}</code></dd>
    <dt>发送效果</dt><dd>{example.change}</dd>
  </dl>;
}

export function RuleHelp({ close }: { close: () => void }) {
  return <Modal title="规则库说明" close={close}>
    <div className="dialog-scroll form-stack">
      <p>点击发送后，x-api 会先把当前请求的数据交给 <code>process_request</code>。你在函数里计算业务所需的值，例如签名或校验值，再按需替换已有字段或添加新字段。x-api 会用函数返回的数据发送本次请求。</p>
      <section className="settings-section"><h3>Header</h3>
        <p>函数收到这次请求的整组 Header，其中包括认证设置生成的请求头。处理完后，<strong>返回完整的 Header</strong>，把原样保留、替换和新增的字段一起返回。</p>
        <RuleExample kind="header" />
        <p className="muted">传入的 Header 名称统一为小写。单个值是字符串，同名多个值用字符串数组表示。</p>
      </section>
      <section className="settings-section"><h3>请求参数 · Params 和 Body</h3>
        <p>同一个函数会收到 <code>params</code>（URL 查询参数）和 <code>body</code>（请求正文），可以结合两部分的数据来计算。<strong>返回哪一部分，就整体替换哪一部分。</strong> 例如，只返回更新后的 <code>body</code>，查询参数就沿用原值。两部分都需要更新时，一起返回。</p>
        <RuleExample kind="params" />
        <p className="muted">用 <code>bodyKind</code> 判断正文类型。查询参数用 <code>[[名称, 值], …]</code> 表示。JSON 正文用 JSON 值，纯文本正文用字符串。</p>
      </section>
      <section className="settings-section"><h3>表单 Body</h3>
        <p><code>form</code> 和 <code>multipart</code> 都传入字段字典。单个值是字符串，同名字段用数组表示。可返回字符串、数字、布尔值或这些值的数组。空数组移除该字段。</p>
        <RuleExample kind="form" />
        <p className="muted">返回表单 Body 会整体替换非文件字段。Multipart 的文件交给应用上传。发送 JSON 对象或数组作为单个表单值时，先将它序列化为字符串。</p>
      </section>
      <section className="settings-section"><h3>函数约定</h3>
        <p>函数名固定为 <code>process_request</code>。JavaScript 和 Python 接收对象或字典，并同步返回处理结果。Bash 使用同名函数，从标准输入读取 JSON，只向标准输出写结果 JSON。</p>
        <p className="muted">保存并信任当前版本后，可以点「测一下」查看结果。两类规则同时使用时，先处理请求参数，再处理 Header。</p>
      </section>
    </div>
    <footer className="dialog-footer"><div className="spacer" /><button onClick={close}>关闭说明</button></footer>
  </Modal>;
}

export function RuleLibrary({ rules, reload, close, run, openHelp, draftReferences }: {
  rules: Rule[]; reload: () => Promise<void>; close: () => void; run: Run; openHelp: () => void; draftReferences: (id: string) => string[];
}) {
  const [draft, setDraft] = useState<Rule | null>(() => rules[0] ?? null);
  const [expanded, setExpanded] = useState({ header: true, params: true });
  const [trust, setTrust] = useState(false);
  const [sample, setSample] = useState(() => draft ? JSON.stringify(ruleSamples[draft.kind], null, 2) : "");
  const [sampleKind, setSampleKind] = useState("json");
  const [output, setOutput] = useState("");
  const [interpreter, setInterpreter] = useState("");
  const [removing, setRemoving] = useState(false);
  const saved = rules.find((rule) => rule.id === draft?.id);
  const unchanged = !!draft && !!saved && saved.name === draft.name && saved.language === draft.language && saved.code === draft.code;
  const dirty = !!draft && (saved ? !unchanged : !!draft.name.trim() || draft.language !== "js" || draft.code !== ruleTemplate(draft.kind, "js"));
  async function canLeaveRule() {
    return !dirty || await confirmAction("规则有未保存的修改，放弃修改？");
  }
  function selectRule(rule: Rule | null) {
    if (rule) setExpanded((current) => ({ ...current, [rule.kind]: true }));
    setDraft(rule);
    setSampleKind("json");
    setSample(rule ? JSON.stringify(ruleSamples[rule.kind], null, 2) : "");
    setOutput("");
  }
  async function editRule(rule: Rule) {
    if (removing || rule.id === draft?.id || !await canLeaveRule()) return;
    selectRule(rule);
  }
  async function removeRule() {
    if (!draft || removing) return;
    setRemoving(true);
    try {
      if (saved) {
        const usedBy = [...new Set([
          ...await invoke<string[]>("rule_references", { id: saved.id }),
          ...draftReferences(saved.id),
        ])];
        if (usedBy.length) {
          throw new Error(`规则正在被 ${usedBy.slice(0, 5).join("、")}${usedBy.length > 5 ? "等" : ""} 使用，请先解除引用再删除。`);
        }
        if (!await confirmAction(`删除规则「${saved.name}」？此操作不可撤销。`, "删除")) return;
        await invoke("delete_rule", { id: saved.id });
        selectRule(rules.find((rule) => rule.id !== saved.id && rule.kind === saved.kind) ?? rules.find((rule) => rule.id !== saved.id) ?? null);
        await reload();
      } else if (await canLeaveRule()) {
        selectRule(rules[0] ?? null);
      }
    } finally { setRemoving(false); }
  }
  function newRule(kind: RuleKind) {
    void run(() => editRule({ id: uid(), name: "", kind, language: "js", code: ruleTemplate(kind, "js") }));
  }
  useEffect(() => {
    if (!draft) return;
    let active = true;
    setTrust(false);
    if (unchanged) void invoke<boolean>("rule_trusted", { id: draft.id }).then((trusted) => { if (active) setTrust(trusted); }).catch(() => {});
    if (draft.language !== "js") void invoke<string | null>("get_interpreter", { language: draft.language }).then((path) => { if (active) setInterpreter(path ?? ""); }).catch(() => {});
    return () => { active = false; };
  }, [draft?.id, draft?.language, draft?.code, unchanged]);
  return <Modal title="规则库" close={() => void run(async () => { if (!removing && await canLeaveRule()) close(); })}>
    <div className="modal-layout rule-library"><nav className="modal-nav rule-list" aria-label="规则列表">
      <p className="muted rule-list-hint">每组可创建多条规则</p>
      {(["header", "params"] as const).map((kind) => {
        const group = rules.filter((rule) => rule.kind === kind);
        const label = ruleKindLabels[kind];
        return <section className="rule-group" key={kind} aria-label={`${label}规则组`}>
          <div className="rule-group-head">
            <button type="button" className="rule-group-toggle" aria-expanded={expanded[kind]}
              onClick={() => setExpanded((current) => ({ ...current, [kind]: !current[kind] }))}>
              {expanded[kind] ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
              <span>{label}</span><span className="rule-count">{group.length} 条</span>
            </button>
            <button type="button" className="icon-button rule-group-add" aria-label={`新建${label}规则`}
              title={`新建${label}规则`} onClick={() => newRule(kind)}><Plus size={16} /></button>
          </div>
          {expanded[kind] && <>
            {group.map((rule) => <button type="button" className={draft?.id === rule.id ? "rule-list-item active" : "rule-list-item"}
              aria-current={draft?.id === rule.id ? "true" : undefined} key={rule.id} onClick={() => void run(() => editRule(rule))}>
              <span className="ellipsis">{rule.name}</span>
            </button>)}
            {draft?.kind === kind && !saved && <p className="rule-list-item rule-list-draft ellipsis">{draft.name.trim() || "未命名规则"} · 未保存</p>}
            {!group.length && draft?.kind !== kind && <p className="muted rule-list-empty">暂无规则</p>}
          </>}
        </section>;
      })}
    </nav>{draft ? <section className="dialog-scroll form-stack" aria-label="规则编辑器">
      <div className="between"><h3>{saved ? "编辑规则" : "新建规则"}</h3><div className="inline-actions">
        <span className="rule-type">{ruleKindLabels[draft.kind]}</span>
        <button type="button" className="danger-text" disabled={removing} onClick={() => void run(removeRule)}><Trash2 size={14} />{saved ? "删除规则" : "放弃草稿"}</button>
      </div></div>
      <p className="muted">{draft.kind === "header"
        ? "把当前请求头交给函数计算。替换或添加字段后，返回完整的 Header。"
        : "函数可以结合 Params 和 Body 计算。返回更新后的 Params、Body 或两者，省略的部分沿用原值。"}</p>
      <label className="form-row">规则名称 <input value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} placeholder="例如：设备签名" /></label>
      <div className="form-row"><span>运行语言</span><SelectMenu label="运行语言" value={draft.language} options={languages} change={(value) => {
        const language = value as Rule["language"];
        if (language !== draft.language) setDraft({ ...draft, language, code: ruleTemplate(draft.kind, language) });
      }} /></div>
      {draft.language !== "js" && <section className="rule-runtime">
        <label htmlFor="rule-interpreter">解释器路径</label>
        <div className="rule-runtime-controls">
          <input id="rule-interpreter" value={interpreter} onChange={(event) => setInterpreter(event.target.value)} placeholder="本机可执行文件的绝对路径" />
          <button onClick={() => void run(async () => {
            const path = await open({ multiple: false, directory: false });
            if (typeof path === "string") setInterpreter(path);
          })}>浏览…</button>
          <button onClick={() => void run(async () => invoke("save_interpreter", { language: draft.language, executable: interpreter }))}>保存解释器</button>
        </div>
        <p className="warning">本机脚本以当前用户权限运行。Windows 上的 Bash 请选择 Git Bash。</p>
      </section>}
      <div className="rule-code-guide">
        <div className="between"><strong>固定函数 <code>process_request</code></strong><button type="button" className="icon-button" aria-label="规则库说明" title="规则库说明" onClick={openHelp}><CircleHelp size={15} /></button></div>
        <p className="muted">{draft.language === "bash" ? "标准输入 / 输出均为 JSON 对象。" : "接收一个对象，同步返回一个对象。"}</p>
        <RuleExample kind={draft.kind === "params" && sampleKind !== "json" ? "form" : draft.kind} formKind={sampleKind} />
      </div>
      <label className="form-stack">规则代码<textarea {...verbatimInput} className="code-input" rows={8} value={draft.code} onChange={(event) => setDraft({ ...draft, code: event.target.value })} /></label>
      <div className="inline-actions">
        <button className="primary" disabled={removing || !draft.name.trim() || unchanged} onClick={() => void run(async () => { await invoke("save_rule", { rule: draft }); await reload(); })}>保存规则</button>
        <button disabled={removing || !unchanged} onClick={() => void run(async () => {
          if (!trust && !await confirmAction(draft.language === "js" ? "信任当前代码版本？请先审查代码。" : "信任当前代码版本？本机脚本可以访问文件和网络。")) return;
          await invoke("trust_rule", { id: draft.id, trusted: !trust }); setTrust(!trust);
        })}>{trust ? "撤销信任" : "信任当前版本"}</button>
      </div>
      <section className="rule-test form-stack">
        {draft.kind === "params" && <div className="form-row"><span>样例正文类型</span>
          <SelectMenu label="样例正文类型" value={sampleKind} options={[
            { value: "json", label: "JSON" }, { value: "form", label: "x-www-form-urlencoded" }, { value: "multipart", label: "form-data" },
          ]} change={(kind) => {
            setSampleKind(kind);
            setSample(JSON.stringify(kind === "json" ? ruleSamples.params : { ...ruleSamples.form, bodyKind: kind }, null, 2));
            setOutput("");
          }} />
        </div>}
        <label className="form-stack">样例输入 JSON<textarea {...verbatimInput} className="code-input" rows={4} value={sample} onChange={(event) => setSample(event.target.value)} /></label>
        <div className="inline-actions">
          <button disabled={!trust || !unchanged} onClick={() => void run(async () => {
            setOutput("");
            try {
              setOutput(JSON.stringify(await invoke("test_rule", { id: draft.id, input: JSON.parse(sample) }), null, 2));
            } catch (error) {
              setOutput(error instanceof Error ? error.message : String(error));
            }
          })}>测一下</button>
          <span className="muted">只使用样例，不发送请求</span>
        </div>
        {output && <div><h3>测试结果</h3><pre className="output rule-output" aria-label="测试结果" tabIndex={0}>{output}</pre></div>}
      </section>
    </section> : <section className="rule-editor-empty">
      <Code2 size={26} aria-hidden="true" /><h3>创建一条规则</h3>
      <p className="muted">点击左侧分组旁的「＋」。规则保存后，再到项目或接口中选择使用。</p>
    </section>}</div>
  </Modal>;
}

export function AppSettings({ data, category, background, systemLight, previewAppearance, close, commit, reload, run, unsaved }: {
  data: Initial; category: string; background: string | null; systemLight: boolean; previewAppearance: (preview: AppearancePreview | null) => void;
  close: () => void; commit: (preferences: Preferences, background: string | null) => Promise<void>;
  reload: () => Promise<void>; run: Run; unsaved: boolean;
}) {
  const [tab, setTab] = useState(category);
  const [draft, setDraft] = useState(() => ({ ...data.preferences, appearance: data.preferences.appearance ?? defaultAppearance }));
  const [editedBackground, setDraftBackground] = useState<string | null>();
  const draftBackground = editedBackground === undefined ? background : editedBackground;
  const [update, setUpdate] = useState<Update | null>(null);
  const [updateState, setUpdateState] = useState("");
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [busy, setBusy] = useState(false);
  const [projectId, setProjectId] = useState("");
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  const [secrets, setSecrets] = useState(false);
  const [file, setFile] = useState("");
  const [preview, setPreview] = useState<BackupPreview | null>(null);
  const [backupState, setBackupState] = useState("");
  useEffect(() => {
    const unlisten = listen<UpdateProgress>("update-progress", ({ payload }) => setUpdateProgress(payload));
    return () => { void unlisten.then((cleanup) => cleanup()).catch(() => {}); };
  }, []);
  useLayoutEffect(() => {
    previewAppearance(tab === "appearance" ? { appearance: draft.appearance, background: draftBackground } : null);
  }, [tab, draft.appearance, draftBackground, previewAppearance]);
  const toggle = (key: Exclude<keyof Preferences, "appearance">) => setDraft((current) => ({ ...current, [key]: !current[key] }));
  async function execute(action: () => Promise<void>) {
    setBusy(true);
    try { await run(action); }
    finally { setBusy(false); }
  }
  const downloadPercent = updateProgress?.phase === "downloading" && updateProgress.total
    ? Math.min(100, Math.floor(updateProgress.loaded / updateProgress.total * 100)) : null;
  const updateStatus = updateProgress?.phase === "installing" ? "正在校验并安装…"
    : updateProgress?.phase === "downloading" ? (downloadPercent === null ? "正在下载…" : `正在下载 · ${downloadPercent}%`)
    : updateState || "检查是否有可用的新版本";
  return <Modal title="设置" close={() => { if (!busy) close(); }}>
    <div className="modal-layout">
      <nav className="modal-nav">
        <button className={tab === "appearance" ? "active" : ""} onClick={() => setTab("appearance")}><Palette size={16} /> 主题与背景</button>
        <button className={tab === "editing" ? "active" : ""} onClick={() => setTab("editing")}><Save size={16} /> 接口编辑</button>
        <button className={tab === "display" ? "active" : ""} onClick={() => setTab("display")}><Settings2 size={16} /> 接口列表</button>
        <button className={tab === "backup" ? "active" : ""} onClick={() => setTab("backup")}><Database size={16} /> 数据与备份</button>
        <button className={tab === "updates" ? "active" : ""} onClick={() => setTab("updates")}><RefreshCw size={16} /> 关于与更新</button>
      </nav>
      <div className="dialog-scroll form-stack">
        {tab === "appearance" && <AppearanceFields appearance={draft.appearance} background={draftBackground} systemLight={systemLight}
          change={(appearance) => setDraft((current) => ({ ...current, appearance }))} setBackground={setDraftBackground} busy={busy} run={execute} />}
        {tab === "editing" && <>
          <h2>接口编辑</h2>
          <div className="form-row"><span>自动保存接口</span><SelectMenu label="自动保存接口" value={draft.autoSave ? "yes" : "no"}
            options={[{ value: "yes", label: "是" }, { value: "no", label: "否" }]}
            change={(value) => setDraft((current) => ({ ...current, autoSave: value === "yes" }))} /></div>
          <p className="muted">开启后，输入框失焦或确认选项时保存当前标签的请求。关闭后可用「保存接口」或 ⌘S / Ctrl+S 保存。</p>
        </>}
        {tab === "display" && <>
          <h2>接口列表</h2><p className="muted">适用于所有项目，只影响列表显示。</p>
          <h3>接口列表显示</h3>
          {([["showMethod", "请求方式"], ["showEnvironment", "环境名称首字"], ["showPlatform", "平台标签"]] as const).map(([key, label]) =>
            <label className="check" key={key}><input type="checkbox" checked={draft[key]} onChange={() => toggle(key)} />{label}</label>)}
          <h3>列表预览</h3>
          <div className="row-preview">{draft.showMethod && <Method method="GET" />}{draft.showEnvironment && <EnvironmentMark environment={{ id: "", name: "测试", kind: "test", variables: [], baseUrl: "" }} />}
            {draft.showPlatform && <PlatformIcon icon="apple" label="iOS" />} 商品详情</div>
        </>}
        {tab === "backup" && <>
          <h2>数据与备份</h2><p className="muted">备份文件使用独立密码加密。导入会创建副本，来源规则默认停用。</p>
          <div className="form-row"><span>导出范围</span><SelectMenu label="导出范围" value={projectId} change={setProjectId}
            options={[{ value: "", label: "整个工作区（含临时目录）" }, ...data.projects.map((project) => ({ value: project.id, label: project.name }))]} /></div>
          <label className="form-row">备份密码 <input type="password" autoComplete="new-password" value={password} onChange={(event) => { setPassword(event.target.value); setPreview(null); }} /></label>
          <label className="form-row">确认导出密码 <input type="password" autoComplete="new-password" value={repeat} onChange={(event) => setRepeat(event.target.value)} /></label>
          <label className="check"><input type="checkbox" checked={secrets} onChange={(event) => setSecrets(event.target.checked)} />导出时包含标记为密钥的值</label>
          <p className="muted">写在 URL、Header、Body 或规则代码里的敏感值无法自动识别，导出前请自行检查。</p>
          <div className="inline-actions">
            <button disabled={busy || (!data.projects.length && !data.hasRootRequests) || password.length < 8 || repeat !== password} onClick={() => void execute(async () => {
              const path = await save({ defaultPath: "x-api.xapi", filters: [{ name: "x-api 加密备份", extensions: ["xapi"] }] });
              if (typeof path !== "string") return;
              await invoke("export_backup", { path, projectId: projectId || null, password, secrets });
              setBackupState("已导出加密备份"); setPassword(""); setRepeat(""); setPreview(null);
            })}><Download size={15} /> 导出备份</button>
            <button disabled={busy || !password} onClick={() => void execute(async () => {
              const path = await open({ multiple: false, filters: [{ name: "x-api 加密备份", extensions: ["xapi"] }] });
              if (typeof path !== "string") return;
              setPreview(null);
              const prepared = await invoke<BackupPreview>("preview_backup", { path, password });
              setFile(path); setPreview(prepared);
            })}><Upload size={15} /> 选择备份并预览</button>
          </div>
          {preview && <div className="update-card form-stack"><strong>{preview.projects.join("、") || "临时目录接口"}</strong><span className="muted">{preview.requests} 条接口 · {preview.rules} 条规则 · {preview.includesSecrets ? "包含密钥值" : "不含标记为密钥的值"}</span>
            <button className="primary" disabled={busy} onClick={() => void execute(async () => {
              await invoke("import_backup", { path: file, password });
              await reload(); setPreview(null); setFile(""); setPassword(""); setRepeat(""); setBackupState("导入完成，已创建副本");
            })}>导入为副本</button></div>}
          {backupState && <p role="status">{backupState}</p>}
        </>}
        {tab === "updates" && <>
          <h2>关于与更新</h2><div className="form-row"><span>当前版本</span><strong>v{data.version}</strong></div>
          <label className="check"><input type="checkbox" checked={draft.autoCheck} onChange={() => toggle("autoCheck")} />启动时检查更新</label>
            <div className="update-card form-stack">
              {update && <><strong>发现新版本 v{update.version}</strong>{update.notes && <p className="release-notes">{update.notes}</p>}</>}
              <p role="status" className="muted">{updateStatus}</p>
              {updateProgress?.phase === "downloading" && <progress aria-label="下载进度" max={100} value={downloadPercent ?? undefined} />}
              <div className="inline-actions"><button disabled={busy} onClick={() => void execute(async () => {
                setUpdateState("正在检查…"); setUpdate(null);
                try { const result = await invoke<Update | null>("check_update"); setUpdate(result); setUpdateState(result ? "安装前请保存未完成的编辑" : "已是最新版"); }
                catch (error) { setUpdateState("检查失败，可重试"); throw error; }
              })}><RefreshCw size={14} /> 检查更新</button>
              {update && <button className="primary" disabled={busy || unsaved} onClick={() => void execute(async () => {
                if (!await confirmAction(`安装 v${update.version} 后应用将重新启动。`)) return;
                setUpdateProgress({ phase: "downloading", loaded: 0, total: null });
                try { await invoke("install_update", { version: update.version }); }
                catch (error) { setUpdateState("更新失败，可检查新版本或重试安装"); throw error; }
                finally { setUpdateProgress(null); }
              })}>下载并安装</button>}</div>
              {unsaved && <p className="warning">请先保存或放弃未保存的请求编辑。</p>}
            </div>
        </>}
      </div>
    </div>
    <footer className="dialog-footer">
      {tab === "appearance" && <button disabled={busy} onClick={() => { setDraft({ ...draft, appearance: defaultAppearance }); setDraftBackground(null); }}>恢复默认</button>}
      {tab === "display" && <button onClick={() => setDraft({ ...draft, showEnvironment: defaults.showEnvironment, showMethod: defaults.showMethod, showPlatform: defaults.showPlatform })}>恢复默认</button>}
      <div className="spacer" /><button disabled={busy} onClick={close}>关闭</button>
      {tab !== "backup" && <button className="primary" disabled={busy} onClick={() => void execute(() => commit(draft, draftBackground))}>保存设置</button>}
    </footer>
  </Modal>;
}

export { confirmAction };
