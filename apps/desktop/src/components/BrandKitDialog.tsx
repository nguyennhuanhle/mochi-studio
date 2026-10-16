import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ClipContent, type Corner, type EditOp, type EditorError, type MusicTrack, type ProjectView, type Result, type Transition, type TransitionKind, type Watermark } from "../bindings";
import { brandFont, useBrand } from "../lib/brand";
import { TICKS_PER_SECOND, editorErrorMessage } from "../lib/editor";
import { Select, Slider } from "./controls";
import Dialog from "./Dialog";

type Layout = "center" | "band" | "minimal";
const CORNERS: Corner[] = ["topLeft", "topRight", "bottomLeft", "bottomRight"];
const ticks = (s: number) => Math.round(s * TICKS_PER_SECOND);

/**
 * E21 (v2): thương hiệu cho video — logo / watermark, intro / outro mẫu (chữ động lấy màu + font từ
 * theme thương hiệu, sửa được như chữ thường), nhạc nền (thư viện CC0 đi kèm hoặc file riêng).
 */
export default function BrandKitDialog(props: {
  view: ProjectView;
  apply: (op: EditOp) => Promise<boolean>;
  onView: (v: ProjectView) => void;
  onError: (msg: string) => void;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const brand = useBrand();
  const [music, setMusic] = useState<MusicTrack[]>([]);
  const [layout, setLayout] = useState<Layout>("center");
  const [title, setTitle] = useState(props.view.project.name);
  const [subtitle, setSubtitle] = useState("");
  const [secs, setSecs] = useState(4);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    commands.musicLibrary().then(setMusic);
  }, []);

  const wm = props.view.project.watermark ?? null;
  const logoMedia = wm ? props.view.project.media.find((m) => m.id === wm.mediaId) : undefined;
  const setWm = (patch: Partial<Watermark>) => wm && props.apply({ op: "setWatermark", watermark: { ...wm, ...patch } });
  const run = async (f: () => Promise<Result<ProjectView, EditorError>>) => {
    setBusy(true);
    try {
      const r = await f();
      if (r.status === "ok") props.onView(r.data);
      else props.onError(editorErrorMessage(t, r.error));
    } finally {
      setBusy(false);
    }
  };
  const setLogo = (path: string | null | undefined) => path && run(() => commands.editorSetLogo(path));
  const addMusic = (path: string | null | undefined) => path && run(() => commands.editorAddMusic(path, t("brandkit.musicTrack")));

  // Màu: nhấn = màu thứ 3 của theme (mặc định hồng Mochi), nền = màu thứ 2 (mặc định tím than).
  const accent = brand.colors[2] ?? "#E2557B";
  const dark = brand.colors[1] ?? "#1D1B26";
  const insert = (outro: boolean) => {
    const len = ticks(secs);
    const at = outro ? props.view.duration : 0;
    const tr = (kind: TransitionKind, s: number): Transition => ({ kind, duration: ticks(Math.min(s, secs / 3)) });
    const text = (s: string, size: number): ClipContent => ({ type: "text", text: s, font: brandFont(), sizePx: size, color: "#FFFFFF", background: null });
    const rect = (x0: number, y0: number, x1: number, y1: number, fill: string): ClipContent => ({ type: "shape", shape: "rectangle", x0, y0, x1, y1, stroke: fill, strokeWidth: 0, fill });
    const pos = (y: number) => ({ x: 0.5, y, scale: 1, opacity: 1, rotation: 0 });
    const item = (content: ClipContent, from: number, inn: Transition | null, out: Transition | null, y?: number): EditOp => ({
      op: "addOverlay",
      content,
      start: at + ticks(from),
      duration: len - ticks(from),
      trackId: null,
      transitionIn: inn,
      transitionOut: out,
      transform: y === undefined ? null : pos(y),
    });
    const fadeOut = tr("fade", 0.5);
    const sub = subtitle.trim();
    const ops: EditOp[] = outro ? [] : [{ op: "insertGap", at: 0, duration: len }];
    if (layout === "center") {
      ops.push(item(rect(0, 0, 1, 1, dark), 0, null, fadeOut));
      ops.push(item(rect(0.4, 0.535, 0.6, 0.545, accent), 0.5, tr("wipeRight", 0.6), fadeOut));
      ops.push(item(text(title, 96), 0.2, tr("slideUp", 0.6), fadeOut, 0.44));
      if (sub) ops.push(item(text(sub, 44), 0.7, tr("fade", 0.6), fadeOut, 0.62));
    } else if (layout === "band") {
      ops.push(item(rect(0, 0, 1, 1, accent), 0, null, fadeOut));
      ops.push(item(rect(0, 0.6, 1, 0.84, dark), 0.2, tr("slideLeft", 0.6), fadeOut));
      ops.push(item(text(title, 72), 0.4, tr("slideLeft", 0.6), fadeOut, 0.68));
      if (sub) ops.push(item(text(sub, 38), 0.8, tr("fade", 0.5), fadeOut, 0.77));
    } else {
      ops.push(item(rect(0, 0, 1, 1, dark), 0, null, fadeOut));
      ops.push(item(text(title, 80), 0.2, tr("typewriter", 1.2), fadeOut, sub ? 0.46 : 0.5));
      if (sub) ops.push(item(text(sub, 40), 1.4, tr("fade", 0.5), fadeOut, 0.58));
    }
    props.apply({ op: "batch", ops });
  };
  const vi = i18n.language.startsWith("vi");

  return (
    <Dialog title={t("brandkit.title")} onClose={props.onClose} actions={<button onClick={props.onClose}>{t("common.close")}</button>}>
      <div className="stack brandkit">
        <section className="stack">
          <strong>{t("brandkit.logo")}</strong>
          <div className="row wrap">
            {brand.logo && (
              <button disabled={busy} onClick={() => setLogo(brand.logo)}>
                {t("brandkit.useBrandLogo")}
              </button>
            )}
            <button disabled={busy} onClick={async () => setLogo(await commands.pickBrandFile(false))}>
              {t("brandkit.pickLogo")}
            </button>
            {wm && <button onClick={() => props.apply({ op: "setWatermark", watermark: null })}>{t("brandkit.removeLogo")}</button>}
          </div>
          {wm ? (
            <>
              <span className="muted small">{t("brandkit.current", { name: logoMedia?.name ?? "?" })}</span>
              <Select<Corner> label={t("brandkit.corner")} value={wm.corner} options={CORNERS.map((c) => ({ value: c, label: t(`brandkit.corner_${c}`) }))} onChange={(corner) => setWm({ corner })} />
              <Slider label={t("brandkit.size")} value={wm.size * 100} min={3} max={50} format={(v) => `${Math.round(v)}%`} onCommit={(v) => setWm({ size: v / 100 })} />
              <Slider label={t("brandkit.opacity")} value={wm.opacity * 100} min={5} max={100} format={(v) => `${Math.round(v)}%`} onCommit={(v) => setWm({ opacity: v / 100 })} />
              <Slider label={t("brandkit.margin")} value={wm.margin * 100} min={0} max={20} format={(v) => `${Math.round(v)}%`} onCommit={(v) => setWm({ margin: v / 100 })} />
            </>
          ) : (
            <span className="muted small">{t("brandkit.noLogo")}</span>
          )}
        </section>

        <section className="stack">
          <strong>{t("brandkit.intro")}</strong>
          <Select<Layout>
            label={t("brandkit.layout")}
            value={layout}
            options={(["center", "band", "minimal"] as Layout[]).map((l) => ({ value: l, label: t(`brandkit.layout_${l}`) }))}
            onChange={setLayout}
          />
          <label className="field">
            <span>{t("brandkit.titleText")}</span>
            <input value={title} maxLength={120} onChange={(e) => setTitle(e.target.value)} />
          </label>
          <label className="field">
            <span>{t("brandkit.subtitleText")}</span>
            <input value={subtitle} maxLength={160} onChange={(e) => setSubtitle(e.target.value)} />
          </label>
          <Slider label={t("brandkit.seconds")} value={secs} min={2} max={10} step={0.5} format={(v) => `${v.toFixed(1)} s`} onCommit={setSecs} />
          <div className="row wrap">
            <button className="primary" disabled={!title.trim()} onClick={() => insert(false)}>
              {t("brandkit.addIntro")}
            </button>
            <button disabled={!title.trim()} onClick={() => insert(true)}>
              {t("brandkit.addOutro")}
            </button>
          </div>
          <p className="muted small">{t("brandkit.introHint")}</p>
        </section>

        <section className="stack">
          <strong>{t("brandkit.music")}</strong>
          <ul className="plain-list music-list">
            {music.map((m) => (
              <li key={m.id} className="row">
                <span>{vi ? m.nameVi : m.nameEn}</span>
                <span className="muted small">{m.seconds.toFixed(0)} s · CC0</span>
                <span style={{ flex: 1 }} />
                <button disabled={busy} onClick={() => addMusic(m.path)}>
                  {t("brandkit.addMusic")}
                </button>
              </li>
            ))}
          </ul>
          <button disabled={busy} onClick={async () => addMusic(await commands.pickBrandFile(true))}>
            {t("brandkit.pickMusic")}
          </button>
          <p className="muted small">{t("brandkit.musicHint")}</p>
        </section>

        <p className="muted small">{t("brandkit.animatedHint")}</p>
      </div>
    </Dialog>
  );
}
