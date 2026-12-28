import { AppWindow, Box, Cloud, Monitor, Server, Smartphone, Tablet, Terminal, X, Plus, Trash2 } from "lucide-react";
import { useLayoutEffect, useId, useRef, type CSSProperties, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ruleKindLabels, type Environment, type Field, type FormValueType, type Options, type Rule, type TransformRules, type Variable } from "../shared/model";
import { ResizeHandle, useLayoutSize } from "./resize";
import { SelectMenu } from "./select-menu";

export function PlatformIcon({ icon, label }: { icon: string; label: string }) {
  const icons = { tablet: Tablet, web: AppWindow, monitor: Monitor, server: Server, terminal: Terminal, cube: Box, cloud: Cloud };
  const Symbol = icons[icon as keyof typeof icons] ?? Smartphone;
  return <span className="platform-mark" title={label} role="img" aria-label={label}>
    {icon === "apple" ? <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M17.05 12.3c.03 3.05 2.68 4.07 2.71 4.08-.02.07-.42 1.47-1.39 2.92-.84 1.25-1.72 2.5-3.1 2.53-1.35.03-1.79-.81-3.34-.81-1.54 0-2.03.78-3.31.84-1.33.05-2.36-1.35-3.21-2.6-1.73-2.55-3.07-7.2-1.28-10.33.89-1.55 2.47-2.52 4.19-2.55 1.31-.02 2.55.9 3.35.9s2.31-1.11 3.9-.95c.67.03 2.54.27 3.74 2.06-.1.06-2.24 1.33-2.22 3.91ZM14.48 4.62c.7-.86 1.18-2.05 1.05-3.22-.99.04-2.23.67-2.96 1.53-.65.76-1.23 1.98-1.07 3.13 1.11.09 2.27-.58 2.98-1.44Z"/></svg>
      : icon === "android" ? <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="m7.13 6.65-1.2-2.08a.5.5 0 0 1 .87-.5l1.22 2.11a8.2 8.2 0 0 1 7.96 0l1.22-2.11a.5.5 0 1 1 .87.5l-1.2 2.08A8.12 8.12 0 0 1 20.1 13H3.9a8.12 8.12 0 0 1 3.23-6.35ZM8.5 9.1a.9.9 0 1 0 0 1.8.9.9 0 0 0 0-1.8Zm7 0a.9.9 0 1 0 0 1.8.9.9 0 0 0 0-1.8ZM4 14h16v3.15A2.85 2.85 0 0 1 17.15 20H6.85A2.85 2.85 0 0 1 4 17.15V14Z"/></svg>
      : <Symbol size={15} strokeWidth={1.8} aria-hidden="true" />}
  </span>;
}

export function EnvironmentMark({ environment }: { environment?: Environment }) {
  const kind = environment?.kind ?? "none";
  const name = environment?.name.trim() || "未设置环境";
  const mark = Array.from(environment?.name.trim() ?? "")[0] ?? "–";
  return <span className={`env-mark ${kind}`} title={name} role="img" aria-label={name}>{mark}</span>;
}

export function Method({ method }: { method: string }) {
  return <span className={`method ${method.toLowerCase()}`}>{method}</span>;
}

export function Modal({ title, children, close, drawer = false }: { title: string; children: ReactNode; close: () => void; drawer?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const label = useId();
  useLayoutEffect(() => {
    const element = ref.current;
    const trigger = document.activeElement;
    heading.current?.setAttribute("autofocus", "");
    element?.showModal();
    heading.current?.focus({ preventScroll: true });
    return () => {
      element?.close();
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
    };
  }, []);
  return <dialog ref={ref} aria-labelledby={label} className={drawer ? "dialog drawer" : "dialog"} onCancel={(event) => { event.preventDefault(); close(); }}>
    <header className="dialog-header"><h2 id={label} ref={heading} tabIndex={-1}>{title}</h2><button className="icon-button" title="关闭" aria-label="关闭" onClick={close}><X size={18} /></button></header>
    {children}
  </dialog>;
}

const formTypes = [{ value: "text", label: "文本" }, { value: "number", label: "数字" },
  { value: "boolean", label: "布尔值" }, { value: "json", label: "JSON" }];
const multipartTypes = [...formTypes, { value: "file", label: "文件" }];
export const verbatimInput = { autoCapitalize: "none", autoCorrect: "off", spellCheck: false };

export function Fields({ items, change, formKind, columnGroup = "fields" }: {
  items: Field[]; change: (items: Field[], committed?: boolean) => void; formKind?: "form" | "multipart"; columnGroup?: string;
}) {
  const group = formKind ?? columnGroup;
  const [nameWidth, resizeName] = useLayoutSize(`${group}-name`);
  const [typeWidth, resizeType] = useLayoutSize(`${group}-type`);
  const header = useRef<HTMLDivElement>(null);
  const name = useRef<HTMLDivElement>(null);
  const type = useRef<HTMLDivElement>(null);
  const edit = (index: number, update: Partial<Field>, committed = false) => change(items.map((item, at) => at === index ? { ...item, ...update } : item), committed);
  return <div className={formKind ? "field-table typed-fields" : "field-table"}
    style={{ "--field-name": nameWidth ? `${nameWidth}px` : undefined, "--field-type": typeWidth ? `${typeWidth}px` : undefined } as CSSProperties}>
    <div className="field-head" ref={header}><span /><div className="resizable-col" ref={name}>名称
      <ResizeHandle axis="x" label="调整名称列宽" measure={() => name.current?.offsetWidth ?? 100}
        resize={(width) => resizeName(Math.max(80, Math.min(width, (header.current?.clientWidth ?? 360) - (type.current?.offsetWidth ?? 0) - 200)))} />
    </div>{formKind && <div className="resizable-col" ref={type}>类型
      <ResizeHandle axis="x" label="调整类型列宽" measure={() => type.current?.offsetWidth ?? 104}
        resize={(width) => resizeType(Math.max(85, Math.min(width, (header.current?.clientWidth ?? 360) - (name.current?.offsetWidth ?? 80) - 200)))} />
    </div>}<span>值</span><span /></div>
    {items.map((field, index) => {
      const isFile = formKind === "multipart" && field.file;
      return <div className="field-row" key={index}>
      <input aria-label={`启用第 ${index + 1} 项`} type="checkbox" checked={field.enabled} onChange={(event) => edit(index, { enabled: event.target.checked }, true)} />
      <input {...verbatimInput} aria-label="字段名称" value={field.name} onChange={(event) => edit(index, { name: event.target.value })} placeholder="name" />
      {formKind && <SelectMenu label="字段类型" value={isFile ? "file" : field.valueType ?? "text"}
        change={(kind) => {
          const file = kind === "file";
          const valueType = kind === "text" || file ? undefined : kind as FormValueType;
          const value = kind === "boolean" ? String(field.value === "true") : file !== isFile ? "" : field.value;
          edit(index, { file, valueType, value }, true);
        }} options={formKind === "multipart" ? multipartTypes : formTypes} />}
      {isFile ? <button className="file-choice" title={field.value} onClick={async () => {
          const file = await open({ multiple: false });
          if (typeof file === "string") edit(index, { value: file }, true);
        }}>{field.value.split(/[\\/]/).pop() || "选择文件…"}</button> :
        formKind && field.valueType === "boolean" ? <SelectMenu label="字段值" value={field.value}
          change={(value) => edit(index, { value }, true)} options={[{ value: "true", label: "true" }, { value: "false", label: "false" }]} /> :
        formKind && field.valueType === "json" ? <textarea {...verbatimInput} className="code-input" rows={2} aria-label="字段值" value={field.value}
          onChange={(event) => edit(index, { value: event.target.value })} placeholder='{"key":"value"}' /> :
          <input {...verbatimInput} aria-label="字段值" value={field.value} onChange={(event) => edit(index, { value: event.target.value })}
            inputMode={formKind && field.valueType === "number" ? "decimal" : undefined} placeholder={formKind && field.valueType === "number" ? "0" : "value"} />}
      <button className="icon-button" title="移除字段" aria-label="移除字段" onClick={() => change(items.filter((_, at) => at !== index), true)}><Trash2 size={14} /></button>
    </div>; })}
    <button className="subtle table-add" onClick={() => change([...items, { name: "", value: "", enabled: true, file: false }], true)}><Plus size={14} /> 添加字段</button>
  </div>;
}

export function Variables({ values, change }: { values: Variable[]; change: (items: Variable[]) => void }) {
  const edit = (index: number, patch: Partial<Variable>) => change(values.map((item, at) => at === index ? { ...item, ...patch } : item));
  return <div className="variables">
    {values.map((value, index) => <div className="variable-row" key={index}>
      <input {...verbatimInput} placeholder="变量名" aria-label="变量名" value={value.name} onChange={(event) => edit(index, { name: event.target.value })} />
      <input {...verbatimInput} placeholder={value.secret ? "密钥值" : "值"} aria-label="变量值" type={value.secret ? "password" : "text"} value={value.value} onChange={(event) => edit(index, { value: event.target.value })} />
      <label className="check"><input type="checkbox" checked={value.secret} onChange={(event) => edit(index, { secret: event.target.checked })} />保密</label>
      <button type="button" className="icon-button" title="移除变量" aria-label="移除变量" onClick={() => change(values.filter((_, at) => at !== index))}><Trash2 size={14} /></button>
    </div>)}
    <button type="button" className="subtle" onClick={() => change([...values, { name: "", value: "", secret: false }])}><Plus size={14} /> 添加变量</button>
  </div>;
}

export function RequestOptions({ options, change }: { options: Options; change: (options: Options, committed?: boolean) => void }) {
  return <div className="form-stack">
    <label className="form-row">请求超时 <div className="input-group"><input type="number" min={1} max={3600} value={options.timeout} onChange={(event) => change({ ...options, timeout: Number(event.target.value) })} /><span>秒</span></div></label>
    <label className="form-row">连接超时 <div className="input-group"><input type="number" min={1} max={3600} value={options.connectTimeout} onChange={(event) => change({ ...options, connectTimeout: Number(event.target.value) })} /><span>秒</span></div></label>
    <label className="check"><input type="checkbox" checked={options.redirects} onChange={(event) => change({ ...options, redirects: event.target.checked }, true)} /> 跟随同源重定向</label>
  </div>;
}

export function TransformRuleFields({ value, rules, change }: { value?: TransformRules; rules: Rule[]; change?: (rules: TransformRules) => void }) {
  return <section className="rule-steps" aria-label="规则执行顺序">
    {(["params", "header"] as const).map((kind, index) => {
      const candidates = rules.filter((rule) => rule.kind === kind);
      const selected = value?.[kind] ?? "";
      const current = candidates.find((rule) => rule.id === selected);
      return <div className="form-row" key={kind}>
        <span className="rule-step-label"><span className="rule-step-number" aria-hidden="true">{index + 1}</span>{ruleKindLabels[kind]}</span>
        {change ? <SelectMenu label={`${ruleKindLabels[kind]}规则`} value={selected}
          options={[{ value: "", label: "不运行" }, ...(selected && !current ? [{ value: selected, label: "未找到规则" }] : []),
            ...candidates.map((rule) => ({ value: rule.id, label: rule.name }))]}
          change={(id) => change({ ...value, [kind]: id || null })} />
          : <span className="rule-step-value ellipsis">{current?.name ?? (selected ? "未找到规则" : "未配置")}</span>}
      </div>;
    })}
  </section>;
}
