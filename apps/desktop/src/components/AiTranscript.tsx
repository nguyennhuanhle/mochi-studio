import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type Caption, type CaptionStyle, type EditOp, type LlmSuggestion, type ProjectView } from "../bindings";
import { formatTimecode, TICKS_PER_SECOND } from "../lib/editor";
import { Check } from "./controls";
import Dialog from "./Dialog";

/** Model AI tải khi đồng ý: [đã có, dung lượng] + tải với tiến độ. */
function useModel(id: string) {
  const [state, setState] = useState<[boolean, number] | null>(null);
  const [progress, setProgress] = useState<{ stage: string; pct: number } | null>(null);
  useEffect(() => {
    commands.aiModel(id).then((r) => r.status === "ok" && setState(r.data));
    const un = events.analysisProgress.listen((e) => setProgress(e.payload));
    return () => {
      un.then((f) => f());
      commands.aiCancel();
    };
  }, [id]);
  const download = async () => {
    setProgress({ stage: "download", pct: 0 });
    const r = await commands.aiDownload(id);
    setProgress(null);
    const s = await commands.aiModel(id);
    if (s.status === "ok") setState(s.data);
    return r.status === "ok" ? null : r.error;
  };
  return { state, progress, setProgress, download };
}

/**
 * E25 (v2): tách người nói (trong hộp thoại phụ đề) — gắn "Người 1 / Người 2…" cho từng dòng, đổi tên,
 * hiện / ẩn tên trong phụ đề (video + SRT / VTT). Chỉ một người nói → không gắn nhãn.
 */
export function SpeakersSection(props: { caps: Caption[]; style: CaptionStyle; apply: (op: EditOp) => Promise<boolean> }) {
  const { t } = useTranslation();
  const { state, progress, setProgress, download } = useModel("speakers-campplus");
  const [confirm, setConfirm] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const count = Math.max(0, ...props.caps.map((c) => (c.speaker ?? -1) + 1));
  const names = Array.from({ length: count }, (_, i) => props.style.speakerNames?.[i] || t("speakers.default", { n: i + 1 }));
  const mb = state ? Math.round(state[1] / 1e6) : 0;

  async function run() {
    setMessage(null);
    setProgress({ stage: "speakers", pct: 0 });
    const r = await commands.captionsSpeakers();
    setProgress(null);
    if (r.status === "error") return setMessage(r.error === "cancelled" ? t("common.cancelled") : r.error === "noCaptions" ? t("speakers.noCaptions") : r.error);
    const n = Math.max(0, ...r.data.map((c) => (c.speaker ?? -1) + 1));
    if (n === 0) return setMessage(t("speakers.single"));
    const speakerNames = Array.from({ length: n }, (_, i) => props.style.speakerNames?.[i] || t("speakers.default", { n: i + 1 }));
    await props.apply({ op: "batch", ops: [{ op: "setCaptions", captions: r.data }, { op: "setCaptionStyle", style: { ...props.style, showSpeakers: true, speakerNames } }] });
    setMessage(t("speakers.done", { n }));
  }

  return (
    <section className="stack">
      <strong>{t("speakers.title")}</strong>
      <p className="muted small">{t("speakers.hint")}</p>
      {state && !state[0] && !confirm && <button onClick={() => setConfirm(true)}>{t("speakers.needModel", { mb })}</button>}
      {confirm && (
        <div className="info-box small">
          {t("speakers.confirm", { mb })}{" "}
          <button
            className="primary"
            onClick={async () => {
              setConfirm(false);
              const e = await download();
              if (e) setMessage(e);
            }}
          >
            {t("redact.download")}
          </button>{" "}
          <button onClick={() => setConfirm(false)}>{t("common.cancel")}</button>
        </div>
      )}
      <div className="row">
        <button disabled={!state?.[0] || !!progress || props.caps.length === 0} onClick={run}>
          👥 {count ? t("speakers.rerun") : t("speakers.run")}
        </button>
        {progress && (
          <>
            <span className="muted small">{t(`speakers.stage_${progress.stage === "download" ? "download" : "run"}`, { pct: progress.pct.toFixed(0) })}</span>
            <button className="link-btn" onClick={() => commands.aiCancel()}>
              {t("common.cancel")}
            </button>
          </>
        )}
      </div>
      {message && <p className="muted small">{message}</p>}
      {count > 0 && (
        <>
          <Check label={t("speakers.show")} checked={props.style.showSpeakers ?? false} onChange={(showSpeakers) => props.apply({ op: "setCaptionStyle", style: { ...props.style, showSpeakers } })} />
          {names.map((n, i) => (
            <label key={i} className="field">
              <span>{t("speakers.nameOf", { n: i + 1, lines: props.caps.filter((c) => c.speaker === i).length })}</span>
              <input
                key={n}
                defaultValue={n}
                maxLength={40}
                onBlur={(e) => {
                  const v = e.target.value.trim();
                  if (v && v !== n) props.apply({ op: "setCaptionStyle", style: { ...props.style, speakerNames: names.map((x, j) => (j === i ? v : x)) } });
                }}
              />
            </label>
          ))}
        </>
      )}
    </section>
  );
}

/**
 * E26 (v2): gợi ý tiêu đề, chương, tóm tắt từ phụ đề — mô hình ngôn ngữ chạy trên máy, chỉ tóm tắt / chia
 * chương những gì đã nói. Người dùng chọn / sửa rồi mới áp dụng (một bước hoàn tác).
 */
export function SuggestDialog(props: { view: ProjectView; apply: (op: EditOp) => Promise<boolean>; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const { state, progress, setProgress, download } = useModel("llm-qwen3.5-2b");
  const [ram, setRam] = useState(0);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<LlmSuggestion | null>(null);
  const [title, setTitle] = useState(0);
  const [titleText, setTitleText] = useState("");
  const [useTitle, setUseTitle] = useState(true);
  const [chapters, setChapters] = useState<{ at: number; title: string; on: boolean }[]>([]);
  const [summary, setSummary] = useState("");
  const hasCaptions = (props.view.project.captions ?? []).some((c) => c.text.trim());
  useEffect(() => {
    commands.systemRamGb().then(setRam);
  }, []);
  const gb = state ? (state[1] / 1e9).toFixed(1) : "?";

  async function run() {
    setError(null);
    setResult(null);
    setProgress({ stage: "llm", pct: 0 });
    const r = await commands.llmSuggest(i18n.language.startsWith("vi"));
    setProgress(null);
    if (r.status === "error") return setError(r.error === "cancelled" ? t("common.cancelled") : r.error === "noCaptions" ? t("suggest.noCaptions") : t("suggest.failed", { detail: r.error }));
    setResult(r.data);
    setTitle(0);
    setTitleText(r.data.titles[0] ?? props.view.project.name);
    setChapters(r.data.chapters.map((c) => ({ ...c, on: true })));
    setSummary(r.data.summary);
  }

  async function applyAll() {
    const ops: EditOp[] = [];
    if (useTitle && titleText.trim()) ops.push({ op: "setProjectName", name: titleText.trim() });
    chapters.filter((c) => c.on && c.title.trim()).forEach((c) => ops.push({ op: "addMarker", at: Math.round(c.at * TICKS_PER_SECOND), label: c.title.trim() }));
    if (ops.length === 0) return props.onClose();
    if (await props.apply({ op: "batch", ops })) props.onClose();
  }

  return (
    <Dialog
      title={t("suggest.title")}
      onClose={props.onClose}
      actions={
        <>
          <button onClick={props.onClose}>{t("common.cancel")}</button>
          {result && (
            <button className="primary" onClick={applyAll}>
              {t("suggest.apply")}
            </button>
          )}
        </>
      }
    >
      <div className="stack suggest">
        <p className="muted small">{t("suggest.hint")}</p>
        {!hasCaptions && <p className="warn small">{t("suggest.noCaptions")}</p>}
        {ram > 0 && ram < 8 && <p className="warn small">{t("suggest.lowRam", { gb: ram.toFixed(1) })}</p>}
        {state && !state[0] && !confirm && <button onClick={() => setConfirm(true)}>{t("suggest.needModel", { gb })}</button>}
        {confirm && (
          <div className="info-box small">
            {t("suggest.confirm", { gb })}{" "}
            <button
              className="primary"
              onClick={async () => {
                setConfirm(false);
                const e = await download();
                if (e) setError(t("redact.downloadFailed", { detail: e }));
              }}
            >
              {t("redact.download")}
            </button>{" "}
            <button onClick={() => setConfirm(false)}>{t("common.cancel")}</button>
          </div>
        )}
        <div className="row">
          <button disabled={!state?.[0] || !!progress || !hasCaptions} onClick={run}>
            ✨ {result ? t("suggest.rerun") : t("suggest.run")}
          </button>
          {progress && (
            <>
              <span className="muted small">{t(progress.stage === "download" ? "suggest.downloading" : "suggest.running", { pct: progress.pct.toFixed(0) })}</span>
              <button className="link-btn" onClick={() => commands.aiCancel()}>
                {t("common.cancel")}
              </button>
            </>
          )}
        </div>
        {error && <p className="warn small">{error}</p>}
        {result && (
          <>
            <Check label={t("suggest.useTitle")} checked={useTitle} onChange={setUseTitle} />
            {result.titles.map((x, i) => (
              <label key={i} className="check small">
                <input type="radio" name="title" checked={title === i} onChange={() => (setTitle(i), setTitleText(x))} />
                <span>{x}</span>
              </label>
            ))}
            <input value={titleText} maxLength={120} onChange={(e) => setTitleText(e.target.value)} aria-label={t("suggest.titleEdit")} />
            <strong>{t("suggest.chapters")}</strong>
            <ul className="plain-list">
              {chapters.map((c, i) => (
                <li key={i} className="row small">
                  <input type="checkbox" checked={c.on} onChange={(e) => setChapters(chapters.map((x, j) => (j === i ? { ...x, on: e.target.checked } : x)))} />
                  <span className="mono">{formatTimecode(Math.round(c.at * TICKS_PER_SECOND))}</span>
                  <input value={c.title} maxLength={80} style={{ flex: 1 }} onChange={(e) => setChapters(chapters.map((x, j) => (j === i ? { ...x, title: e.target.value } : x)))} />
                </li>
              ))}
            </ul>
            <strong>{t("suggest.summary")}</strong>
            <textarea rows={3} value={summary} onChange={(e) => setSummary(e.target.value)} />
            <div className="row">
              <button onClick={() => navigator.clipboard.writeText(summary)}>{t("suggest.copySummary")}</button>
              <span className="muted small">{t("suggest.meta", { s: result.seconds.toFixed(0) })}</span>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
