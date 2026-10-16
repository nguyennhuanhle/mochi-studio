import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type StrokeTool } from "../bindings";

const COLORS = ["#E2557B", "#FFD54A", "#4FC3F7", "#2F9E6B", "#FFFFFF", "#1D1B26"];
const WIDTHS = [0.3, 0.6, 1.2];
/** Giây còn hiện sau khi vẽ xong (rồi mờ 0,4 s) — khớp với khi xem lại trong editor. */
const HOLD = 3;
const FADE = 0.4;

type Live = { tool: StrokeTool; color: string; width: number; hold: number | null; points: [number, number, number][]; doneAt?: number };

/**
 * R12 (v2): lớp vẽ phủ màn hình đang quay (không lọt vào bản quay). Bình thường chuột xuyên qua; bật
 * bút bằng phím tắt / nút ✏ thì vẽ được. Mỗi nét vẽ xong gửi về trình quay thành dữ liệu riêng.
 */
export default function Draw() {
  const { t } = useTranslation();
  // Lớp vẽ được tạo bởi lần bấm bút đầu tiên → mở sẵn ở chế độ vẽ (`#/draw?on=1`).
  const [on, setOn] = useState(() => new URLSearchParams(window.location.hash.split("?")[1] ?? "").get("on") === "1");
  const [tool, setTool] = useState<StrokeTool>("pen");
  const [color, setColor] = useState(COLORS[0]);
  const [width, setWidth] = useState(WIDTHS[1]);
  const [keep, setKeep] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const strokes = useRef<Live[]>([]);
  const current = useRef<Live | null>(null);
  const started = useRef(0);

  useEffect(() => {
    document.documentElement.classList.add("overlay-window");
    const un = events.drawToggle.listen(() => setOn((v) => !v));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    commands.drawSetInteractive(on);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOn(false);
      // R12: phím xóa hết nét (khi đang bật bút).
      if (on && (e.key === "Delete" || e.key === "Backspace")) {
        strokes.current = [];
        commands.drawClear();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [on]);

  // Vẽ lại liên tục (mờ dần các nét hết giờ).
  useEffect(() => {
    let raf = 0;
    const frame = () => {
      const c = canvas.current;
      if (c) {
        const dpr = window.devicePixelRatio || 1;
        if (c.width !== Math.round(innerWidth * dpr)) {
          c.width = Math.round(innerWidth * dpr);
          c.height = Math.round(innerHeight * dpr);
        }
        const g = c.getContext("2d")!;
        g.clearRect(0, 0, c.width, c.height);
        const now = performance.now();
        strokes.current = strokes.current.filter((s) => s.hold === null || !s.doneAt || now - s.doneAt < (s.hold + FADE) * 1000);
        for (const s of [...strokes.current, ...(current.current ? [current.current] : [])]) {
          let a = 1;
          if (s.hold !== null && s.doneAt) a = Math.max(0, Math.min(1, 1 - ((now - s.doneAt) / 1000 - s.hold) / FADE));
          paint(g, s, a, c.width, c.height);
        }
      }
      raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, []);

  const norm = (e: React.PointerEvent): [number, number, number] => [e.clientX / innerWidth, e.clientY / innerHeight, performance.now() - started.current];

  return (
    <div className={on ? "draw-layer on" : "draw-layer"}>
      <canvas
        ref={canvas}
        className="draw-canvas"
        onPointerDown={(e) => {
          if (!on) return;
          (e.target as HTMLElement).setPointerCapture(e.pointerId);
          started.current = performance.now();
          current.current = { tool, color, width, hold: keep ? null : HOLD, points: [norm(e)] };
        }}
        onPointerMove={(e) => {
          const s = current.current;
          if (!s) return;
          const p = norm(e);
          if (s.tool === "arrow" || s.tool === "rectangle") s.points = [s.points[0], p];
          else s.points.push(p);
        }}
        onPointerUp={() => {
          const s = current.current;
          current.current = null;
          if (!s) return;
          s.doneAt = performance.now();
          strokes.current.push(s);
          commands.drawStroke({ tool: s.tool, color: s.color, width: s.width, holdSecs: s.hold, points: s.points });
        }}
      />
      {on && (
        <div className="draw-toolbar row">
          {(["pen", "highlighter", "arrow", "rectangle"] as StrokeTool[]).map((k) => (
            <button key={k} className={tool === k ? "on" : ""} title={t(`draw.tool_${k}`)} onClick={() => setTool(k)}>
              {{ pen: "✏", highlighter: "🖍", arrow: "➚", rectangle: "▭" }[k]}
            </button>
          ))}
          <span className="sep" />
          {COLORS.map((c) => (
            <button key={c} className={c === color ? "swatch on" : "swatch"} style={{ background: c }} aria-label={c} onClick={() => setColor(c)} />
          ))}
          <span className="sep" />
          {WIDTHS.map((w, i) => (
            <button key={w} className={w === width ? "on" : ""} onClick={() => setWidth(w)} title={t("draw.width")}>
              {["S", "M", "L"][i]}
            </button>
          ))}
          <label className="check small">
            <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} />
            <span>{t("draw.keep")}</span>
          </label>
          <button
            onClick={() => {
              strokes.current = [];
              commands.drawClear();
            }}
          >
            {t("draw.clear")} (Del)
          </button>
          <button className="primary" onClick={() => setOn(false)}>
            {t("draw.done")}
          </button>
        </div>
      )}
    </div>
  );
}

function paint(g: CanvasRenderingContext2D, s: Live, alpha: number, w: number, h: number) {
  if (s.points.length === 0 || alpha <= 0) return;
  const lw = (s.width / 100) * Math.min(w, h) * (s.tool === "highlighter" ? 3 : 1);
  g.save();
  g.globalAlpha = alpha * (s.tool === "highlighter" ? 0.4 : 1);
  g.strokeStyle = g.fillStyle = s.color;
  g.lineWidth = lw;
  g.lineCap = s.tool === "highlighter" ? "square" : "round";
  g.lineJoin = "round";
  const p = (i: number) => [s.points[i][0] * w, s.points[i][1] * h] as const;
  const [x0, y0] = p(0);
  const [x1, y1] = p(s.points.length - 1);
  g.beginPath();
  if (s.tool === "rectangle") g.rect(Math.min(x0, x1), Math.min(y0, y1), Math.abs(x1 - x0), Math.abs(y1 - y0));
  else if (s.tool === "arrow") {
    const len = Math.hypot(x1 - x0, y1 - y0) || 1;
    const [ux, uy] = [(x1 - x0) / len, (y1 - y0) / len];
    const head = Math.min(len, Math.max(12, lw * 4));
    g.moveTo(x0, y0);
    g.lineTo(x1 - ux * head * 0.6, y1 - uy * head * 0.6);
    g.stroke();
    g.beginPath();
    g.moveTo(x1, y1);
    g.lineTo(x1 - ux * head - uy * head * 0.55, y1 - uy * head + ux * head * 0.55);
    g.lineTo(x1 - ux * head + uy * head * 0.55, y1 - uy * head - ux * head * 0.55);
    g.closePath();
    g.fill();
    g.restore();
    return;
  } else {
    g.moveTo(x0, y0);
    for (let i = 1; i < s.points.length; i++) g.lineTo(...p(i));
    if (s.points.length === 1) g.lineTo(x0 + 0.01, y0);
  }
  g.stroke();
  g.restore();
}
