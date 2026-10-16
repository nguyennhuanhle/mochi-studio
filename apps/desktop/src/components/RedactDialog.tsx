import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type EditOp, type Keyframe, type RedactTrack } from "../bindings";
import { formatTimecode, TICKS_PER_SECOND } from "../lib/editor";
import Dialog from "./Dialog";
import { Check } from "./controls";

const ticks = (s: number) => Math.round(s * TICKS_PER_SECOND);
/** Vùng có dời chỗ / đổi cỡ giữa các khung (chữ cuộn, zoom) → cần keyframe. */
const moves = (r: RedactTrack) => {
  const [x0, y0, x1, y1] = r.samples[0][1];
  return r.samples.some(([, [a, b, c, d]]) => Math.abs((a + c - x0 - x1) / 2) > 0.002 || Math.abs((b + d - y0 - y1) / 2) > 0.002 || Math.abs(c - a - (x1 - x0)) > 0.004);
};

/**
 * E19 (v2): "Tìm thông tin nhạy cảm" — đọc chữ trên khung hình (OCR trên máy), tìm email, số điện thoại,
 * khóa API / token, số thẻ, từ khóa của người dùng; đề xuất vùng làm mờ đi theo chữ khi cuộn. Chỉ là công
 * cụ hỗ trợ: người dùng duyệt rồi mới áp dụng (một bước hoàn tác), chữ đọc được không lưu vào project.
 */
export default function RedactDialog(props: { apply: (op: EditOp) => Promise<boolean>; onClose: () => void }) {
  const { t } = useTranslation();
  const [email, setEmail] = useState(true);
  const [phone, setPhone] = useState(true);
  const [secret, setSecret] = useState(true);
  const [card, setCard] = useState(true);
  const [keywords, setKeywords] = useState("");
  const [step, setStep] = useState(0.5);
  const [progress, setProgress] = useState<{ stage: string; pct: number } | null>(null);
  const [result, setResult] = useState<RedactTrack[] | null>(null);
  const [checked, setChecked] = useState<boolean[]>([]);
  const [error, setError] = useState<string | null>(null);
  // Model OCR tải khi đồng ý (≈ 20 MB, kiểm SHA-256) — [đã có, dung lượng].
  const [model, setModel] = useState<[boolean, number] | null>(null);
  const [confirm, setConfirm] = useState(false);

  useEffect(() => {
    commands.redactModel().then(setModel);
  }, []);

  async function download() {
    setConfirm(false);
    setError(null);
    setProgress({ stage: "download", pct: 0 });
    const r = await commands.redactDownloadModel();
    setProgress(null);
    setModel(await commands.redactModel());
    if (r.status === "error") setError(r.error === "cancelled" ? t("common.cancelled") : t("redact.downloadFailed", { detail: r.error }));
  }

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
    setProgress({ stage: "ocr", pct: 0 });
    const words = keywords
      .split(/[\n,;]/)
      .map((k) => k.trim())
      .filter((k) => k.length >= 2)
      .slice(0, 50);
    const r = await commands.redactSuggest({ email, phone, secret, card, keywords: words, step });
    setProgress(null);
    if (r.status === "error") return setError(r.error === "cancelled" ? t("common.cancelled") : r.error === "ocrModelMissing" ? t("redact.modelMissing") : r.error);
    setResult(r.data);
    setChecked(r.data.map(() => true));
  }

  // Vùng che = vùng ở khung đầu; các khung sau thành keyframe dời tâm / đổi cỡ (đi theo chữ khi cuộn).
  async function applyAll() {
    const ops: EditOp[] = (result ?? [])
      .filter((_, i) => checked[i])
      .map((r) => {
        const [x0, y0, x1, y1] = r.samples[0][1];
        const [w0, h0] = [Math.max(0.002, x1 - x0), Math.max(0.002, y1 - y0)];
        const [cx0, cy0] = [(x0 + x1) / 2, (y0 + y1) / 2];
        const keyframes: Keyframe[] | null = moves(r)
          ? r.samples.map(([at, [a, b, c, d]]) => ({
              at: Math.max(0, ticks(at - r.start)),
              x: 0.5 + ((a + c) / 2 - cx0),
              y: 0.5 + ((b + d) / 2 - cy0),
              scale: Math.max((c - a) / w0, (d - b) / h0),
              rotation: 0,
              opacity: 1,
              easing: "linear",
            }))
          : null;
        return {
          op: "addOverlay",
          content: { type: "blur", x: x0, y: y0, width: w0, height: h0, pixelate: true, strength: 0.3 },
          start: ticks(r.start),
          duration: Math.max(ticks(0.1), ticks(r.end - r.start)),
          trackId: null,
          keyframes,
        } as EditOp;
      });
    if (ops.length === 0) return;
    const ok = await props.apply({ op: "batch", ops });
    if (ok) props.onClose();
  }

  const list = result ?? [];
  const n = checked.filter(Boolean).length;
  return (
    <Dialog
      title={t("redact.title")}
      onClose={props.onClose}
      actions={
        <>
          <button onClick={props.onClose}>{t("common.cancel")}</button>
          {list.length > 0 && (
            <button className="primary" disabled={n === 0} onClick={applyAll}>
              {t("redact.apply", { n })}
            </button>
          )}
        </>
      }
    >
      <div className="stack redact">
        <p className="warn small">{t("redact.disclaimer")}</p>
        <div className="row wrap">
          <Check label={t("redact.email")} checked={email} onChange={setEmail} />
          <Check label={t("redact.phone")} checked={phone} onChange={setPhone} />
          <Check label={t("redact.secret")} checked={secret} onChange={setSecret} />
          <Check label={t("redact.card")} checked={card} onChange={setCard} />
        </div>
        <label className="field">
          <span>{t("redact.keywords")}</span>
          <textarea rows={2} value={keywords} maxLength={2000} placeholder={t("redact.keywordsPlaceholder")} onChange={(e) => setKeywords(e.target.value)} />
        </label>
        <label className="row small">
          {t("redact.step")}
          <select value={step} onChange={(e) => setStep(Number(e.target.value))}>
            {[1, 0.5, 0.25].map((v) => (
              <option key={v} value={v}>
                {t("redact.stepValue", { v })}
              </option>
            ))}
          </select>
        </label>
        {model && !model[0] && !confirm && (
          <div className="info-box small">
            {t("redact.needModel", { mb: Math.round(model[1] / 1e6) })}{" "}
            <button disabled={!!progress} onClick={() => setConfirm(true)}>
              {t("redact.download")}
            </button>
          </div>
        )}
        {confirm && model && (
          <div className="info-box small">
            {t("redact.confirmDownload", { mb: Math.round(model[1] / 1e6) })}{" "}
            <button className="primary" onClick={download}>
              {t("redact.download")}
            </button>{" "}
            <button onClick={() => setConfirm(false)}>{t("common.cancel")}</button>
          </div>
        )}
        <div className="row">
          <button disabled={!!progress || !model?.[0] || !(email || phone || secret || card || keywords.trim())} onClick={run}>
            {result ? t("cuts.rerun") : t("redact.run")}
          </button>
          {progress && (
            <>
              <span className="muted small">{t(progress.stage === "download" ? "redact.downloading" : "redact.progress", { pct: progress.pct.toFixed(0) })}</span>
              <button className="link-btn" onClick={() => commands.analysisCancel()}>
                {t("common.cancel")}
              </button>
            </>
          )}
        </div>
        {error && <p className="warn small">{error}</p>}
        {result && list.length === 0 && <p className="muted">{t("redact.nothing")}</p>}
        {list.length > 0 && (
          <ul className="plain-list cut-list">
            {list.map((r, i) => (
              <li key={i} className="row small">
                <input type="checkbox" checked={!!checked[i]} aria-label={t(`redact.kind_${r.kind}`)} onChange={(e) => setChecked((c) => c.map((v, j) => (j === i ? e.target.checked : v)))} />
                <button className="link-btn" title={t("redact.seek")} onClick={() => commands.playerSeek(ticks(r.samples[0][0]))}>
                  ▶
                </button>
                <span className="mono">
                  {formatTimecode(ticks(r.start))}–{formatTimecode(ticks(r.end))}
                </span>
                <span className="tag cut">{t(`redact.kind_${r.kind}`)}</span>
                <span className="ellipsis">{r.masked}</span>
                {moves(r) && <span className="muted">· {t("redact.follows", { n: r.samples.length })}</span>}
              </li>
            ))}
          </ul>
        )}
        {list.length > 0 && <p className="muted small">{t("redact.undoHint")}</p>}
      </div>
    </Dialog>
  );
}
