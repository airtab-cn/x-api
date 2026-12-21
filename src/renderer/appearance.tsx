import { ImagePlus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { SelectMenu } from "./select-menu";
import { defaultAppearance, type Appearance, type ThemeMode } from "../shared/model";

export type AppearancePreview = { appearance: Appearance; background: string | null };
const blue = "#1e90ff";
const green = "#72f54a";

function isLight(theme: ThemeMode, systemLight: boolean) {
  return theme === "light" || (theme === "system" && systemLight);
}

function transparency(appearance: Appearance, light: boolean) {
  return appearance.transparency ?? (light ? 100 : 0);
}

function luminance(rgb: number[]) {
  return rgb.map((channel) => channel / 255).map((channel) => channel <= 0.04045
    ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4)
    .reduce((sum, channel, index) => sum + channel * [0.2126, 0.7152, 0.0722][index], 0);
}

export function useAppearance(appearance: Appearance, background: string | null) {
  const [systemLight, setSystemLight] = useState(() => matchMedia("(prefers-color-scheme: light)").matches);
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: light)");
    const change = () => setSystemLight(media.matches);
    media.addEventListener("change", change);
    change();
    return () => media.removeEventListener("change", change);
  }, []);
  useLayoutEffect(() => {
    const root = document.documentElement;
    const light = isLight(appearance.theme, systemLight);
    const alpha = transparency(appearance, light) / 100;
    const accent = /^#[0-9a-f]{6}$/i.test(appearance.accent) ? appearance.accent : defaultAppearance.accent;
    const exactAccent = [blue, green].includes(accent.toLowerCase());
    const rgb = [1, 3, 5].map((index) => Number.parseInt(accent.slice(index, index + 2), 16));
    const darkInk = luminance(rgb) >= 0.179;
    const base = luminance(light ? [246, 247, 250] : [0, 0, 0]);
    const mix = (amount: number) => rgb.map((channel) => Math.round(channel * (1 - amount) + (light ? 0 : 255) * amount));
    let readable = rgb;
    for (let step = 0; step <= 20; step++) {
      readable = mix(step / 20);
      const color = luminance(readable);
      if ((Math.max(color, base) + 0.05) / (Math.min(color, base) + 0.05) >= 5.2) break;
    }
    root.dataset.theme = light ? "light" : "dark";
    root.toggleAttribute("data-wallpaper", !!background && alpha > 0);
    root.toggleAttribute("data-exact-accent", exactAccent);
    root.toggleAttribute("data-custom-palette", accent.toLowerCase() !== defaultAppearance.accent);
    root.style.setProperty("--accent", accent);
    root.style.setProperty("--accent-ink", darkInk ? "#000" : "#fff");
    root.style.setProperty("--accent-hover-base", darkInk ? "#fff" : "#000");
    root.style.setProperty("--accent-readable", `rgb(${readable.join(",")})`);
    root.style.setProperty("--accent-text", exactAccent ? accent : `rgb(${readable.join(",")})`);
    root.style.setProperty("--wallpaper", background ? `url("${background}")` : "none");
    root.style.setProperty("--wallpaper-tint", `rgba(${light ? "246,247,250" : "0,0,0"},${1 - alpha})`);
  }, [appearance, background, systemLight]);
  return systemLight;
}

const themes = [{ value: "dark", label: "深色" }, { value: "light", label: "浅色" }, { value: "system", label: "跟随系统" }];
const accents = [
  { color: defaultAppearance.accent, label: "经典红" }, { color: blue, label: "道奇蓝" },
  { color: green, label: "青柠绿" }, { color: "#a560e0", label: "暮紫" }, { color: "#e18430", label: "琥珀" },
];
const acceptedImages = ["image/png", "image/jpeg", "image/webp"];

async function readBackground(file: File): Promise<string> {
  if (!acceptedImages.includes(file.type) || file.size > 8 * 1024 * 1024) {
    throw new Error("请选择 8 MB 以内的 PNG、JPEG 或 WebP 图片");
  }
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error("无法读取背景图片"));
    reader.readAsDataURL(file);
  });
  const image = new Image();
  image.src = data;
  await image.decode().catch(() => { throw new Error("无法解码背景图片"); });
  if (image.naturalWidth * image.naturalHeight > 25_000_000) throw new Error("图片总像素不能超过 2500 万");
  return data;
}

export function AppearanceFields({ appearance, background, systemLight, change, setBackground, busy, run }: AppearancePreview & {
  systemLight: boolean; change: (appearance: Appearance) => void; setBackground: (background: string | null) => void;
  busy: boolean; run: (action: () => Promise<void>) => Promise<void>;
}) {
  const fileInput = useRef<HTMLInputElement>(null);
  const alpha = transparency(appearance, isLight(appearance.theme, systemLight));
  return <>
    <h2>主题与背景</h2><p className="muted">更改会即时预览，保存后下次启动仍生效。</p>
    <div className="form-row"><span>颜色模式</span><SelectMenu label="颜色模式" value={appearance.theme} options={themes}
      change={(value) => { if (value !== appearance.theme) change({ ...appearance, theme: value as ThemeMode, transparency: null }); }} /></div>
    <section className="settings-section">
      <h3>背景</h3>
      <div className="wallpaper-setting">
        {background ? <img src={background} alt="背景图片预览" /> : <span className="muted">无背景图片</span>}
        <div className="inline-actions">
          <button type="button" disabled={busy} onClick={() => fileInput.current?.click()}><ImagePlus size={15} />{background ? "更换图片" : "上传图片"}</button>
          {background && <button type="button" className="subtle" disabled={busy} onClick={() => setBackground(null)}>移除图片</button>}
          <input ref={fileInput} type="file" hidden accept={acceptedImages.join(",")} aria-label="背景图片" onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (file) void run(async () => setBackground(await readBackground(file)));
          }} />
        </div>
      </div>
      <label className="form-row"><span>背景透明度</span>
        <div className="input-group opacity-control"><input aria-label="背景透明度" type="range" min={0} max={100} value={alpha}
          onChange={(event) => change({ ...appearance, transparency: Number(event.target.value) })} /><output>{alpha}%</output></div>
      </label>
      <p className="muted">0% 为纯色，100% 最大程度显示背景图片，不改变文字透明度。</p>
    </section>
    <section className="settings-section">
      <h3>主题配色</h3>
      <div className="theme-presets">
        {accents.map(({ color, label }) => <button key={color} className="theme-preset" type="button" title={color}
          style={{ "--swatch": color } as CSSProperties} aria-pressed={appearance.accent.toLowerCase() === color}
          onClick={() => change({ ...appearance, accent: color })}>
          <span className="theme-sample" aria-hidden="true"><i /><i /><i /></span>{label}
        </button>)}
      </div>
      <label className="input-group"><input type="color" aria-label="自定义主题色" value={appearance.accent}
        onChange={(event) => change({ ...appearance, accent: event.target.value })} /> 自定义配色</label>
    </section>
  </>;
}
