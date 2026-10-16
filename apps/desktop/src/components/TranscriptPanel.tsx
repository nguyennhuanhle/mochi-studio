import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Caption, EditOp, Ticks } from "../bindings";
import { formatTimecode, TICKS_PER_SECOND } from "../lib/editor";

type Word = { line: number; index: number; start: Ticks; end: Ticks; text: string };

/** Lề cắt quanh đoạn chữ đã chọn (giây) — không lấn sang chữ kề bên. */
const MARGIN = 0.03 * TICKS_PER_SECOND;

/**
 * E16 (v2): sửa video bằng cách sửa transcript.
 * - Bấm chữ → đầu phát nhảy tới; Shift+bấm → chọn một đoạn chữ.
 * - "Xóa đoạn đã chọn" (hoặc phím Delete) → cắt hình + tiếng tương ứng trên mọi track không khóa
 *   (op `editRanges`, một bước hoàn tác); phụ đề, marker dời theo.
 * - Bấm đúp một chữ → sửa chính tả: chỉ sửa phụ đề, không cắt video.
 */
export default function TranscriptPanel(props: {
  captions: Caption[];
  playhead: Ticks;
  apply: (op: EditOp) => Promise<boolean>;
  onSeek: (t: Ticks) => void;
  onOpenCaptions: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const words: Word[] = useMemo(
    () => props.captions.flatMap((c, line) => (c.words ?? []).map((w, index) => ({ line, index, start: w.start, end: w.end, text: w.text }))),
    [props.captions],
  );
  const [anchor, setAnchor] = useState<number | null>(null);
  const [focus, setFocus] = useState<number | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const sel = anchor === null ? null : ([Math.min(anchor, focus ?? anchor), Math.max(anchor, focus ?? anchor)] as const);
  const current = words.findIndex((w) => props.playhead >= w.start && props.playhead < w.end);
  const noWords = props.captions.length > 0 && words.length === 0;

  async function cutSelection() {
    if (!sel) return;
    const [a, b] = sel;
    const prevEnd = a > 0 ? words[a - 1].end : 0;
    const nextStart = b + 1 < words.length ? words[b + 1].start : Number.MAX_SAFE_INTEGER;
    const start = Math.max(prevEnd, words[a].start - MARGIN);
    const end = Math.min(nextStart, words[b].end + MARGIN);
    if (await props.apply({ op: "editRanges", cuts: [{ start, end }], speedRanges: [], speed: 1 })) {
      setAnchor(null);
      setFocus(null);
    }
  }

  async function saveWord(i: number) {
    const w = words[i];
    const text = draft.trim();
    setEditing(null);
    if (!text || text === w.text) return;
    // Chỉ sửa chữ trong phụ đề (không cắt video); câu của dòng viết lại từ các chữ.
    const captions = props.captions.map((c, line) => {
      if (line !== w.line) return c;
      const ws = (c.words ?? []).map((x, j) => (j === w.index ? { ...x, text } : x));
      return { ...c, words: ws, text: ws.map((x) => x.text).join(" ") };
    });
    await props.apply({ op: "setCaptions", captions });
  }

  return (
    <aside className="inspector transcript">
      <div className="pane-head row">
        <strong>{t("transcript.title")}</strong>
        <span style={{ flex: 1 }} />
        <button className="link-btn" onClick={props.onClose} aria-label={t("common.close")}>
          ✕
        </button>
      </div>
      {props.captions.length === 0 && (
        <div className="stack">
          <p className="muted small">{t("transcript.empty")}</p>
          <button onClick={props.onOpenCaptions}>{t("transcript.makeCaptions")}</button>
        </div>
      )}
      {noWords && <p className="muted small">{t("transcript.noWords")}</p>}
      {words.length > 0 && (
        <>
          <div className="row small transcript-actions">
            <button disabled={!sel} onClick={cutSelection} title={t("transcript.cutHint")}>
              ✂ {t("transcript.cut")}
            </button>
            {sel && (
              <span className="muted">
                {t("transcript.selected", { n: sel[1] - sel[0] + 1, a: formatTimecode(words[sel[0]].start), b: formatTimecode(words[sel[1]].end) })}
              </span>
            )}
          </div>
          <div
            className="transcript-text"
            tabIndex={0}
            onKeyDown={(e) => {
              if ((e.key === "Delete" || e.key === "Backspace") && sel && editing === null) {
                e.preventDefault();
                e.stopPropagation();
                cutSelection();
              } else if (e.key === "Escape") {
                setAnchor(null);
                setFocus(null);
              }
            }}
          >
            {props.captions.map((c, line) => (
              <p key={c.id} className="transcript-line">
                <span className="muted mono small">{formatTimecode(c.start)} </span>
                {words
                  .map((w, i) => ({ w, i }))
                  .filter(({ w }) => w.line === line)
                  .map(({ w, i }) =>
                    editing === i ? (
                      <input
                        key={i}
                        className="word-edit"
                        autoFocus
                        value={draft}
                        size={Math.max(2, draft.length)}
                        onChange={(e) => setDraft(e.target.value)}
                        onBlur={() => saveWord(i)}
                        onKeyDown={(e) => {
                          e.stopPropagation();
                          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                          if (e.key === "Escape") setEditing(null);
                        }}
                      />
                    ) : (
                      <span
                        key={i}
                        className={["word", i === current ? "now" : "", sel && i >= sel[0] && i <= sel[1] ? "sel" : ""].join(" ")}
                        onClick={(e) => {
                          if (e.shiftKey && anchor !== null) setFocus(i);
                          else {
                            setAnchor(i);
                            setFocus(i);
                            props.onSeek(w.start);
                          }
                        }}
                        onDoubleClick={() => {
                          setEditing(i);
                          setDraft(w.text);
                        }}
                      >
                        {w.text}{" "}
                      </span>
                    ),
                  )}
              </p>
            ))}
          </div>
          <p className="muted small">{t("transcript.hint")}</p>
        </>
      )}
    </aside>
  );
}
