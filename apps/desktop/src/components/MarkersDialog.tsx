import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ChapterList, type EditOp, type Marker, type Ticks } from "../bindings";
import { formatTimecode } from "../lib/editor";
import Dialog from "./Dialog";

/** E14: danh sách marker — đổi tên, nhảy tới, xóa. Thêm marker bằng phím M tại đầu phát. */
export default function MarkersDialog(props: {
  markers: Marker[];
  apply: (op: EditOp) => Promise<boolean>;
  onSeek: (t: Ticks) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  // X09 (v2): chương cho mô tả YouTube, tính lại mỗi khi marker đổi.
  const [chapters, setChapters] = useState<ChapterList | null>(null);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    commands.exportChapters(null, t("chapters.intro")).then((r) => setChapters(r.status === "ok" ? r.data : null));
    setCopied(false);
  }, [props.markers, t]);
  return (
    <Dialog title={t("marker.title")} onClose={props.onClose} actions={<button onClick={props.onClose}>{t("common.close")}</button>}>
      {props.markers.length === 0 && <p className="muted">{t("marker.empty")}</p>}
      <ul className="plain-list marker-list">
        {props.markers.map((m) => (
          <li key={m.id} className="row">
            <button onClick={() => props.onSeek(m.at)} title={t("marker.goto")}>
              {formatTimecode(m.at)}
            </button>
            <input
              key={`${m.id}-${m.label}`}
              defaultValue={m.label}
              maxLength={80}
              aria-label={t("marker.label")}
              onBlur={(e) => e.target.value !== m.label && props.apply({ op: "updateMarker", markerId: m.id, at: null, label: e.target.value })}
              onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
            />
            <button title={t("marker.delete")} onClick={() => props.apply({ op: "removeMarker", markerId: m.id })}>
              ✕
            </button>
          </li>
        ))}
      </ul>
      <p className="muted small">{t("marker.hint")}</p>
      {chapters && chapters.chapters.length > 0 && (
        <div className="stack chapters-box">
          <strong>{t("chapters.title")}</strong>
          <textarea readOnly rows={Math.min(8, chapters.chapters.length)} value={chapters.text} spellCheck={false} />
          {chapters.warnings.length > 0 && (
            <ul className="warn small">
              {chapters.warnings.map((w, i) => (
                <li key={i}>
                  {w.kind === "tooFew" && t("chapters.tooFew", { n: w.count })}
                  {w.kind === "tooShort" && t("chapters.tooShort", { title: w.title, secs: w.secs })}
                </li>
              ))}
              <li className="muted">{t("chapters.stillMp4")}</li>
            </ul>
          )}
          <div className="row">
            <button
              onClick={async () => {
                await navigator.clipboard.writeText(chapters.text);
                setCopied(true);
              }}
            >
              {t("chapters.copy")}
            </button>
            {copied && <span className="muted small">{t("export.copied")}</span>}
          </div>
        </div>
      )}
    </Dialog>
  );
}
