import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type BackgroundKind, type Clip, type RecordingFx, type SmartCamera, type StyleBlock, type Ticks } from "../bindings";
import { formatTimecode, secs, ticks } from "../lib/editor";
import { Check, ColorField, Section, Select, Slider } from "./controls";

const SMART_DEFAULT: SmartCamera = { frameFace: false, framing: [], hideWhenSilent: false, silenceSecs: 5, speech: [], avoidCursor: false, avoid: [], analyzed: false };

/**
 * E24 (v2): webcam thông minh — đóng khung theo mặt, tự ẩn khi im lặng, né con trỏ. Phân tích một lần
 * (chạy nền, có tiến độ / hủy), kết quả lưu kèm clip; bật / tắt từng phần không phải phân tích lại.
 */
export function SmartCameraSection(props: { clip: Clip; fx: RecordingFx; set: (patch: (f: RecordingFx) => RecordingFx) => Promise<boolean> }) {
  const { t } = useTranslation();
  const smart = { ...SMART_DEFAULT, ...(props.fx.camera.smart ?? {}) };
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const un = events.analysisProgress.listen((e) => e.payload.stage === "camera" && setProgress(e.payload.pct));
    return () => {
      un.then((f) => f());
    };
  }, []);
  const setSmart = (patch: Partial<SmartCamera>) => props.set((f) => ({ ...f, camera: { ...f.camera, smart: { ...SMART_DEFAULT, ...(f.camera.smart ?? {}), ...patch } } }));
  async function analyze() {
    setError(null);
    setProgress(0);
    const r = await commands.smartCameraAnalyze(props.clip.id);
    setProgress(null);
    if (r.status === "error") return setError(r.error === "cancelled" ? t("common.cancelled") : r.error);
    await props.set((f) => ({ ...f, camera: { ...f.camera, smart: r.data } }));
  }
  const seen = smart.framing.length;
  return (
    <Section title={t("smart.title")} defaultOpen={smart.analyzed}>
      <p className="muted small">{t("smart.hint")}</p>
      <div className="row">
        <button disabled={progress !== null} onClick={analyze}>
          {smart.analyzed ? t("smart.reanalyze") : t("smart.analyze")}
        </button>
        {progress !== null && (
          <>
            <span className="muted small">{t("smart.progress", { pct: progress.toFixed(0) })}</span>
            <button className="link-btn" onClick={() => commands.analysisCancel()}>
              {t("common.cancel")}
            </button>
          </>
        )}
      </div>
      {error && <p className="warn small">{error}</p>}
      <Check label={t("smart.frameFace")} checked={smart.frameFace} onChange={(frameFace) => setSmart({ frameFace })} />
      {smart.analyzed && smart.frameFace && seen === 0 && <p className="muted small">{t("smart.noFace")}</p>}
      <Check label={t("smart.hideSilent")} checked={smart.hideWhenSilent} onChange={(hideWhenSilent) => setSmart({ hideWhenSilent })} />
      {smart.hideWhenSilent && (
        <Slider label={t("smart.silenceSecs")} value={smart.silenceSecs} min={1} max={60} step={1} format={(v) => `${v.toFixed(0)} s`} onCommit={(silenceSecs) => setSmart({ silenceSecs })} />
      )}
      <Check label={t("smart.avoidCursor")} checked={smart.avoidCursor} onChange={(avoidCursor) => setSmart({ avoidCursor })} />
      {smart.analyzed && (
        <p className="muted small">
          {t("smart.summary", { speech: smart.speech.length, avoid: smart.avoid.length })}
        </p>
      )}
      {!smart.analyzed && (smart.frameFace || smart.hideWhenSilent || smart.avoidCursor) && <p className="warn small">{t("smart.needAnalyze")}</p>}
    </Section>
  );
}

const KINDS: BackgroundKind[] = ["none", "color", "gradient", "animated"];

/**
 * E27 (v2): dải kiểu — khối đổi nền / khung / con trỏ cho một đoạn của bản quay, chuyển mượt ở hai đầu.
 * Khối kéo / đổi mép trên làn "Kiểu" của timeline; sửa ở đây.
 */
export function StyleSection(props: {
  clip: Clip;
  fx: RecordingFx;
  mediaAtPlayhead: Ticks;
  selected: string | null;
  onSelect: (id: string | null) => void;
  set: (patch: (f: RecordingFx) => RecordingFx) => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const styles = props.fx.styles ?? [];
  const block = styles.find((s) => s.id === props.selected) ?? null;
  const edit = (patch: Partial<StyleBlock>) => block && props.set((f) => ({ ...f, styles: (f.styles ?? []).map((s) => (s.id === block.id ? { ...s, ...patch } : s)) }));
  const editBg = (patch: Partial<StyleBlock["background"]>) => block && edit({ background: { ...block.background, ...patch } });
  async function add() {
    const id = crypto.randomUUID();
    const start = props.mediaAtPlayhead;
    const b: StyleBlock = { id, start, end: start + ticks(3), background: { ...props.fx.background, padding: Math.max(2, props.fx.background.padding / 2) }, cursorSize: null, cursorHidden: false, transition: 0.4 };
    if (await props.set((f) => ({ ...f, styles: [...(f.styles ?? []), b] }))) props.onSelect(id);
  }
  return (
    <Section title={t("style.title", { n: styles.length })} defaultOpen={styles.length > 0}>
      <p className="muted small">{t("style.hint")}</p>
      <button onClick={add}>＋ {t("style.add")}</button>
      <ul className="plain-list">
        {styles.map((s) => (
          <li key={s.id}>
            <button className={s.id === props.selected ? "link-btn on" : "link-btn"} onClick={() => props.onSelect(s.id)}>
              {formatTimecode(s.start)}–{formatTimecode(s.end)} · {t(`style.kind_${s.background.kind}`)}
            </button>
          </li>
        ))}
      </ul>
      {block && (
        <div className="stack style-editor">
          <Select<BackgroundKind> label={t("polish.bgKind")} value={KINDS.includes(block.background.kind) ? block.background.kind : "gradient"} options={KINDS.map((k) => ({ value: k, label: t(`style.kind_${k}`) }))} onChange={(kind) => editBg({ kind })} />
          {block.background.kind !== "none" && (
            <>
              {block.background.kind !== "animated" && <ColorField label={t("polish.color")} value={block.background.color} onCommit={(color) => editBg({ color })} />}
              {block.background.kind === "gradient" && <ColorField label={t("polish.color2")} value={block.background.color2} onCommit={(color2) => editBg({ color2 })} />}
              <Slider label={t("polish.padding")} value={block.background.padding} min={0} max={40} format={(v) => v.toFixed(0)} onCommit={(padding) => editBg({ padding })} />
              <Slider label={t("polish.rounding")} value={block.background.rounding} min={0} max={100} format={(v) => v.toFixed(0)} onCommit={(rounding) => editBg({ rounding })} />
              <Slider label={t("polish.shadow")} value={block.background.shadow} min={0} max={100} format={(v) => v.toFixed(0)} onCommit={(shadow) => editBg({ shadow })} />
            </>
          )}
          <Check label={t("style.cursorOwn")} checked={block.cursorSize != null} onChange={(on) => edit({ cursorSize: on ? props.fx.cursor.size : null })} />
          {block.cursorSize != null && <Slider label={t("polish.cursorSize")} value={block.cursorSize} min={50} max={300} format={(v) => `${v.toFixed(0)}%`} onCommit={(cursorSize) => edit({ cursorSize })} />}
          <Check label={t("style.cursorHidden")} checked={block.cursorHidden ?? false} onChange={(cursorHidden) => edit({ cursorHidden })} />
          <Slider label={t("style.transition")} value={block.transition ?? 0.4} min={0} max={2} step={0.1} format={(v) => `${v.toFixed(1)} s`} onCommit={(transition) => edit({ transition })} />
          <span className="muted small">
            {t("style.range", { a: secs(block.start).toFixed(1), b: secs(block.end).toFixed(1) })}
          </span>
          <button
            onClick={async () => {
              if (await props.set((f) => ({ ...f, styles: (f.styles ?? []).filter((s) => s.id !== block.id) }))) props.onSelect(null);
            }}
          >
            {t("style.delete")}
          </button>
        </div>
      )}
    </Section>
  );
}
