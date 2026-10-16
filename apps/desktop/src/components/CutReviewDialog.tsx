import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type AnalysisResult, type EditOp, type Suggestion, type SuggestionKind } from "../bindings";
import { formatTimecode, secs, TICKS_PER_SECOND } from "../lib/editor";
import Dialog from "./Dialog";
import { Check } from "./controls";

const CUT_KINDS: SuggestionKind[] = ["silence", "filler", "maybeFiller"];

/**
 * E17 / E18 (v2): "Tìm đoạn thừa" — khoảng lặng, từ đệm, đoạn gõ phím / đứng yên. Chỉ là đề xuất: người
 * dùng nghe thử, bỏ chọn từng mục rồi mới áp dụng (một bước hoàn tác, op `editRanges`).
 */
export default function CutReviewDialog(props: {
  apply: (op: EditOp) => Promise<boolean>;
  hasWords: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [silences, setSilences] = useState(true);
  const [minSilence, setMinSilence] = useState(1.0);
  const [keepPad, setKeepPad] = useState(0.2);
  const [fillers, setFillers] = useState(props.hasWords);
  const [speedups, setSpeedups] = useState(false);
  const [minIdle, setMinIdle] = useState(3);
  const [speed, setSpeed] = useState(4);
  const [progress, setProgress] = useState<{ stage: string; pct: number } | null>(null);
  const [result, setResult] = useState<AnalysisResult | null>(null);
  const [checked, setChecked] = useState<boolean[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const un = events.analysisProgress.listen((e) => setProgress(e.payload));
    return () => {
      un.then((f) => f());
      commands.analysisCancel();
    };
  }, []);

  async function run() {
    setError(null);
    setResult(null);
    setProgress({ stage: "audio", pct: 0 });
    const r = await commands.analysisSuggest({ silences, minSilence, keepPad, fillers: fillers && props.hasWords, speedups, minIdle });
    setProgress(null);
    if (r.status === "error") return setError(r.error === "cancelled" ? t("common.cancelled") : r.error);
    setResult(r.data);
    setChecked(r.data.suggestions.map((s) => s.checked));
  }

  const list = result?.suggestions ?? [];
  const isCut = (s: Suggestion) => CUT_KINDS.includes(s.kind);
  const summary = useMemo(() => {
    let cutN = 0,
      cutSecs = 0,
      fastN = 0,
      savedSecs = 0;
    list.forEach((s, i) => {
      if (!checked[i]) return;
      const len = secs(s.end - s.start);
      if (isCut(s)) (cutN++, (cutSecs += len));
      else (fastN++, (savedSecs += len - len / speed));
    });
    return { cutN, cutSecs, fastN, savedSecs };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [list, checked, speed]);

  async function applyAll() {
    const pick = (cut: boolean) => list.filter((s, i) => checked[i] && isCut(s) === cut).map((s) => ({ start: s.start, end: s.end }));
    const ok = await props.apply({ op: "editRanges", cuts: pick(true), speedRanges: pick(false), speed });
    if (ok) props.onClose();
  }

  // Nghe thử: phát từ 0,5 s trước đoạn tới 0,5 s sau đoạn.
  async function preview(s: Suggestion) {
    const from = Math.max(0, s.start - 0.5 * TICKS_PER_SECOND);
    await commands.playerSeek(from);
    await commands.playerToggle();
    window.setTimeout(() => commands.playerPause(), (secs(s.end - from) + 0.5) * 1000);
  }

  const kindLabel = (s: Suggestion) => t(`cuts.kind_${s.kind}`);
  const nothing = result && list.length === 0;

  return (
    <Dialog
      title={t("cuts.title")}
      onClose={props.onClose}
      actions={
        <>
          <button onClick={props.onClose}>{t("common.cancel")}</button>
          {result && list.length > 0 && (
            <button className="primary" disabled={summary.cutN + summary.fastN === 0} onClick={applyAll}>
              {t("cuts.apply")}
            </button>
          )}
        </>
      }
    >
      <div className="stack cut-review">
        <div className="stack">
          <div className="row wrap">
            <Check label={t("cuts.silences")} checked={silences} onChange={setSilences} />
            <label className="row small">
              {t("cuts.minSilence")}
              <input type="number" min={0.3} max={10} step={0.1} value={minSilence} onChange={(e) => setMinSilence(Number(e.target.value))} />
            </label>
            <label className="row small">
              {t("cuts.keepPad")}
              <input type="number" min={0} max={1} step={0.05} value={keepPad} onChange={(e) => setKeepPad(Number(e.target.value))} />
            </label>
          </div>
          <div className="row wrap">
            <label className="check" title={props.hasWords ? undefined : t("cuts.needCaptions")}>
              <input type="checkbox" checked={fillers && props.hasWords} disabled={!props.hasWords} onChange={(e) => setFillers(e.target.checked)} />
              <span>
                {t("cuts.fillers")}
                {!props.hasWords && <small className="muted"> — {t("cuts.needCaptions")}</small>}
              </span>
            </label>
          </div>
          <div className="row wrap">
            <Check label={t("cuts.speedups")} checked={speedups} onChange={setSpeedups} />
            <label className="row small">
              {t("cuts.minIdle")}
              <input type="number" min={1} max={30} step={0.5} value={minIdle} onChange={(e) => setMinIdle(Number(e.target.value))} />
            </label>
            <label className="row small">
              {t("cuts.speed")}
              <select value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>
                {[2, 3, 4].map((v) => (
                  <option key={v} value={v}>
                    {v}×
                  </option>
                ))}
              </select>
            </label>
          </div>
          <div className="row">
            <button disabled={!!progress || !(silences || fillers || speedups)} onClick={run}>
              {result ? t("cuts.rerun") : t("cuts.run")}
            </button>
            {progress && (
              <>
                <span className="muted small">{t(`cuts.stage_${progress.stage}`, { pct: progress.pct.toFixed(0) })}</span>
                <button className="link-btn" onClick={() => commands.analysisCancel()}>
                  {t("common.cancel")}
                </button>
              </>
            )}
          </div>
          {error && <p className="warn small">{error}</p>}
        </div>

        {nothing && <p className="muted">{t("cuts.nothing")}</p>}
        {result && speedups && result.hasRecordings && !result.hasKeys && <p className="muted small">{t("cuts.noKeys")}</p>}
        {list.length > 0 && (
          <>
            <ul className="plain-list cut-list">
              {list.map((s, i) => (
                <li key={i} className="row small">
                  <input
                    type="checkbox"
                    checked={!!checked[i]}
                    aria-label={kindLabel(s)}
                    onChange={(e) => setChecked((c) => c.map((v, j) => (j === i ? e.target.checked : v)))}
                  />
                  <button className="link-btn" title={t("cuts.preview")} onClick={() => preview(s)}>
                    ▶
                  </button>
                  <span className="mono">
                    {formatTimecode(s.start)}–{formatTimecode(s.end)}
                  </span>
                  <span className={isCut(s) ? "tag cut" : "tag fast"}>{kindLabel(s)}</span>
                  <span className="ellipsis">{s.kind === "filler" || s.kind === "maybeFiller" ? `“${s.label}”` : s.label}</span>
                  {s.note && <span className="muted">· {t(`cuts.note_${s.note}`)}</span>}
                </li>
              ))}
            </ul>
            <p className="small">
              {t("cuts.summary", {
                cuts: summary.cutN,
                cutSecs: summary.cutSecs.toFixed(1),
                fast: summary.fastN,
                speed,
                saved: summary.savedSecs.toFixed(1),
              })}
            </p>
            <p className="muted small">{t("cuts.undoHint")}</p>
          </>
        )}
      </div>
    </Dialog>
  );
}
