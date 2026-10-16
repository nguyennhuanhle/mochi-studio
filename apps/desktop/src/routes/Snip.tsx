import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type SnipInit } from "../bindings";

type Rect = { x: number; y: number; w: number; h: number };

/**
 * C01 (v2): màn hình "đóng băng" để chọn vùng chụp. Nền = ảnh chụp lúc bấm phím tắt (pixel vật lý), cửa
 * sổ phủ đúng màn hình đó. Kéo = chọn vùng; bấm = chọn cửa sổ dưới con trỏ; Enter = cả màn hình (hoặc
 * vùng đã chọn); Esc = hủy. Với vùng / cửa sổ đã chọn: "Chụp cuộn" (C02, khóa khi đang quay video).
 */
export default function Snip() {
  const { t } = useTranslation();
  const [init, setInit] = useState<SnipInit | null>(null);
  const [sel, setSel] = useState<Rect | null>(null);
  const [hover, setHover] = useState<Rect | null>(null);
  const [error, setError] = useState<string | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const selRef = useRef<Rect | null>(null);
  selRef.current = sel;
  // CSS px → pixel ảnh (cửa sổ phủ đúng kích thước vật lý của màn hình).
  const k = init ? init.width / window.innerWidth : 1;

  const finish = (r: Rect | null, scroll = false) =>
    commands.snipFinish(r && init ? { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k } : null, scroll).then((res) => {
      if (res.status === "error") setError(res.error === "recording" ? t("snip.scrollRecording") : res.error);
    });

  useEffect(() => {
    document.documentElement.classList.add("overlay-window");
    commands.snipInit().then((r) => r.status === "ok" && setInit(r.data));
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") finish(null);
      if (e.key === "Enter") finish(selRef.current ?? { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const windowAt = (x: number, y: number): Rect | null => {
    const w = init?.windows.find((w) => x * k >= w.x && x * k < w.x + w.w && y * k >= w.y && y * k < w.y + w.h);
    return w ? { x: w.x / k, y: w.y / k, w: w.w / k, h: w.h / k } : null;
  };

  const shown = sel ?? (drag.current ? null : hover);
  return (
    <div
      className="snip"
      style={{ backgroundImage: init ? `url(${init.image})` : undefined }}
      onMouseDown={(e) => {
        if (e.button !== 0 || (e.target as HTMLElement).closest(".snip-toolbar")) return;
        drag.current = { x: e.clientX, y: e.clientY, moved: false };
        setSel(null);
      }}
      onMouseMove={(e) => {
        const d = drag.current;
        if (!d) return setHover(windowAt(e.clientX, e.clientY));
        if (Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) > 4) d.moved = true;
        if (d.moved) setSel({ x: Math.min(d.x, e.clientX), y: Math.min(d.y, e.clientY), w: Math.abs(e.clientX - d.x), h: Math.abs(e.clientY - d.y) });
      }}
      onMouseUp={(e) => {
        const d = drag.current;
        drag.current = null;
        if (d && !d.moved) setSel(windowAt(e.clientX, e.clientY) ?? { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight });
      }}
    >
      {shown && (
        <div className={sel ? "snip-sel" : "snip-sel hover"} style={{ left: shown.x, top: shown.y, width: shown.w, height: shown.h }}>
          <span className="snip-size">
            {Math.round(shown.w * k)} × {Math.round(shown.h * k)}
          </span>
        </div>
      )}
      {sel && (
        <div className="snip-toolbar row" style={{ left: Math.min(sel.x, window.innerWidth - 330), top: Math.min(sel.y + sel.h + 8, window.innerHeight - 52) }}>
          <button className="primary" onClick={() => finish(sel)}>
            ✓ {t("snip.capture")}
          </button>
          <button disabled={!init?.canScroll} title={init?.canScroll ? t("snip.scrollHint") : t("snip.scrollRecording")} onClick={() => finish(sel, true)}>
            ⇣ {t("snip.scroll")}
          </button>
          <button onClick={() => finish(null)}>✕</button>
        </div>
      )}
      {!sel && <div className="snip-hint">{t("snip.hint")}</div>}
      {error && <div className="snip-hint error">{error}</div>}
    </div>
  );
}

/** C02: thanh nhỏ khi đang chụp cuộn (không lọt vào ảnh chụp). */
export function ScrollBar() {
  const { t } = useTranslation();
  const [height, setHeight] = useState(0);
  useEffect(() => {
    document.documentElement.classList.add("overlay-window");
    const un = events.scrollProgress.listen((e) => setHeight(e.payload.height));
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && commands.snipScrollStop();
    window.addEventListener("keydown", onKey);
    return () => {
      un.then((f) => f());
      window.removeEventListener("keydown", onKey);
    };
  }, []);
  return (
    <div className="scroll-bar row">
      <span className="rec-dot" />
      <span>{t("snip.scrolling", { px: height })}</span>
      <span style={{ flex: 1 }} />
      <button className="primary" onClick={() => commands.snipScrollStop()}>
        {t("snip.stop")}
      </button>
    </div>
  );
}
