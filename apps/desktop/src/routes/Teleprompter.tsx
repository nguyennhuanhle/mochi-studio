import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type TeleprompterSettings } from "../bindings";

/**
 * R14 (v2): teleprompter — ghi chú tự cuộn trong cửa sổ nổi riêng (không lọt vào bản quay).
 * Space / bấm vào chữ = chạy / dừng; ↑ ↓ = tốc độ; Home = về đầu. Ghi chú và tùy chọn lưu tự động.
 */
export default function Teleprompter() {
  const { t } = useTranslation();
  const [s, setS] = useState<TeleprompterSettings | null>(null);
  const [editing, setEditing] = useState(false);
  const [running, setRunning] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const pos = useRef(0);
  const save = useRef<number | undefined>(undefined);

  useEffect(() => {
    // Cửa sổ trong suốt: độ "Nền" (opacity) nhìn xuyên được xuống màn hình bên dưới.
    document.documentElement.classList.add("overlay-window");
    commands.teleprompterGet().then((v) => {
      setS(v);
      setEditing(!v.text.trim());
    });
  }, []);

  // Lưu sau khi ngừng sửa 500 ms (chỉ phần teleprompter của settings).
  const update = (patch: Partial<TeleprompterSettings>) => {
    setS((cur) => {
      if (!cur) return cur;
      const next = { ...cur, ...patch };
      window.clearTimeout(save.current);
      save.current = window.setTimeout(() => commands.teleprompterSave(next), 500);
      return next;
    });
  };

  // Cuộn mượt theo thời gian thực (không phụ thuộc tốc độ khung hình).
  useEffect(() => {
    if (!running || !s) return;
    let last = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const el = scroller.current;
      if (el) {
        pos.current = Math.min(pos.current + ((now - last) / 1000) * s.speed, el.scrollHeight - el.clientHeight);
        el.scrollTop = pos.current;
        if (pos.current >= el.scrollHeight - el.clientHeight - 1) setRunning(false);
      }
      last = now;
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [running, s]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (editing || !s) return;
      if (e.code === "Space") {
        e.preventDefault();
        setRunning((r) => !r);
      } else if (e.key === "ArrowUp") update({ speed: Math.min(200, s.speed + 5) });
      else if (e.key === "ArrowDown") update({ speed: Math.max(5, s.speed - 5) });
      else if (e.key === "Home") {
        pos.current = 0;
        if (scroller.current) scroller.current.scrollTop = 0;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  if (!s) return null;
  return (
    <div className="teleprompter" style={{ background: `rgba(16, 15, 20, ${s.opacity})` }}>
      <div className="tp-bar row small">
        {!editing && (
          <button className="primary" onClick={() => setRunning((r) => !r)} title="Space">
            {running ? "❚❚" : "▶"}
          </button>
        )}
        <button
          onClick={() => {
            setRunning(false);
            setEditing((v) => !v);
          }}
        >
          {editing ? t("tp.done") : t("tp.edit")}
        </button>
        <label className="row" title="↑ ↓">
          {t("tp.speed")}
          <input type="range" min={5} max={200} value={s.speed} onChange={(e) => update({ speed: Number(e.target.value) })} />
        </label>
        <label className="row">
          {t("tp.size")}
          <input type="range" min={16} max={96} value={s.fontSize} onChange={(e) => update({ fontSize: Number(e.target.value) })} />
        </label>
        <label className="row">
          {t("tp.opacity")}
          <input type="range" min={0.3} max={1} step={0.05} value={s.opacity} onChange={(e) => update({ opacity: Number(e.target.value) })} />
        </label>
        <label className="check">
          <input type="checkbox" checked={s.mirror} onChange={(e) => update({ mirror: e.target.checked })} />
          <span>{t("tp.mirror")}</span>
        </label>
      </div>
      {editing ? (
        <textarea
          className="tp-edit"
          autoFocus
          value={s.text}
          placeholder={t("tp.placeholder")}
          onChange={(e) => update({ text: e.target.value })}
        />
      ) : (
        <div
          ref={scroller}
          className="tp-text"
          style={{ fontSize: s.fontSize, transform: s.mirror ? "scaleX(-1)" : undefined }}
          onClick={() => setRunning((r) => !r)}
          onWheel={() => scroller.current && (pos.current = scroller.current.scrollTop)}
        >
          {s.text.trim() ? s.text : <span className="muted">{t("tp.empty")}</span>}
          <div style={{ height: "60vh" }} />
        </div>
      )}
    </div>
  );
}
