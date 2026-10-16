import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useSearchParams } from "react-router";
import { commands, events, type Guide as GuideDoc, type GuideStep } from "../bindings";

const KINDS = ["button", "menuItem", "tabItem", "hyperlink", "checkBox", "radioButton", "edit", "listItem", "treeItem", "comboBox", "headerItem", "dataItem"];

/** Câu mô tả tự sinh từ phần tử dưới con trỏ (R17 → E23). */
export function autoSentence(t: (k: string, o?: Record<string, unknown>) => string, s: GuideStep): string {
  const name = s.element?.name?.trim();
  if (!name) return t(s.double ? "guide.say_doubleHere" : "guide.say_here");
  if (s.double) return t("guide.say_double", { name });
  const kind = s.element?.kind ?? "";
  return t(KINDS.includes(kind) ? `guide.say_${kind}` : "guide.say_default", { name });
}

/**
 * E23 (v2): sửa hướng dẫn từng bước — câu mô tả (tự sinh, sửa được; **đậm**), thứ tự, gộp / xóa bước,
 * chú thích ảnh (C03), cả màn hình / vùng quanh chỗ click. X12: xuất HTML / Markdown / Word / PDF.
 */
export default function Guide() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const dir = params.get("dir") ?? "";
  const [guide, setGuide] = useState<GuideDoc | null>(null);
  const [images, setImages] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string; path?: string } | null>(null);
  const saveTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    commands.guideLoad(dir).then((r) => {
      if (r.status !== "ok") return setResult({ ok: false, text: r.error });
      // Bước chưa có câu → sinh câu theo phần tử (lưu luôn để xuất dùng đúng câu này).
      const g = { ...r.data, steps: r.data.steps.map((s) => ((s.text ?? "").trim() ? s : { ...s, text: autoSentence(t, s) })) };
      setGuide(g);
      g.steps.forEach((s) => commands.guideImage(dir, s.image).then((img) => img.status === "ok" && setImages((m) => ({ ...m, [s.image]: img.data }))));
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dir]);

  const update = useCallback(
    (next: GuideDoc) => {
      setGuide(next);
      window.clearTimeout(saveTimer.current);
      saveTimer.current = window.setTimeout(() => commands.guideSave(dir, next), 400);
    },
    [dir],
  );
  useEffect(() => () => window.clearTimeout(saveTimer.current), []);

  if (!guide) return <div className="page">{result?.text ?? t("common.loading")}</div>;
  const steps = guide.steps;
  const setStep = (i: number, patch: Partial<GuideStep>) => update({ ...guide, steps: steps.map((s, j) => (j === i ? { ...s, ...patch } : s)) });
  const swap = (i: number, j: number) => {
    const next = [...steps];
    [next[i], next[j]] = [next[j], next[i]];
    update({ ...guide, steps: next });
  };

  async function exportAs(format: "html" | "md" | "docx" | "pdf") {
    await commands.guideSave(dir, guide!);
    setBusy(format);
    setResult(null);
    const r = await commands.guideExport(dir, format, { step: t("guide.stepN", { n: "{n}" }), footer: t("guide.footer"), lang: i18n.language.startsWith("vi") ? "vi" : "en" });
    setBusy(null);
    if (r.status === "ok") setResult({ ok: true, text: t("guide.exported", { name: r.data.split(/[\\/]/).pop() }), path: r.data });
    else setResult({ ok: false, text: format === "pdf" ? t("guide.pdfFailed", { detail: r.error }) : t("guide.exportFailed", { detail: r.error }) });
  }

  return (
    <div className="page guide-page stack">
      <div className="row">
        <button onClick={() => navigate(-1)}>←</button>
        <input className="guide-title" value={guide.title} maxLength={120} onChange={(e) => update({ ...guide, title: e.target.value })} aria-label={t("guide.title")} />
        <span className="muted small">{t("guide.count", { n: steps.length })}</span>
      </div>
      <div className="row wrap">
        {(["html", "md", "docx", "pdf"] as const).map((f) => (
          <button key={f} disabled={!!busy || steps.length === 0} onClick={() => exportAs(f)}>
            {busy === f ? t("guide.exporting") : t(`guide.export_${f}`)}
          </button>
        ))}
        {result && (
          <span className={result.ok ? "muted small" : "warn small"}>
            {result.text}{" "}
            {result.path && (
              <button className="link-btn" onClick={() => commands.guideReveal(result.path!)}>
                {t("guide.reveal")}
              </button>
            )}
          </span>
        )}
      </div>
      {steps.length === 0 && <p className="muted">{t("guide.empty")}</p>}
      <ol className="guide-steps plain-list">
        {steps.map((s, i) => (
          <li key={s.id} className="guide-step">
            <div className="guide-step-head row">
              <span className="guide-n">{i + 1}</span>
              <textarea rows={2} value={s.text} maxLength={500} onChange={(e) => setStep(i, { text: e.target.value })} aria-label={t("guide.stepN", { n: i + 1 })} />
            </div>
            <div className="guide-shot">
              {images[s.image] ? <img src={images[s.image]} alt={t("guide.stepN", { n: i + 1 })} /> : <div className="muted small">…</div>}
              <span className="guide-ring" style={{ left: `${s.x * 100}%`, top: `${s.y * 100}%` }} />
            </div>
            <div className="row wrap small">
              <button disabled={i === 0} onClick={() => swap(i, i - 1)} title={t("guide.up")}>
                ↑
              </button>
              <button disabled={i === steps.length - 1} onClick={() => swap(i, i + 1)} title={t("guide.down")}>
                ↓
              </button>
              <button
                disabled={i === 0}
                onClick={() =>
                  update({ ...guide, steps: steps.flatMap((x, j) => (j === i - 1 ? [{ ...x, text: `${x.text} ${s.text}`.trim() }] : j === i ? [] : [x])) })
                }
              >
                {t("guide.merge")}
              </button>
              <button onClick={() => navigate(`/annotate?path=${encodeURIComponent(`${dir}\\${s.image}`)}`)}>{t("guide.annotate")}</button>
              <label className="check small">
                <input type="checkbox" checked={s.full} onChange={(e) => setStep(i, { full: e.target.checked })} />
                <span>{t("guide.full")}</span>
              </label>
              <button onClick={() => setStep(i, { text: autoSentence(t, s) })}>{t("guide.resetText")}</button>
              <span style={{ flex: 1 }} />
              <button className="link-btn" onClick={() => update({ ...guide, steps: steps.filter((_, j) => j !== i) })}>
                {t("guide.delete")}
              </button>
            </div>
          </li>
        ))}
      </ol>
      <p className="muted small">{t("guide.hint")}</p>
    </div>
  );
}

/** R17: thanh nhỏ khi đang ghi bước (không lọt vào ảnh chụp). */
export function StepsBar() {
  const { t } = useTranslation();
  const [count, setCount] = useState(0);
  useEffect(() => {
    document.documentElement.classList.add("overlay-window");
    const un = events.stepsProgress.listen((e) => setCount(e.payload.count));
    return () => {
      un.then((f) => f());
    };
  }, []);
  return (
    <div className="scroll-bar row">
      <span className="rec-dot" />
      <span>{t("guide.recording", { n: count })}</span>
      <span style={{ flex: 1 }} />
      <button className="primary" onClick={() => commands.stepsStop()}>
        {t("guide.stop")}
      </button>
    </div>
  );
}
