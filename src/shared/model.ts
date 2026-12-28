export type ThemeMode = "dark" | "light" | "system";
export type Appearance = { theme: ThemeMode; transparency: number | null; accent: string };
export type Preferences = { showEnvironment: boolean; showMethod: boolean; showPlatform: boolean; autoCheck: boolean; autoSave: boolean; sidebarCollapsed: boolean; appearance: Appearance };
export type Options = { timeout: number; connectTimeout: number; redirects: boolean };
export type Variable = { name: string; value: string; secret: boolean };
export type Environment = { id: string; name: string; kind: string; baseUrl: string; variables: Variable[] };
export type Tag = { id: string; name: string; icon: string; activeEnvironment: string | null; environments: Environment[] };
export type Project = { id: string; name: string; tags: Tag[]; defaultTag: string | null; sort: string; options: Options; variables: Variable[]; transforms?: TransformRules };
export type FormValueType = "number" | "boolean" | "json";
export type Field = { name: string; value: string; enabled: boolean; file: boolean; valueType?: FormValueType };
export type BodyKind = "none" | "json" | "text" | "form" | "multipart";
export type EndpointRow = { id: string; projectId: string | null; tagId: string | null; name: string; method: string };
export type Endpoint = EndpointRow & {
  path: string; query: Field[]; headers: Field[]; bodyKind: BodyKind;
  bodyValues: { json: string; text: string; form: Field[]; multipart: Field[] };
  authKind: string; authName: string; authValue: string; options: Options | null; inheritRule: boolean; transforms?: TransformRules;
};
export type RuleKind = "header" | "params";
export type TransformRules = { header?: string | null; params?: string | null };
export type Rule = { id: string; name: string; language: "js" | "python" | "bash"; code: string; kind: RuleKind };
export type Initial = { projects: Project[]; hasRootRequests: boolean; preferences: Preferences; version: string; repository: string | null };
export type Preview = { url: string; production: boolean; environmentId: string | null; environmentName: string | null };
export type Response = { status: number; statusText: string; elapsed: number; size: number; truncated: boolean; headers: [string, string][]; body: string };
export type History = { at: number; status: number; elapsed: number };
export type BackupPreview = { projects: string[]; requests: number; rules: number; includesSecrets: boolean };
export type Update = { version: string; notes: string | null };

export const defaultAppearance: Appearance = { theme: "dark", transparency: null, accent: "#ff2635" };
export const defaults: Preferences = { showEnvironment: true, showMethod: false, showPlatform: true, autoCheck: false, autoSave: false, sidebarCollapsed: false, appearance: defaultAppearance };
export const optionDefaults: Options = { timeout: 30, connectTimeout: 10, redirects: false };
export const methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "CONNECT", "TRACE"];
export const kinds = [["test", "测试"], ["stage", "预发布"], ["production", "正式"], ["custom", "自定义"]];
export const platforms = [["apple", "iOS"], ["android", "Android"], ["tablet", "iPad"], ["web", "Web"], ["monitor", "桌面"], ["terminal", "终端"], ["server", "服务器"], ["cube", "方盒"], ["cloud", "云"]];

export function uid() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (value) => value.toString(16).padStart(2, "0")).join("");
}
export function environment(name = "", kind = "custom"): Environment {
  return { id: uid(), name, kind, baseUrl: "", variables: [] };
}
export function tag(name: string, icon: string): Tag {
  const environments = kinds.slice(0, 3).map(([kind, label]) => environment(label, kind));
  return { id: uid(), name, icon, environments, activeEnvironment: environments[0].id };
}
export function project(): Project {
  const tags = platforms.slice(0, 4).map(([icon, label]) => tag(label, icon));
  return { id: uid(), name: "", tags, defaultTag: tags[0].id, sort: "name", options: { ...optionDefaults, timeout: 60 }, variables: [] };
}
export function endpoint(project?: Project): Endpoint {
  return {
    id: uid(), projectId: project?.id ?? null, tagId: project?.defaultTag ?? null, name: "", method: "GET", path: project ? "/" : "",
    query: [], headers: [], bodyKind: "none", bodyValues: { json: "", text: "", form: [], multipart: [] }, authKind: "none",
    authName: "", authValue: "", options: null, inheritRule: !!project,
  };
}
export const ruleKindLabels = { header: "Header", params: "请求参数" };
export const ruleSamples = {
  header: { "x-client": "demo", "x-token": "sample-only" },
  params: { params: [["page", "1"]], bodyKind: "json", body: { item: "demo" } },
  form: { params: [["page", "1"]], bodyKind: "form", body: { userId: "42", tag: ["red", "blue"] } },
};

export function ruleTemplate(kind: RuleKind, language: Rule["language"]) {
  if (language === "bash") return kind === "header" ? "process_request() {\n  cat\n}\n"
    : "process_request() {\n  local input\n  input=$(cat)\n  printf '%s\\n' '{}'\n}\n";
  if (language === "python") return kind === "header"
    ? 'def process_request(headers):\n    return {**headers, "x-client": "x-api"}\n'
    : 'def process_request(request):\n    return {"params": request["params"], "body": request["body"]}\n';
  return kind === "header"
    ? 'function process_request(headers) {\n  return { ...headers, "x-client": "x-api" };\n}\n'
    : 'function process_request({ params, body }) {\n  return { params, body };\n}\n';
}
