import { invoke } from "@tauri-apps/api/core";
import { Code2, Save, Terminal, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { methods, optionDefaults, type BodyKind, type Endpoint, type History, type Preview, type Project, type Response, type Rule, type Tag } from "../shared/model";
import type { Run } from "./panels";
import { ResizeHandle, useLayoutSize } from "./resize";
import { SelectMenu } from "./select-menu";
import { EnvironmentMark, Fields, PlatformIcon, RequestOptions, TransformRuleFields, verbatimInput } from "./widgets";

const tabs = ["Params", "Headers", "Body", "Auth", "前置处理", "选项"];
const bytes = (size: number) => size >= 1024 ? `${(size / 1024).toFixed(1)} KiB` : `${size} B`;
const methodOptions = methods.map((method) => ({ value: method, label: method }));
const bodyTabs: { value: BodyKind; label: string; title?: string }[] = [
  { value: "none", label: "无正文" }, { value: "json", label: "JSON" }, { value: "text", label: "文本" },
  { value: "multipart", label: "form-data", title: "支持文本字段和文件上传" },
  { value: "form", label: "x-www-form-urlencoded", title: "URL 编码的文本键值对" },
];
const authOptions = [{ value: "none", label: "无认证" }, { value: "bearer", label: "Bearer Token" },
  { value: "basic", label: "Basic Auth" }, { value: "key", label: "API Key · Header" }];

export type RequestView = { active?: string; responseTab?: string; pretty?: boolean; customRules?: boolean };

function ResponseHeaders({ headers }: { headers: Response["headers"] }) {
  const [width, resize] = useLayoutSize("response-header-name");
  const header = useRef<HTMLDivElement>(null);
  return <dl className="response-headers" style={{ "--response-header-name": width ? `${width}px` : undefined } as CSSProperties}>
    <div className="response-header-columns" ref={header}><div className="resizable-col">名称
      <ResizeHandle axis="x" label="调整响应头列宽"
        measure={() => header.current?.firstElementChild?.getBoundingClientRect().width ?? 125}
        resize={(size) => resize(Math.max(100, Math.min(size, (header.current?.clientWidth ?? 400) - 120)))} />
    </div><span>值</span></div>
    {headers.map(([name, value], index) => <div key={index}><dt>{name}</dt><dd>{value}</dd></div>)}
  </dl>;
}

export function RequestEditor({ draft, project, preview, previewError, view, changeView, patch, saveOnBlur, send, save, remove, changeEnvironment, openRules, rules, busy, stop, response, run }: {
  draft: Endpoint; project?: Project; preview: Preview | null; previewError: string; patch: (change: Partial<Endpoint>, committed?: boolean) => void;
  send: () => void; save: () => void; remove: () => void; changeEnvironment: (tag: Tag, id: string | null) => void;
  openRules: () => void; rules: Rule[]; busy: boolean; stop?: () => void; response: Response | null; run: Run;
  view?: RequestView; changeView: (view: RequestView) => void; saveOnBlur: () => void;
}) {
  const { active = "Params", responseTab = "正文", pretty = true, customRules = false } = view ?? {};
  const [history, setHistory] = useState<History[]>([]);
  const [addressHeight, resizeAddress] = useLayoutSize("address");
  const [requestHeight, resizeRequest] = useLayoutSize("request");
  const layout = useRef<HTMLDivElement>(null);
  const addressPanel = useRef<HTMLElement>(null);
  const requestPanel = useRef<HTMLElement>(null);
  const useOwnRules = customRules || !!(draft.transforms?.params || draft.transforms?.header);
  const ruleMode = project && draft.inheritRule ? "inherit" : useOwnRules ? "own" : "none";
  const tag = project?.tags.find((item) => item.id === draft.tagId);
  const environment = tag?.environments.find((item) => item.id === tag.activeEnvironment);
  const defaults = project?.options ?? optionDefaults;
  const { bodyKind, bodyValues } = draft;
  const bodyTabId = (kind: BodyKind) => `body-${draft.id}-${kind}`;
  const bodyPanelId = `body-panel-${draft.id}`;
  useEffect(() => {
    if (responseTab !== "历史") return;
    let current = true;
    void invoke<History[]>("request_history", { id: draft.id }).then((entries) => { if (current) setHistory(entries); }).catch(() => {});
    return () => { current = false; };
  }, [draft.id, response, responseTab]);
  let text = response?.body ?? "";
  if (pretty && response && !response.truncated && text.length <= 256 * 1024) {
    try { text = JSON.stringify(JSON.parse(text), null, 2); } catch { }
  }
  return <div ref={layout} className={project ? "request-layout project-request" : "request-layout"}
    style={{ "--address-size": addressHeight ? `${addressHeight}px` : undefined, "--request-size": requestHeight ? `${requestHeight}px` : undefined } as CSSProperties}
    onBlur={(event) => {
      if (event.target instanceof HTMLTextAreaElement || (event.target instanceof HTMLInputElement && event.target.type !== "checkbox")) saveOnBlur();
    }}>
    <section className="request-address" aria-label="请求地址" ref={addressPanel}>
      <div className="endpoint-title"><input aria-label="接口名称" title={draft.name || undefined} placeholder="未命名接口" value={draft.name} onChange={(event) => patch({ name: event.target.value })} />
        <div className="spacer" /><button className="save-request" disabled={busy} onClick={save}><Save size={15} /> 保存接口</button>
        <button className="icon-button row-delete" aria-label="删除接口" title="删除接口" disabled={busy} onClick={remove}><Trash2 size={16} /></button>
      </div>
      {project && <div className="request-context">
        <SelectMenu label="接口平台" value={draft.tagId ?? ""} change={(tagId) => patch({ tagId: tagId || null }, true)}
          options={[{ value: "", label: "选择标签" }, ...project.tags.map((item) => ({
            value: item.id, label: item.name, icon: <PlatformIcon icon={item.icon} label={item.name} />,
          }))]} />
        <SelectMenu label="请求环境" value={environment?.id ?? ""} disabled={!tag}
          change={(id) => { if (tag) changeEnvironment(tag, id || null); }}
          options={[{ value: "", label: "选择环境", icon: <EnvironmentMark /> }, ...(tag?.environments ?? []).map((item) => ({
            value: item.id, label: item.name, icon: <EnvironmentMark environment={item} />,
          }))]} />
        {environment?.kind === "production" && <span className="warning">生产请求需要确认</span>}
      </div>}
      <div className="sendbar"><div className="address">
        <SelectMenu className="request-method" label="请求方法" value={draft.method} change={(method) => patch({ method }, true)} options={methodOptions} />
        <textarea {...verbatimInput} rows={1} aria-label={project ? "接口路径" : "请求 URL"} placeholder={project ? "/products/42" : "https://example.com/products/42"}
          value={draft.path} onChange={(event) => patch({ path: event.target.value.replace(/[\r\n]/g, "") })}
          onKeyDown={(event) => { if (event.key === "Enter" && !event.nativeEvent.isComposing) { event.preventDefault(); if (!busy) send(); } }} />
      </div><button className="send-request" disabled={busy && !stop} onClick={busy ? stop : send}>{busy ? (stop ? "取消请求" : "准备发送…") : "发送"}</button></div>
      <div className={previewError ? "resolved warning" : "resolved"} title={preview?.url}>{preview?.url || previewError || (project || draft.path.trim() ? "正在解析地址…" : "请输入完整的 HTTP(S) 地址")}</div>
    </section>
    <ResizeHandle axis="y" label="调整请求地址高度" measure={() => addressPanel.current?.offsetHeight ?? 140}
      resize={(height) => resizeAddress(Math.max(112, Math.min(height, (layout.current?.clientHeight ?? 310) - 198)))} />
    <section className="request-area" aria-label="请求内容" ref={requestPanel}>
      <div className="tabbar" role="tablist" aria-label="请求配置">{tabs.map((tab) => <button role="tab" aria-selected={active === tab} className={active === tab ? "active" : ""} key={tab} onClick={() => changeView({ active: tab })}>{tab}</button>)}</div>
      <div className="request-content">
        {active === "Params" && <Fields key="params" columnGroup="params" items={draft.query} change={(query, committed) => patch({ query }, committed)} />}
        {active === "Headers" && <Fields key="headers" columnGroup="headers" items={draft.headers} change={(headers, committed) => patch({ headers }, committed)} />}
        {active === "Body" && <div className="form-stack">
          <div className="tabbar body-tabs" role="tablist" aria-label="正文类型" onKeyDown={(event) => {
            const index = bodyTabs.findIndex((tab) => tab.value === bodyKind);
            const count = bodyTabs.length;
            const next = event.key === "Home" ? 0 : event.key === "End" ? count - 1 :
              event.key === "ArrowLeft" ? (index + count - 1) % count : event.key === "ArrowRight" ? (index + 1) % count : -1;
            if (next < 0) return;
            event.preventDefault();
            event.currentTarget.querySelectorAll<HTMLButtonElement>("[role=tab]")[next]?.focus();
            patch({ bodyKind: bodyTabs[next].value }, true);
          }}>{bodyTabs.map(({ value, label, title }) => <button type="button" role="tab" key={value}
            id={bodyTabId(value)} aria-controls={bodyPanelId} aria-selected={bodyKind === value}
            tabIndex={bodyKind === value ? 0 : -1} className={bodyKind === value ? "active" : ""}
            title={title} onClick={() => patch({ bodyKind: value }, true)}>{label}</button>)}</div>
          <div role="tabpanel" className="form-stack" id={bodyPanelId} aria-labelledby={bodyTabId(bodyKind)}>
            {(bodyKind === "json" || bodyKind === "text") && <textarea {...verbatimInput} key={bodyKind} className="code-input" rows={8} aria-label="请求正文"
              placeholder={bodyKind === "json" ? "{}" : "请求正文"} value={bodyValues[bodyKind]}
              onChange={(event) => patch({ bodyValues: { ...bodyValues, [bodyKind]: event.target.value } })} />}
            {(bodyKind === "form" || bodyKind === "multipart") && <Fields key={bodyKind} items={bodyValues[bodyKind]} formKind={bodyKind}
              change={(fields, committed) => patch({ bodyValues: { ...bodyValues, [bodyKind]: fields } }, committed)} />}
          </div>
        </div>}
        {active === "Auth" && <div className="form-stack">
          <div className="form-row"><span>认证方式</span><SelectMenu label="认证方式" value={draft.authKind}
            change={(authKind) => patch({ authKind }, true)} options={authOptions} /></div>
          {["basic", "key"].includes(draft.authKind) && <label className="form-row">{draft.authKind === "basic" ? "用户名" : "Header 名称"} <input {...verbatimInput} value={draft.authName} onChange={(event) => patch({ authName: event.target.value })} /></label>}
          {draft.authKind !== "none" && <label className="form-row">认证值 <input {...verbatimInput} type="password" autoComplete="off" placeholder="{{TOKEN}}" value={draft.authValue} onChange={(event) => patch({ authValue: event.target.value })} /></label>}
        </div>}
        {active === "前置处理" && <div className="form-stack">
          <div className="form-row"><span>规则选择</span><SelectMenu label="规则选择" value={ruleMode}
            change={(value) => { if (value !== ruleMode) { changeView({ customRules: value === "own" }); patch({ inheritRule: value === "inherit", transforms: {} }, true); } }}
            options={[...(project ? [{ value: "inherit", label: "继承项目规则" }] : []),
              { value: "none", label: "不运行前置规则" }, { value: "own", label: "自定义此接口规则" }]} /></div>
          <p className="muted">每类可选一条；两类可同时启用，按下方顺序执行。</p>
          <TransformRuleFields rules={rules}
            value={ruleMode === "inherit" ? project?.transforms : ruleMode === "own" ? draft.transforms : undefined}
            change={ruleMode === "own" ? (transforms) => patch({ transforms }, true) : undefined} />
          <button className="subtle" onClick={openRules}><Code2 size={15} /> 打开规则库</button>
        </div>}
        {active === "选项" && <div className="form-stack">
          <label className="check"><input type="checkbox" checked={!!draft.options} onChange={(event) => patch({ options: event.target.checked ? defaults : null }, true)} /> {project ? "单独覆盖项目默认值" : "自定义请求选项"}</label>
          {draft.options ? <RequestOptions options={draft.options} change={(options, committed) => patch({ options }, committed)} /> :
            <p className="muted">请求 {defaults.timeout} 秒 · 连接 {defaults.connectTimeout} 秒 · {defaults.redirects ? "跟随同源重定向" : "不跟随重定向"}</p>}
        </div>}
      </div>
    </section>
    <ResizeHandle axis="y" label="调整请求与响应高度" measure={() => requestPanel.current?.offsetHeight ?? 180}
      resize={(height) => resizeRequest(Math.max(88, Math.min(height, (layout.current?.clientHeight ?? 310) - (addressPanel.current?.offsetHeight ?? 112) - 110)))} />
    <section className="response-area" aria-label="响应">
      <div className="response-toolbar"><h2>响应</h2>{response && <>
        <span className={response.status < 400 ? "status success" : "status failure"}>{response.status} {response.statusText}</span><span className="muted">{response.elapsed} ms</span><span className="muted">{response.truncated ? "≥ " : ""}{bytes(response.size)}</span></>}
        <div className="spacer" /><div className="segmented">{["正文", "响应头", "历史"].map((tab) => <button className={responseTab === tab ? "selected" : ""} key={tab} onClick={() => changeView({ responseTab: tab })}>{tab}</button>)}</div>
      </div>
      <div className="response-content">
        {responseTab === "历史" ? (history.length ? <div className="history">{history.map((entry, index) => <div key={index}><span>{new Date(entry.at * 1000).toLocaleString()}</span><b>{entry.status}</b><span>{entry.elapsed} ms</span></div>)}</div> : <p className="muted">暂无请求记录。这里只保存状态、时间和耗时。</p>)
          : responseTab === "响应头" ? (response ? <ResponseHeaders headers={response.headers} /> : <p className="muted">等待响应</p>)
          : response ? <><div className="inline-actions response-actions"><label className="check"><input type="checkbox" checked={pretty} onChange={(event) => changeView({ pretty: event.target.checked })} />格式化 JSON</label>
              <button className="subtle" onClick={() => void run(() => navigator.clipboard.writeText(response.body))}>复制预览</button></div>
              {response.truncated && <p className="warning">仅预览前 1 MiB</p>}<pre className="output">{text || "（空响应）"}</pre></>
            : <div className="response-placeholder"><Terminal size={22} /> <span>{busy ? "等待服务器返回…" : "发送请求后，响应会显示在这里。"}</span></div>}
      </div>
    </section>
  </div>;
}
