import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type EditOp, type Keyframe, type ObjectTrack, type Ticks } from "../bindings";
import { formatTimecode, TICKS_PER_SECOND } from "../lib/editor";
import Dialog from "./Dialog";

const ticks = (s: number) => Math.round(s * TICKS_PER_SECOND);
type Box = [number, number, number, number];

/**
 * E28 (v2): "Che bám vật thể" — người dùng khoanh vật thể trên khung ở đầu đọc, app bám theo nó qua các khung
 * sau (tới hết clip, hoặc tới khi mất dấu) và đề xuất một vùng che (pixelate) có keyframe đi theo. Áp dụng là
 * một bước hoàn tác; mất dấu → thêm marker ở chỗ đó để khoanh lại. Vùng che sửa được như mọi vùng làm mờ (E10).
 */
export default function TrackDialog(props: { at: Ticks; apply: (op: EditOp) => Promise<boolean>; onClose: () => void }) {
  const { t } = useTranslation();
  const at = props.at / TICKS_PER_SECOND;
  const [img, setImg] = useState<string | null>(null);
  const [box, setBox] = useState<Box | null>(null);
  const drag = useRef<[number, number] | null>(null);
  const frameRef = useRef<HTMLDivElement>(null);
  const [pct, setPct] = useState<number | null>(null);
  const [result, setResult] = useState<ObjectTrack | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    commands.trackFrame(at).then((r) => (r.status === "ok" ? setImg(r.data) : setError(r.error)));
    const un = events.analysisProgress.listen((e) => e.payload.stage === "track" && setPct(e.payload.pct));
    return () => {
      un.then((f) => f());
      commands.analysisCancel();
    };
  }, [at]);

  const point = (e: React.PointerEvent): [number, number] => {
    const r = frameRef.current!.getBoundingClientRect();
    return [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, (e.clientY - r.top) / r.height))];
  };

  function down(e: React.PointerEvent) {
    if (pct !== null) return;
    try {
      (e.target as Element).setPointerCapture(e.pointerId);
    } catch {
      // Sự kiện giả lập (bài tự kiểm) không có con trỏ thật để giữ.
    }
    drag.current = point(e);
    setResult(null);
    setBox(null);
  }

  function move(e: React.PointerEvent) {
    if (!drag.current) return;
    const [a, b] = drag.current;
    const [c, d] = point(e);
    setBox([Math.min(a, c), Math.min(b, d), Math.max(a, c), Math.max(b, d)]);
  }

  function up() {
    drag.current = null;
    // Khoanh quá nhỏ (bấm nhầm) → bỏ.
    setBox((b) => (b && (b[2] - b[0] < 0.01 || b[3] - b[1] < 0.01) ? null : b));
  }

  async function run() {
    if (!box) return;
    setError(null);
    setResult(null);
    setPct(0);
    const r = await commands.trackObject(at, box);
    setPct(null);
    if (r.status === "error") return setError(r.error === "cancelled" ? t("common.cancelled") : r.error === "atEnd" ? t("follow.atEnd") : r.error);
    setResult(r.data);
  }

  // Vùng che = vùng khoanh; các mẫu sau thành keyframe dời tâm / đổi cỡ (như vùng che bám chữ E19).
  async function apply() {
    if (!result) return;
    const [x0, y0, x1, y1] = result.samples[0][1];
    const [w0, h0] = [Math.max(0.002, x1 - x0), Math.max(0.002, y1 - y0)];
    const [cx0, cy0] = [(x0 + x1) / 2, (y0 + y1) / 2];
    const keyframes: Keyframe[] | null =
      result.samples.length > 1
        ? result.samples.map(([s, [a, b, c, d]]) => ({
            at: Math.max(0, ticks(s - result.start)),
            x: 0.5 + ((a + c) / 2 - cx0),
            y: 0.5 + ((b + d) / 2 - cy0),
            scale: Math.max((c - a) / w0, (d - b) / h0),
            rotation: 0,
            opacity: 1,
            easing: "linear",
          }))
        : null;
    const ops: EditOp[] = [
      {
        op: "addOverlay",
        content: { type: "blur", x: x0, y: y0, width: w0, height: h0, pixelate: true, strength: 0.3 },
        start: ticks(result.start),
        duration: Math.max(ticks(0.1), ticks(result.end - result.start + 0.1)),
        trackId: null,
        keyframes,
      } as EditOp,
    ];
    if (result.lostAt != null) ops.push({ op: "addMarker", at: ticks(result.lostAt), label: t("follow.lostMarker") });
    if (await props.apply({ op: "batch", ops })) props.onClose();
  }

  const shown: Box | null = result ? result.samples[result.samples.length - 1][1] : box;
  return (
    <Dialog
      title={t("follow.title")}
      onClose={props.onClose}
      actions={
        <>
          <button onClick={props.onClose}>{t("common.cancel")}</button>
          {result && (
            <button className="primary" onClick={apply}>
              {t("follow.apply")}
            </button>
          )}
        </>
      }
    >
      <div className="stack track-dialog">
        <p className="muted small">{t("follow.hint", { at: formatTimecode(props.at) })}</p>
        <div className="track-frame" ref={frameRef} onPointerDown={down} onPointerMove={move} onPointerUp={up} role="img" aria-label={t("follow.frame")}>
          {img ? <img src={img} alt="" draggable={false} /> : <div className="muted">{t("common.loading")}</div>}
          {box && <div className="track-box" style={{ left: `${box[0] * 100}%`, top: `${box[1] * 100}%`, width: `${(box[2] - box[0]) * 100}%`, height: `${(box[3] - box[1]) * 100}%` }} />}
          {result && shown && (
            <div
              className="track-box last"
              title={t("follow.lastBox")}
              style={{ left: `${shown[0] * 100}%`, top: `${shown[1] * 100}%`, width: `${(shown[2] - shown[0]) * 100}%`, height: `${(shown[3] - shown[1]) * 100}%` }}
            />
          )}
        </div>
        <div className="row">
          <button disabled={!box || pct !== null} onClick={run}>
            {result ? t("follow.rerun") : t("follow.run")}
          </button>
          {pct !== null && (
            <>
              <span className="muted small">{t("follow.progress", { pct: pct.toFixed(0) })}</span>
              <button className="link-btn" onClick={() => commands.analysisCancel()}>
                {t("common.cancel")}
              </button>
            </>
          )}
        </div>
        {error && <p className="warn small">{error}</p>}
        {result && (
          <p className="small">
            {t("follow.result", { from: formatTimecode(ticks(result.start)), to: formatTimecode(ticks(result.end)), n: result.samples.length })}{" "}
            {result.lostAt != null ? <span className="warn">{t("follow.lost", { at: formatTimecode(ticks(result.lostAt)) })}</span> : t("follow.toEnd")}
          </p>
        )}
        {result && <p className="muted small">{t("follow.undoHint")}</p>}
      </div>
    </Dialog>
  );
}
