import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { message } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronRight, ChevronsDown, CircleAlert, CircleHelp, Code2, Copy, FileCode2, FilePlus2, Folder, FolderClock, FolderPlus, Github, Info, LockKeyhole, PanelLeftClose, PanelLeftOpen, Pencil, Plus, Search, Settings, SlidersHorizontal, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent } from "react";
import { createRoot } from "react-dom/client";
import { useAppearance, type AppearancePreview } from "./appearance";
import { AppSettings, ProjectEditor, RuleHelp, RuleLibrary, confirmAction, type Run } from "./panels";
import { RequestEditor, type RequestView } from "./request";
import { RowMenu, type MenuAnchor } from "./row-menu";
import { ResizeHandle, useLayoutSize } from "./resize";
import { SelectMenu } from "./select-menu";
import { defaultAppearance, type Endpoint, type EndpointRow, type Initial, type Preferences, type Preview, type Project, type Response, type Rule, type Tag, endpoint, project, uid } from "../shared/model";
import { EnvironmentMark, Method, PlatformIcon } from "./widgets";
import "./style.css";

const readable = (value: unknown) => value instanceof Error ? value.message : String(value);
const workspaceLogo = new URL("../../assets/branding/x-api-app.svg", import.meta.url).href;
const temporaryFolderName = "临时目录";
type Boot = { phase: "opening" | "unlocking" | "locked" | "failed" | "ready"; detail?: string };
type RowMenuEvent = MouseEvent<HTMLDivElement> | ReactKeyboardEvent<HTMLDivElement>;
type MenuTarget = { project: Project } | { request: EndpointRow };
type RequestTab = { draft: Endpoint; saved: string; response: Response | null; operation: string; sending: boolean; view?: RequestView };
type Workspace = { tabs: RequestTab[]; activeId: string };

function EndpointList({ project, query, selected, pending, preferences, revision, choose, remove, showMenu, filterTag, collapsed, busy }: {
  project?: Project; query: string; selected?: string; pending?: EndpointRow[]; preferences: Preferences; revision: number;
  choose: (endpoint: EndpointRow) => void; remove: (endpoint: EndpointRow) => void; showMenu: (event: RowMenuEvent, target: MenuTarget) => void;
  filterTag: string; collapsed: boolean; busy: boolean;
}) {
  const [rows, setRows] = useState<EndpointRow[]>([]);
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");
  const parameters = { projectId: project?.id ?? null, query, tagId: filterTag || null };
  useEffect(() => {
    let active = true;
    const timeout = window.setTimeout(() => {
      void invoke<EndpointRow[]>("list_requests", { ...parameters, offset: 0 }).then((rows) => {
        if (active) { setRows(rows); setMore(rows.length === 150); setError(""); }
      }, (error) => { if (active) setError(readable(error)); });
    }, query ? 120 : 0);
    return () => { active = false; window.clearTimeout(timeout); };
  }, [project?.id, project?.sort, query, revision, filterTag]);
  const visibleRows = pending?.length ? [...pending.filter((item) => !rows.some((row) => row.id === item.id)), ...rows] : rows;
  return <div className="endpoint-list">
    {visibleRows.map((row) => {
      const tag = project?.tags.find((item) => item.id === row.tagId);
      const environment = tag?.environments.find((item) => item.id === tag.activeEnvironment);
      return <div className="endpoint-line" key={row.id} onContextMenu={(event) => showMenu(event, { request: row })}
        onKeyDown={(event) => showMenu(event, { request: row })}>
        <button className={row.id === selected ? "endpoint-row active" : "endpoint-row"}
          title={row.name} aria-label={collapsed ? row.name : undefined}
          aria-current={row.id === selected ? "true" : undefined} aria-haspopup="menu" onClick={() => choose(row)}>
          {collapsed ? (preferences.showPlatform && tag ? <PlatformIcon icon={tag.icon} label={tag.name} /> : <FileCode2 size={16} />) : <>
            {preferences.showMethod && <Method method={row.method} />}{project && preferences.showEnvironment && <EnvironmentMark environment={environment} />}
            {preferences.showPlatform && tag && <PlatformIcon icon={tag.icon} label={tag.name} />}{!project && <FileCode2 size={16} aria-hidden="true" />}<span className="ellipsis">{row.name}</span>
          </>}
        </button>
        <button className="icon-button row-delete" title="删除接口" aria-label={`删除接口：${row.name}`}
          disabled={busy} onClick={() => remove(row)}><Trash2 size={14} /></button>
      </div>;
    })}
    {(project || query) && !collapsed && !visibleRows.length && !error && <p className="list-empty">{query || filterTag ? "没有匹配的接口" : "暂无接口"}</p>}
    {more && <button className="subtle more" title="加载更多" aria-label="加载更多" onClick={() => void invoke<EndpointRow[]>("list_requests", { ...parameters, offset: rows.length })
      .then((items) => { setRows((current) => [...current, ...items]); setMore(items.length === 150); }, (error) => setError(readable(error)))}>
      {collapsed ? <ChevronsDown size={16} /> : "加载更多"}</button>}
    {error && (collapsed ? <span role="alert" className="rail-error" title={error} aria-label={error}><CircleAlert size={16} /></span> : <p className="warning">{error}</p>)}
  </div>;
}

function App() {
  const [data, setData] = useState<Initial | null>(null);
  const [boot, setBoot] = useState<Boot>({ phase: "opening" });
  const [rules, setRules] = useState<Rule[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [expanded, setExpanded] = useState<string[]>([]);
  const [temporaryExpanded, setTemporaryExpanded] = useState(true);
  const [currentProject, setCurrentProject] = useState("");
  const [search, setSearch] = useState("");
  const [tagFilter, setTagFilter] = useState("");
  const [showListOptions, setShowListOptions] = useState(false);
  const [revision, setRevision] = useState(0);
  const [workspace, setWorkspace] = useState<Workspace>({ tabs: [], activeId: "" });
  const workspaceRef = useRef(workspace);
  const pendingSaves = useRef(new Map<string, { snapshot: string; task: Promise<void> }>());
  const activation = useRef(0);
  const [editor, setEditor] = useState<{ project: Project; existing: boolean } | null>(null);
  const [rowMenu, setRowMenu] = useState<{ anchor: MenuAnchor; target: MenuTarget } | null>(null);
  const closeRowMenu = useCallback(() => setRowMenu(null), []);
  const [settings, setSettings] = useState("");
  const [background, setBackground] = useState<string | null>(null);
  const [appearancePreview, setAppearancePreview] = useState<AppearancePreview | null>(null);
  const [library, setLibrary] = useState<{ project?: Project } | null>(null);
  const [ruleHelp, setRuleHelp] = useState(false);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [previewError, setPreviewError] = useState("");
  const [savingSidebar, setSavingSidebar] = useState(false);
  const [sidebarWidth, resizeSidebar] = useLayoutSize("sidebar");
  const sidebar = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const activeTabButton = useRef<HTMLButtonElement>(null);
  const systemLight = useAppearance(appearancePreview?.appearance ?? data?.preferences.appearance ?? defaultAppearance,
    appearancePreview ? appearancePreview.background : background);
  const collapsed = data?.preferences.sidebarCollapsed ?? false;
  const activeTab = workspace.tabs.find((tab) => tab.draft.id === workspace.activeId);
  const draft = activeTab?.draft;
  const busy = !!activeTab?.operation;
  const workspaceBusy = workspace.tabs.some((tab) => tab.operation);
  const projectSelected = data?.projects.find((project) => project.id === currentProject);
  const activeProject = data?.projects.find((project) => project.id === draft?.projectId);
  const settingsProject = activeProject ?? projectSelected;
  const temporaryDrafts = workspace.tabs.filter((tab) => tab.draft.projectId === null && !tab.saved)
    .map(({ draft }) => ({ ...draft, name: draft.name.trim() || "未命名接口" }));
  const showTemporaryFolder = data?.hasRootRequests || temporaryDrafts.length > 0;
  const temporaryOpen = temporaryExpanded || !!search;

  const run: Run = async (action) => {
    setError("");
    try { await action(); } catch (error) {
      const detail = readable(error);
      if (document.querySelector("dialog[open]")) {
        try { await message(detail, { title: "x-api", kind: "error" }); }
        catch { setError(detail); }
      } else setError(detail);
    }
  };
  async function refresh(allowKeychainPrompt = false) {
    const initial = await invoke<Initial>("initial", { allowKeychainPrompt });
    setData(initial); setRevision((value) => value + 1);
    return initial;
  }
  async function reloadRules() { setRules(await invoke<Rule[]>("list_rules")); }
  async function setSidebar(next: boolean, focusSearch = false) {
    if (!data || savingSidebar) return;
    setSavingSidebar(true);
    try {
      const preferences = { ...data.preferences, sidebarCollapsed: next };
      await invoke("save_preferences", { preferences });
      setData((current) => current ? { ...current, preferences } : current);
      if (focusSearch) requestAnimationFrame(() => searchRef.current?.focus());
    } finally { setSavingSidebar(false); }
  }
  function focusSidebarSearch() {
    if (collapsed) void run(() => setSidebar(false, true));
    else searchRef.current?.focus();
  }
  async function initialize(allowKeychainPrompt: boolean) {
    setBoot({ phase: allowKeychainPrompt ? "unlocking" : "opening" });
    let initial: Initial;
    try {
      initial = await refresh(allowKeychainPrompt);
    } catch (error) {
      const detail = readable(error);
      setBoot(detail === "XAPI_STORAGE_AUTH_REQUIRED"
        ? { phase: "locked", detail: allowKeychainPrompt ? "未获得授权。本地数据未被修改，可重新尝试。" : undefined }
        : { phase: "failed", detail });
      return;
    }
    setBoot({ phase: "ready" });
    if (initial.projects[0]) setExpanded([initial.projects[0].id]);
    void run(reloadRules);
    void invoke<string | null>("load_background").then(setBackground).catch(() => {});
    if (initial.preferences.autoCheck) {
      void invoke<{ version: string } | null>("check_update").then((update) => {
        if (update) setNotice(`发现新版本 v${update.version}，可在「关于与更新」安装。`);
      }).catch(() => {});
    }
  }
  useEffect(() => { void initialize(false); }, []);
  useEffect(() => {
    activeTabButton.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [workspace.activeId]);
  useEffect(() => {
    if (!notice) return;
    const timeout = window.setTimeout(() => setNotice(""), 4000);
    return () => window.clearTimeout(timeout);
  }, [notice]);
  useEffect(() => {
    if (!draft || (draft.projectId === null && !draft.path.trim())) {
      setPreview(null); setPreviewError(""); return;
    }
    let active = true;
    const timeout = window.setTimeout(() => void invoke<Preview>("preview_request", { request: draft })
      .then((value) => { if (active) { setPreview(value); setPreviewError(""); } },
        (error) => { if (active) { setPreview(null); setPreviewError(readable(error)); } }), 100);
    return () => { active = false; window.clearTimeout(timeout); };
  }, [draft, activeProject]);

  function updateWorkspace(change: (current: Workspace) => Workspace) {
    const next = change(workspaceRef.current);
    workspaceRef.current = next;
    setWorkspace(next);
  }
  function getTab(id: string) { return workspaceRef.current.tabs.find((tab) => tab.draft.id === id); }
  function updateTab(id: string, change: (tab: RequestTab) => RequestTab) {
    updateWorkspace((current) => ({ ...current, tabs: current.tabs.map((tab) => tab.draft.id === id ? change(tab) : tab) }));
  }
  function isDirty(tab: RequestTab) { return tab.saved !== JSON.stringify(tab.draft); }
  function selectProject(id: string) { setCurrentProject(id); setTagFilter(""); }
  function expand(id: string) { setExpanded((items) => items.includes(id) ? items : [...items, id]); }
  function activateTab(id: string) {
    const tab = getTab(id);
    if (!tab) return;
    activation.current++;
    if (workspaceRef.current.activeId !== id) {
      if (workspaceRef.current.activeId) autoSave(workspaceRef.current.activeId);
      setPreview(null); setPreviewError("");
      updateWorkspace((current) => ({ ...current, activeId: id }));
    }
    selectProject(tab.draft.projectId ?? "");
    if (tab.draft.projectId) expand(tab.draft.projectId);
    else setTemporaryExpanded(true);
  }
  function openTab(request: Endpoint, saved: boolean, activate = true) {
    if (!getTab(request.id)) {
      updateWorkspace((current) => ({ ...current, tabs: [...current.tabs, {
        draft: request, saved: saved ? JSON.stringify(request) : "", response: null, operation: "", sending: false,
      }] }));
    }
    if (activate) activateTab(request.id);
  }
  async function chooseRow(row: EndpointRow) {
    if (getTab(row.id)) { activateTab(row.id); return; }
    const selection = ++activation.current;
    const request = await invoke<Endpoint>("load_request", { id: row.id });
    openTab(request, true, selection === activation.current);
  }
  function newProject() { setEditor({ project: project(), existing: false }); }
  function openProjectSettings(target: Project) { setEditor({ project: target, existing: true }); }
  function showRowMenu(event: RowMenuEvent, target: MenuTarget) {
    if ("key" in event && !(event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))) return;
    const trigger = event.currentTarget.querySelector("button");
    if (!trigger) return;
    event.preventDefault();
    event.stopPropagation();
    const bounds = trigger.getBoundingClientRect();
    const position = "clientX" in event && (event.clientX || event.clientY)
      ? { left: event.clientX, top: event.clientY }
      : { left: bounds.left, top: bounds.bottom };
    setRowMenu({ anchor: { ...position, trigger }, target });
  }
  function renderRowMenu() {
    if (!rowMenu) return null;
    const { anchor, target } = rowMenu;
    const primary = "project" in target
      ? [{ label: "编辑", icon: <Pencil size={14} />, run: () => openProjectSettings(target.project) }]
      : [{ label: "复制", icon: <Copy size={14} />, run: () => void run(() => copyRequest(target.request)), disabled: busy }];
    const remove = "project" in target ? () => removeProject(target.project) : () => removeRequest(target.request);
    return <RowMenu anchor={anchor} label={"project" in target ? `项目：${target.project.name}` : `接口：${target.request.name}`}
      close={closeRowMenu} actions={[...primary, {
        label: "删除", icon: <Trash2 size={14} />, run: () => void run(remove), danger: true,
        disabled: "project" in target ? workspaceBusy : !!getTab(target.request.id)?.operation,
      }]} />;
  }
  async function newRequest(target: Project | null = projectSelected ?? null) {
    if (target && !target.tags.length) { openProjectSettings(target); throw new Error("请先创建一个终端标签"); }
    openTab(endpoint(target ?? undefined), false);
  }
  function dropTabs(shouldDrop: (tab: RequestTab) => boolean) {
    const current = workspaceRef.current;
    const remaining = current.tabs.filter((tab) => !shouldDrop(tab));
    if (remaining.length === current.tabs.length) return;
    const oldIndex = current.tabs.findIndex((tab) => tab.draft.id === current.activeId);
    const switchTab = !remaining.some((tab) => tab.draft.id === current.activeId);
    const nextId = switchTab ? remaining[Math.min(oldIndex, remaining.length - 1)]?.draft.id ?? "" : current.activeId;
    updateWorkspace(() => ({ tabs: remaining, activeId: switchTab ? "" : nextId }));
    if (nextId && switchTab) activateTab(nextId);
  }
  async function closeRequest(id: string) {
    if (id === workspaceRef.current.activeId) autoSave(id);
    await pendingSaves.current.get(id)?.task.catch(() => {});
    const tab = getTab(id);
    if (!tab || tab.operation) return;
    if (!isDirty(tab) || await confirmAction("有未保存的接口修改。放弃修改并关闭？")) dropTabs(({ draft }) => draft.id === id);
  }
  async function copyRequest(request: EndpointRow) {
    if (busy) return;
    const source = getTab(request.id)?.draft ?? await invoke<Endpoint>("load_request", { id: request.id });
    const suffix = " Copy";
    const name = Array.from(source.name.trim() || "未命名接口").slice(0, 120 - suffix.length).join("").trimEnd() + suffix;
    await invoke("save_request", { request: { ...source, id: uid(), name } });
    if (source.projectId === null && !data?.hasRootRequests) await refresh();
    else setRevision((value) => value + 1);
    setNotice("接口已复制");
  }
  async function removeRequest(request: EndpointRow) {
    if (getTab(request.id)?.operation || !await confirmAction(`删除接口「${request.name || "未命名接口"}」？此操作不可撤销。`, "删除")) return;
    await pendingSaves.current.get(request.id)?.task.catch(() => {});
    await invoke("delete_request", { id: request.id });
    dropTabs(({ draft }) => draft.id === request.id);
    if (request.projectId === null) await refresh();
    else setRevision((value) => value + 1);
    setNotice("接口已删除");
  }
  async function removeProject(project: Project) {
    if (workspaceBusy || !await confirmAction(`删除项目「${project.name}」及其所有接口？此操作不可撤销。`, "删除")) return;
    const projectTabs = workspaceRef.current.tabs.filter(({ draft }) => draft.projectId === project.id);
    await Promise.allSettled(projectTabs.map(({ draft }) => pendingSaves.current.get(draft.id)?.task));
    await invoke("delete_project", { id: project.id });
    if (currentProject === project.id) selectProject("");
    dropTabs(({ draft }) => draft.projectId === project.id);
    setExpanded((items) => items.filter((id) => id !== project.id));
    if (editor?.project.id === project.id) setEditor(null);
    await refresh();
    setNotice("项目已删除");
  }
  async function saveDraft(id = workspaceRef.current.activeId, automatic = false) {
    const tab = getTab(id);
    if (!tab) return;
    const request = tab.draft;
    if (!request.name.trim()) {
      if (automatic) return;
      document.querySelector<HTMLInputElement>(".endpoint-title input")?.focus();
      throw new Error("请先输入接口名称");
    }
    if (automatic && request.projectId && !request.tagId) return;
    const snapshot = JSON.stringify(request);
    const previous = pendingSaves.current.get(id);
    if (previous?.snapshot === snapshot) return previous.task;
    if (automatic && !previous && snapshot === tab.saved) return;
    const task = (previous?.task.catch(() => {}) ?? Promise.resolve()).then(async () => {
      await invoke("save_request", { request });
      updateTab(id, (tab) => ({ ...tab, saved: snapshot }));
      if (!request.projectId) setData((current) => current && !current.hasRootRequests ? { ...current, hasRootRequests: true } : current);
      setRevision((revision) => revision + 1);
      if (!automatic) setNotice("接口已保存");
    });
    pendingSaves.current.set(id, { snapshot, task });
    try { await task; }
    finally { if (pendingSaves.current.get(id)?.task === task) pendingSaves.current.delete(id); }
  }
  function autoSave(id: string) {
    if (data?.preferences.autoSave) void run(() => saveDraft(id, true));
  }
  async function sendDraft() {
    if (!draft || getTab(draft.id)?.operation) return;
    const operation = uid();
    updateTab(draft.id, (tab) => ({ ...tab, operation }));
    try {
      const target = await invoke<Preview>("preview_request", { request: draft });
      const transforms = draft.inheritRule ? activeProject?.transforms : draft.transforms;
      const ruleNote = transforms?.params ? "\n请求参数规则可能改写查询参数；主机和路径不变。" : "";
      if (target.production && !await confirmAction(`即将发送到正式环境：${target.environmentName}\n${draft.method} ${target.url}${ruleNote}`)) return;
      if (data?.preferences.autoSave) await saveDraft(draft.id, true);
      updateTab(draft.id, (tab) => ({ ...tab, sending: true, response: null }));
      const result = await invoke<Response>("send_request", { request: draft, operation, confirmedEnvironment: target.production ? target.environmentId : null });
      updateTab(draft.id, (tab) => ({ ...tab, response: result }));
    } finally { updateTab(draft.id, (tab) => ({ ...tab, operation: "", sending: false })); }
  }
  async function setEnvironment(tag: Tag, id: string | null) {
    if (!activeProject) return;
    await invoke("save_project", { project: { ...activeProject, tags: activeProject.tags.map((item) =>
      item.id === tag.id ? { ...item, activeEnvironment: id } : item) } });
    await refresh();
  }
  useEffect(() => {
    const unlisten = listen<string>("native-menu", ({ payload }) => {
      if (payload === "settings") setSettings("appearance");
      if (payload === "updates") setSettings("updates");
      if (payload === "new-project") newProject();
      if (payload === "new-request") void run(newRequest);
    });
    function key(event: KeyboardEvent) {
      if (!event.metaKey && !event.ctrlKey) return;
      const dialog = document.querySelector("dialog[open]");
      if (!dialog && (event.code === "KeyS" || event.key.toLowerCase() === "s") && draft && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        if (!busy && !event.repeat) void run(() => saveDraft());
      }
      if (!dialog && event.key === "f") { event.preventDefault(); focusSidebarSearch(); }
      if (!dialog && event.key === "Enter" && draft) { event.preventDefault(); void run(sendDraft); }
      if (event.key === ",") { event.preventDefault(); setSettings("appearance"); }
    }
    window.addEventListener("keydown", key);
    return () => { window.removeEventListener("keydown", key); void unlisten.then((cleanup) => cleanup()).catch(() => {}); };
  }, [draft, projectSelected, busy, collapsed, data, savingSidebar]);

  return <main className={collapsed ? "workbench compact-sidebar" : "workbench"}
    style={{ "--sidebar-size": sidebarWidth ? `${sidebarWidth}px` : undefined } as React.CSSProperties}>
    <aside className="sidebar" aria-label="项目侧栏" ref={sidebar}>
      <div className="project-tools">
        <div className="sidebar-title">
          {!collapsed && <h1>项目</h1>}
          <button className="icon-button" title="新建接口" aria-label="新建接口" disabled={!data} onClick={() => void run(newRequest)}><Plus size={18} /></button>
          <button className="icon-button" title="新建项目" aria-label="新建项目" onClick={newProject} disabled={!data}><FolderPlus size={18} /></button>
          <button className="icon-button sidebar-toggle" aria-expanded={!collapsed} aria-controls="project-tree"
            title={collapsed ? "展开侧栏" : "收起侧栏"} aria-label={collapsed ? "展开侧栏" : "收起侧栏"}
            disabled={!data || savingSidebar} onClick={() => void run(() => setSidebar(!collapsed))}>
            {collapsed ? <PanelLeftOpen size={17} /> : <PanelLeftClose size={17} />}
          </button>
          {collapsed && <button className="icon-button" title="搜索接口" aria-label="搜索接口" disabled={savingSidebar} onClick={focusSidebarSearch}><Search size={17} /></button>}
        </div>
        {!collapsed && <div className="search-row">
          <label className="search"><Search size={16} /><input ref={searchRef} type="search" placeholder="搜索接口" aria-label="搜索接口" value={search} onChange={(event) => setSearch(event.target.value)} /></label>
          {projectSelected && <button className={showListOptions || tagFilter ? "icon-button list-toggle active" : "icon-button list-toggle"}
            aria-label="排序与筛选" title="排序与筛选" aria-expanded={showListOptions} aria-controls={showListOptions ? "list-options" : undefined}
            onClick={() => setShowListOptions(!showListOptions)}><SlidersHorizontal size={16} /></button>}
        </div>}
        {!collapsed && showListOptions && projectSelected && <div className="list-options" id="list-options">
          <SelectMenu label="项目接口排序" value={projectSelected.sort}
            options={[{ value: "name", label: "按名称" }, { value: "tag", label: "按标签" }]}
            change={(sort) => void run(async () => { await invoke("save_project", { project: { ...projectSelected, sort } }); await refresh(); })} />
          <SelectMenu label="按终端过滤当前项目" value={tagFilter} change={setTagFilter}
            options={[{ value: "", label: "全部标签" }, ...projectSelected.tags.map((tag) => ({ value: tag.id, label: tag.name }))]} />
        </div>}
      </div>
      <div className="project-tree" id="project-tree" aria-label="项目列表">
        {data && showTemporaryFolder && <section className="project-group" aria-label={temporaryFolderName}>
          <div className="project-line">
            <button className="project-row" title={temporaryFolderName} aria-label={temporaryFolderName} aria-expanded={temporaryOpen} onClick={() => {
              setTemporaryExpanded((open) => currentProject ? true : !open);
              selectProject("");
            }}>
              {!collapsed && (temporaryOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />)}<FolderClock size={17} />
              {!collapsed && <span className="ellipsis">{temporaryFolderName}</span>}
            </button>
            {!collapsed && <button className="icon-button project-add" title="在临时目录新建接口" aria-label="在临时目录新建接口"
              onClick={() => void run(() => newRequest(null))}><Plus size={15} /></button>}
          </div>
          {temporaryOpen && <EndpointList query={search} collapsed={collapsed} selected={draft?.id} pending={temporaryDrafts} showMenu={showRowMenu}
            preferences={data.preferences} revision={revision} filterTag="" busy={workspaceBusy} choose={(row) => void run(() => chooseRow(row))} remove={(row) => void run(() => removeRequest(row))} />}
        </section>}
        {data?.projects.map((project) => {
          const open = expanded.includes(project.id) || !!search;
          return <section key={project.id} className="project-group">
            <div className="project-line" onContextMenu={(event) => showRowMenu(event, { project })}
              onKeyDown={(event) => showRowMenu(event, { project })}>
              <button className={currentProject === project.id ? "project-row selected" : "project-row"} aria-expanded={open} aria-haspopup="menu"
                title={project.name} aria-label={project.name} onClick={() => {
                if (currentProject === project.id && expanded.includes(project.id)) {
                  selectProject(""); setExpanded((items) => items.filter((id) => id !== project.id));
                } else { selectProject(project.id); expand(project.id); }
              }}>{!collapsed && (open ? <ChevronDown size={13} /> : <ChevronRight size={13} />)}<Folder size={17} />
                {!collapsed && <span className="ellipsis">{project.name}</span>}</button>
              {!collapsed && <button className="icon-button project-add" title="在此项目新建接口" aria-label={`在 ${project.name} 新建接口`}
                onClick={() => void run(() => newRequest(project))}><Plus size={15} /></button>}
              <button className="icon-button row-delete" title="删除项目" aria-label={`删除项目：${project.name}`}
                disabled={workspaceBusy} onClick={() => void run(() => removeProject(project))}><Trash2 size={14} /></button>
            </div>
            {open && data && <EndpointList project={project} query={search} collapsed={collapsed} selected={draft?.id} preferences={data.preferences} revision={revision} filterTag={currentProject === project.id ? tagFilter : ""} busy={workspaceBusy} showMenu={showRowMenu} choose={(row) => void run(() => chooseRow(row))} remove={(row) => void run(() => removeRequest(row))} />}
          </section>;
        })}
        {!collapsed && data && !data.projects.length && !showTemporaryFolder && <p className="list-empty">项目和接口仅保存在本机。</p>}
      </div>
      <div className="sidebar-footer">
        <div className="rule-library-entry">
          <button className="subtle" disabled={!data} title="规则库" aria-label="规则库" onClick={() => setLibrary({})}><Code2 size={17} />{!collapsed && "规则库"}</button>
          <button className="icon-button" title="规则库说明" aria-label="规则库说明" onClick={() => setRuleHelp(true)}><CircleHelp size={15} /></button>
        </div>
        <button className="subtle" disabled={!data} title="设置" aria-label="设置" onClick={() => setSettings("appearance")}><Settings size={17} />{!collapsed && "设置"}</button>
        <div className="build-meta">{collapsed ?
          <button className="subtle" title={data ? `关于 x-api · v${data.version}` : "关于 x-api"} aria-label="关于与更新" onClick={() => setSettings("updates")}><Info size={16} /></button> :
          <span>{data ? `v${data.version}` : "x-api"}</span>}
          <button className="subtle" disabled={!data?.repository} aria-label="GitHub" title={data?.repository ?? "当前构建未配置仓库地址"} onClick={() => void run(async () => { if (data?.repository) await openUrl(data.repository); })}>
            <Github size={16} /></button></div>
      </div>
    </aside>
    {!collapsed && <ResizeHandle axis="x" label="调整项目侧栏宽度" measure={() => sidebar.current?.offsetWidth ?? 240}
      resize={(width) => resizeSidebar(Math.max(180, Math.min(width, window.innerWidth - 420)))} />}
    <div className="main-panel">
      <header className="workspace-bar">
        {workspace.tabs.length > 0 && <div className="request-tabs" role="tablist" aria-label="打开的接口">
          {workspace.tabs.map((tab, index) => {
            const id = tab.draft.id;
            const active = workspace.activeId === id;
            const name = tab.draft.name || "新建接口";
            const folder = data?.projects.find((project) => project.id === tab.draft.projectId)?.name ?? temporaryFolderName;
            return <div className={active ? "request-tab active" : "request-tab"} key={id} role="presentation">
              <button className="request-tab-label" id={`request-tab-${id}`} ref={active ? activeTabButton : undefined}
                role="tab" aria-selected={active} aria-controls={active ? "request-panel" : undefined} tabIndex={active ? 0 : -1}
                title={`${folder} · ${name}`} onClick={() => activateTab(id)} onKeyDown={(event) => {
                  const count = workspace.tabs.length;
                  const next = event.key === "Home" ? 0 : event.key === "End" ? count - 1 :
                    event.key === "ArrowLeft" ? (index + count - 1) % count : event.key === "ArrowRight" ? (index + 1) % count : -1;
                  if (next < 0) return;
                  event.preventDefault();
                  const target = workspace.tabs[next].draft.id;
                  activateTab(target);
                  document.getElementById(`request-tab-${target}`)?.focus();
                }}>
                <Method method={tab.draft.method} /><span className="ellipsis">{name}</span>
                {isDirty(tab) && <span title="未保存" className="dirty" />}
              </button>
              <button className="icon-button" title="关闭接口" aria-label={`关闭接口：${name}`} disabled={!!tab.operation}
                onClick={() => void run(() => closeRequest(id))}><X size={14} /></button>
            </div>;
          })}
        </div>}
        <button className="icon-button" title="新建接口" aria-label="工作区新建接口" disabled={!data} onClick={() => void run(newRequest)}><Plus size={18} /></button>
        <div className="spacer" />
        <button className="icon-button" title="项目设置" aria-label="项目设置" disabled={!settingsProject} onClick={() => { if (settingsProject) openProjectSettings(settingsProject); }}><Settings size={17} /></button>
      </header>
      <section className="workspace-frame" aria-label="API 工作区" id={draft ? "request-panel" : undefined}
        role={draft ? "tabpanel" : undefined} aria-labelledby={draft ? `request-tab-${draft.id}` : undefined}>
      {draft && activeTab ? <RequestEditor key={draft.id} draft={draft} project={activeProject} preview={preview} previewError={previewError}
        view={activeTab.view} changeView={(view) => updateTab(draft.id, (tab) => ({ ...tab, view: { ...tab.view, ...view } }))}
        patch={(change, committed) => {
          updateTab(draft.id, (tab) => ({ ...tab, draft: { ...tab.draft, ...change } }));
          if (committed) autoSave(draft.id);
        }} saveOnBlur={() => autoSave(draft.id)} rules={rules} openRules={() => setLibrary({})}
        save={() => void run(() => saveDraft(draft.id))} send={() => void run(sendDraft)} busy={busy} response={activeTab.response} run={run}
        changeEnvironment={(tag, id) => void run(() => setEnvironment(tag, id))}
        stop={activeTab.sending ? () => void run(() => invoke("cancel_request", { operation: activeTab.operation })) : undefined}
        remove={() => void run(() => removeRequest(draft))} /> :
        <div className={data ? "empty-workbench ready" : "empty-workbench"}>
          <div className="workspace-intro" aria-live="polite">
            {data ? <>
              <img className="workspace-logo" alt="" width={76} height={76} src={workspaceLogo} />
              <h2>API 工作区</h2>
              <div className="workspace-actions">
                <button className="primary" onClick={() => void run(newRequest)}><FilePlus2 size={16} /> 新建接口</button>
                <button onClick={newProject}><FolderPlus size={16} /> 新建项目</button>
              </div>
            </> : <>
              <span className="eyebrow"><LockKeyhole size={13} /> 加密存储</span>
              <h2>{boot.phase === "locked" ? "本地存储已锁定" : boot.phase === "failed" ? "无法打开本地存储" :
                boot.phase === "unlocking" ? "等待系统授权" : "正在打开本地存储…"}</h2>
              <p>{boot.phase === "locked" ? "macOS 需要确认本应用有权读取加密密钥。只有在你点击解锁后，系统才会询问授权。" :
                boot.phase === "unlocking" ? "请在 macOS 钥匙串窗口允许或拒绝访问。x-api 不会接收你的登录密码。" :
                boot.phase === "failed" ? boot.detail : "正在读取此设备上的工作区。"}</p>
              {boot.phase === "locked" && <>
                <button className="primary" onClick={() => void initialize(true)}>解锁本地存储</button>
                {boot.detail && <p className="privacy">{boot.detail}</p>}
              </>}
              {boot.phase === "failed" && <button onClick={() => void initialize(false)}>重试</button>}
            </>}
          </div>
        </div>}
      </section>
    </div>
    {renderRowMenu()}
    {error && <div className="toast error" role="alert"><CircleAlert size={18} /><span>{error}</span><button className="icon-button" aria-label="关闭错误提示" onClick={() => setError("")}><X size={15} /></button></div>}
    {notice && !error && <div className="toast" role="status">{notice}<button className="icon-button" aria-label="关闭通知" onClick={() => setNotice("")}><X size={15} /></button></div>}
    {editor && <ProjectEditor key={editor.project.id} initial={editor.project} rules={rules} openRules={(project) => setLibrary({ project })} close={() => setEditor(null)} run={run}
      commit={async (project) => {
        await invoke("save_project", { project });
        selectProject(project.id); expand(project.id); await refresh(); setEditor(null);
        setNotice(editor.existing ? "项目设置已保存" : "项目已创建");
      }}
      remove={editor.existing ? () => removeProject(editor.project) : undefined} />}
    {settings && data && <AppSettings data={data} category={settings} background={background} systemLight={systemLight} previewAppearance={setAppearancePreview}
      close={() => { setAppearancePreview(null); setSettings(""); }}
      commit={async (preferences, nextBackground) => {
        await invoke("save_preferences", { preferences, background: nextBackground === background ? null : nextBackground ?? "" });
        setBackground(nextBackground);
        setData((current) => current ? { ...current, preferences } : current);
        setAppearancePreview(null); setSettings(""); setNotice("设置已保存");
      }}
      reload={async () => { await refresh(); await reloadRules(); }} unsaved={workspace.tabs.some(isDirty) || workspaceBusy} run={run} />}
    {library && <RuleLibrary rules={rules} reload={reloadRules} close={() => setLibrary(null)} run={run} openHelp={() => setRuleHelp(true)}
      draftReferences={(id) => {
        const references = workspaceRef.current.tabs.filter((tab) =>
          isDirty(tab) && (tab.draft.transforms?.header === id || tab.draft.transforms?.params === id))
          .map(({ draft }) => `接口草稿「${draft.name || "未命名接口"}」`);
        const project = library.project;
        if (project?.transforms?.header === id || project?.transforms?.params === id) {
          references.push(`项目草稿「${project.name || "未命名项目"}」`);
        }
        return references;
      }} />}
    {ruleHelp && <RuleHelp close={() => setRuleHelp(false)} />}
  </main>;
}

createRoot(document.getElementById("root")!).render(<App />);
