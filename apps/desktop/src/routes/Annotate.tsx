import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useSearchParams } from "react-router";
import { commands } from "../bindings";
import { useBrand } from "../lib/brand";

/** C03 (v2): một chú thích trên ảnh (tọa độ pixel ảnh gốc). */
type Item =
  | { kind: "arrow" | "line" | "rect" | "ellipse"; x0: number; y0: number; x1: number; y1: number; color: string; width: number }
  | { kind: "blur" | "pixelate"; x0: number; y0: number; x1: number; y1: number }
  | { kind: "text"; x: number; y: number; text: string; color: string; size: number; bg: string | null }
  | { kind: "callout"; x: number; y: number; tx: number; ty: number; text: string; color: string; size: number; bg: string }
  | { kind: "step"; x: number; y: number; n: number; color: string; size: number };
type Tool = "select" | "arrow" | "line" | "rect" | "ellipse" | "text" | "callout" | "blur" | "pixelate" | "step" | "crop";
type Doc = { version: 1; items: Item[]; crop: { x0: number; y0: number; x1: number; y1: number } | null };

const TOOLS: { id: Tool; icon: string }[] = [
  { id: "select", icon: "↖" },
  { id: "arrow", icon: "➚" },
  { id: "line", icon: "╱" },
  { id: "rect", icon: "▭" },
  { id: "ellipse", icon: "◯" },
  { id: "text", icon: "T" },
  { id: "callout", icon: "💬" },
  { id: "step", icon: "①" },
  { id: "blur", icon: "≋" },
  { id: "pixelate", icon: "▦" },
  { id: "crop", icon: "⛶" },
];

const norm = (a: number, b: number) => [Math.min(a, b), Math.max(a, b)] as const;

function bounds(it: Item): [number, number, number, number] {
  switch (it.kind) {
    case "text":
      return [it.x, it.y - it.size, it.x + it.text.length * it.size * 0.6, it.y + it.size * 0.3];
    case "callout":
      return [it.x - 10, it.y - it.size - 10, it.x + it.text.length * it.size * 0.6 + 10, it.y + it.size * 0.4 + 10];
    case "step":
      return [it.x - it.size, it.y - it.size, it.x + it.size, it.y + it.size];
    default: {
      const [x0, x1] = norm(it.x0, it.x1);
      const [y0, y1] = norm(it.y0, it.y1);
      return [x0, y0, x1, y1];
    }
  }
}

function move(it: Item, dx: number, dy: number): Item {
  switch (it.kind) {
    case "text":
    case "step":
      return { ...it, x: it.x + dx, y: it.y + dy };
    case "callout":
      return { ...it, x: it.x + dx, y: it.y + dy };
    default:
      return { ...it, x0: it.x0 + dx, y0: it.y0 + dy, x1: it.x1 + dx, y1: it.y1 + dy };
  }
}

/** Vẽ một chú thích lên `g` (gốc tọa độ = ảnh gốc). */
function draw(g: CanvasRenderingContext2D, it: Item, img: HTMLImageElement) {
  g.save();
  switch (it.kind) {
    case "rect":
    case "ellipse":
    case "line":
    case "arrow": {
      g.strokeStyle = g.fillStyle = it.color;
      g.lineWidth = it.width;
      g.lineCap = "round";
      g.lineJoin = "round";
      g.beginPath();
      if (it.kind === "rect") g.rect(Math.min(it.x0, it.x1), Math.min(it.y0, it.y1), Math.abs(it.x1 - it.x0), Math.abs(it.y1 - it.y0));
      else if (it.kind === "ellipse") g.ellipse((it.x0 + it.x1) / 2, (it.y0 + it.y1) / 2, Math.abs(it.x1 - it.x0) / 2, Math.abs(it.y1 - it.y0) / 2, 0, 0, Math.PI * 2);
      else {
        const len = Math.hypot(it.x1 - it.x0, it.y1 - it.y0) || 1;
        const [ux, uy] = [(it.x1 - it.x0) / len, (it.y1 - it.y0) / len];
        const head = it.kind === "arrow" ? Math.min(len * 0.6, Math.max(14, it.width * 4)) : 0;
        g.moveTo(it.x0, it.y0);
        g.lineTo(it.x1 - ux * head * 0.6, it.y1 - uy * head * 0.6);
        g.stroke();
        if (head > 0) {
          g.beginPath();
          g.moveTo(it.x1, it.y1);
          g.lineTo(it.x1 - ux * head - uy * head * 0.55, it.y1 - uy * head + ux * head * 0.55);
          g.lineTo(it.x1 - ux * head + uy * head * 0.55, it.y1 - uy * head - ux * head * 0.55);
          g.closePath();
          g.fill();
        }
        break;
      }
      g.stroke();
      break;
    }
    case "blur":
    case "pixelate": {
      const [x0, x1] = norm(it.x0, it.x1);
      const [y0, y1] = norm(it.y0, it.y1);
      const [w, h] = [Math.max(1, x1 - x0), Math.max(1, y1 - y0)];
      if (it.kind === "blur") {
        g.beginPath();
        g.rect(x0, y0, w, h);
        g.clip();
        g.filter = `blur(${Math.max(6, Math.min(w, h) / 10)}px)`;
        g.drawImage(img, 0, 0);
      } else {
        // Khảm: thu nhỏ vùng rồi phóng lại không làm mượt.
        const cell = Math.max(8, Math.min(w, h) / 6);
        const small = document.createElement("canvas");
        small.width = Math.max(1, Math.round(w / cell));
        small.height = Math.max(1, Math.round(h / cell));
        small.getContext("2d")!.drawImage(img, x0, y0, w, h, 0, 0, small.width, small.height);
        g.imageSmoothingEnabled = false;
        g.drawImage(small, 0, 0, small.width, small.height, x0, y0, w, h);
      }
      break;
    }
    case "text": {
      g.font = `600 ${it.size}px "Segoe UI", sans-serif`;
      if (it.bg) {
        const m = g.measureText(it.text);
        g.fillStyle = it.bg;
        g.fillRect(it.x - 6, it.y - it.size, m.width + 12, it.size * 1.3);
      }
      g.fillStyle = it.color;
      g.fillText(it.text, it.x, it.y);
      break;
    }
    case "callout": {
      g.font = `600 ${it.size}px "Segoe UI", sans-serif`;
      const m = g.measureText(it.text);
      const [bx, by, bw, bh] = [it.x - 10, it.y - it.size - 6, m.width + 20, it.size * 1.4 + 6];
      g.fillStyle = it.bg;
      g.beginPath();
      g.moveTo(bx + bw / 2 - 10, by + bh);
      g.lineTo(it.tx, it.ty);
      g.lineTo(bx + bw / 2 + 10, by + bh);
      g.closePath();
      g.fill();
      g.beginPath();
      g.roundRect(bx, by, bw, bh, 8);
      g.fill();
      g.fillStyle = it.color;
      g.fillText(it.text, it.x, it.y);
      break;
    }
    case "step": {
      g.fillStyle = it.color;
      g.beginPath();
      g.arc(it.x, it.y, it.size, 0, Math.PI * 2);
      g.fill();
      g.strokeStyle = "#FFFFFF";
      g.lineWidth = Math.max(2, it.size / 8);
      g.stroke();
      g.fillStyle = "#FFFFFF";
      g.font = `700 ${it.size * 1.1}px "Segoe UI", sans-serif`;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(String(it.n), it.x, it.y + 1);
      break;
    }
  }
  g.restore();
}

/**
 * C03 (v2): trình chú thích ảnh. Mở ảnh vừa chụp (hoặc ảnh bất kỳ); mũi tên, khung, chữ, callout, đánh số
 * bước, làm mờ / khảm, cắt ảnh. Lưu PNG / JPG thành file MỚI (ảnh gốc không đổi) + dữ liệu chú thích để sửa
 * lại; copy vào clipboard; đưa vào media bin của project đang mở.
 */
export default function Annotate() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const path = params.get("path") ?? "";
  const brand = useBrand();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  const [doc, setDoc] = useState<Doc>({ version: 1, items: [], crop: null });
  const [history, setHistory] = useState<Doc[]>([]);
  const [future, setFuture] = useState<Doc[]>([]);
  const [tool, setTool] = useState<Tool>("arrow");
  const [color, setColor] = useState("#E2557B");
  const [width, setWidth] = useState(6);
  const [selected, setSelected] = useState<number | null>(null);
  // Bản nháp đang kéo: state để vẽ + ref để `mouseup` đọc giá trị mới nhất (sự kiện chuột có thể tới trước
  // khi React kịp render).
  const [draft, setDraftState] = useState<Item | null>(null);
  const [cropDraft, setCropDraftState] = useState<Doc["crop"]>(null);
  const draftRef = useRef<Item | null>(null);
  const cropRef = useRef<Doc["crop"]>(null);
  const setDraft = (v: Item | null | ((d: Item | null) => Item | null)) => {
    draftRef.current = typeof v === "function" ? v(draftRef.current) : v;
    setDraftState(draftRef.current);
  };
  const setCropDraft = (v: Doc["crop"] | ((d: Doc["crop"]) => Doc["crop"])) => {
    cropRef.current = typeof v === "function" ? v(cropRef.current) : v;
    setCropDraftState(cropRef.current);
  };
  const [editing, setEditing] = useState<{ index: number; value: string } | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [hasProject, setHasProject] = useState(false);
  const note = params.get("note");
  const drag = useRef<{ x: number; y: number; moved: boolean; origin?: Item } | null>(null);

  useEffect(() => {
    if (!path) return;
    commands.annotRead(path).then((r) => {
      if (r.status !== "ok") return setMessage(r.error);
      const im = new Image();
      im.onload = () => setImg(im);
      im.src = r.data;
    });
    commands.annotLoad(path).then((json) => {
      if (!json) return;
      try {
        const d = JSON.parse(json) as Doc;
        if (d.version === 1 && Array.isArray(d.items)) setDoc(d);
      } catch {
        /* dữ liệu chú thích hỏng → bắt đầu trống */
      }
    });
    commands.projectView().then((v) => setHasProject(!!v));
  }, [path]);

  const commit = useCallback(
    (next: Doc) => {
      setHistory((h) => [...h.slice(-99), doc]);
      setFuture([]);
      setDoc(next);
    },
    [doc],
  );
  const undo = () => {
    const prev = history[history.length - 1];
    if (!prev) return;
    setFuture((f) => [doc, ...f]);
    setHistory((h) => h.slice(0, -1));
    setDoc(prev);
    setSelected(null);
  };
  const redo = () => {
    const [next, ...rest] = future;
    if (!next) return;
    setHistory((h) => [...h, doc]);
    setFuture(rest);
    setDoc(next);
  };

  // Vẽ lại toàn bộ.
  useEffect(() => {
    const c = canvas.current;
    if (!c || !img) return;
    c.width = img.naturalWidth;
    c.height = img.naturalHeight;
    const g = c.getContext("2d")!;
    g.drawImage(img, 0, 0);
    [...doc.items, ...(draft ? [draft] : [])].forEach((it) => draw(g, it, img));
    const crop = cropDraft ?? doc.crop;
    if (crop) {
      g.save();
      g.fillStyle = "#000000aa";
      const [x0, x1] = norm(crop.x0, crop.x1);
      const [y0, y1] = norm(crop.y0, crop.y1);
      g.beginPath();
      g.rect(0, 0, c.width, c.height);
      g.rect(x0, y0, x1 - x0, y1 - y0);
      g.fill("evenodd");
      g.restore();
    }
    if (selected != null && doc.items[selected]) {
      const [x0, y0, x1, y1] = bounds(doc.items[selected]);
      g.save();
      g.setLineDash([6, 4]);
      g.strokeStyle = "#4FC3F7";
      g.lineWidth = Math.max(2, c.width / 600);
      g.strokeRect(x0 - 4, y0 - 4, x1 - x0 + 8, y1 - y0 + 8);
      g.restore();
    }
  }, [img, doc, draft, cropDraft, selected]);

  const at = (e: React.MouseEvent) => {
    const r = canvas.current!.getBoundingClientRect();
    const k = canvas.current!.width / r.width;
    return { x: (e.clientX - r.left) * k, y: (e.clientY - r.top) * k };
  };
  const scale = () => (img ? Math.max(1, img.naturalWidth / 1400) : 1);
  const hit = (x: number, y: number) => {
    for (let i = doc.items.length - 1; i >= 0; i--) {
      const [x0, y0, x1, y1] = bounds(doc.items[i]);
      if (x >= x0 - 8 && x <= x1 + 8 && y >= y0 - 8 && y <= y1 + 8) return i;
    }
    return null;
  };

  function down(e: React.MouseEvent) {
    if (!img || e.button !== 0) return;
    const p = at(e);
    drag.current = { x: p.x, y: p.y, moved: false };
    const s = scale();
    if (tool === "select") {
      const i = hit(p.x, p.y);
      setSelected(i);
      if (i != null) drag.current.origin = doc.items[i];
      return;
    }
    if (tool === "text") {
      const it: Item = { kind: "text", x: p.x, y: p.y, text: t("annot.defaultText"), color, size: 28 * s, bg: null };
      commit({ ...doc, items: [...doc.items, it] });
      setEditing({ index: doc.items.length, value: it.text });
      drag.current = null;
      return;
    }
    if (tool === "step") {
      const n = doc.items.filter((x) => x.kind === "step").length + 1;
      commit({ ...doc, items: [...doc.items, { kind: "step", x: p.x, y: p.y, n, color, size: 18 * s }] });
      drag.current = null;
      return;
    }
    if (tool === "crop") return setCropDraft({ x0: p.x, y0: p.y, x1: p.x, y1: p.y });
    if (tool === "callout") return setDraft({ kind: "callout", tx: p.x, ty: p.y, x: p.x, y: p.y, text: t("annot.defaultText"), color: "#1D1B26", size: 26 * s, bg: brand.colors[3] ?? "#FFD54A" });
    if (tool === "blur" || tool === "pixelate") return setDraft({ kind: tool, x0: p.x, y0: p.y, x1: p.x, y1: p.y });
    setDraft({ kind: tool, x0: p.x, y0: p.y, x1: p.x, y1: p.y, color, width: width * s });
  }

  function moveMouse(e: React.MouseEvent) {
    const d = drag.current;
    if (!d) return;
    const p = at(e);
    if (Math.abs(p.x - d.x) + Math.abs(p.y - d.y) > 3) d.moved = true;
    if (tool === "select" && selected != null && d.origin) {
      const items = [...doc.items];
      items[selected] = move(d.origin, p.x - d.x, p.y - d.y);
      setDoc({ ...doc, items });
      return;
    }
    if (tool === "crop") return setCropDraft((c) => c && { ...c, x1: p.x, y1: p.y });
    setDraft((it) => {
      if (!it) return it;
      if (it.kind === "callout") return { ...it, x: p.x, y: p.y - 30 * scale() };
      if ("x0" in it) return { ...it, x1: p.x, y1: p.y };
      return it;
    });
  }

  function up() {
    const d = drag.current;
    drag.current = null;
    if (!d) return;
    if (tool === "select" && selected != null && d.origin && d.moved) {
      // Ghi một bước hoàn tác cho lần kéo (trạng thái trước khi kéo).
      const items = [...doc.items];
      setHistory((h) => [...h.slice(-99), { ...doc, items: doc.items.map((x, i) => (i === selected ? d.origin! : x)) }]);
      setFuture([]);
      setDoc({ ...doc, items });
      return;
    }
    const cropNow = cropRef.current;
    if (tool === "crop" && cropNow) {
      const ok = Math.abs(cropNow.x1 - cropNow.x0) > 16 && Math.abs(cropNow.y1 - cropNow.y0) > 16;
      commit({ ...doc, crop: ok ? cropNow : null });
      setCropDraft(null);
      return;
    }
    const draft = draftRef.current;
    if (draft) {
      const big = "x0" in draft ? Math.abs(draft.x1 - draft.x0) + Math.abs(draft.y1 - draft.y0) > 6 : true;
      if (big) {
        commit({ ...doc, items: [...doc.items, draft] });
        if (draft.kind === "callout") setEditing({ index: doc.items.length, value: draft.text });
      }
      setDraft(null);
    }
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === "INPUT") return;
      if (e.ctrlKey && e.key.toLowerCase() === "z") (e.preventDefault(), undo());
      if (e.ctrlKey && e.key.toLowerCase() === "y") (e.preventDefault(), redo());
      if ((e.key === "Delete" || e.key === "Backspace") && selected != null) {
        commit({ ...doc, items: doc.items.filter((_, i) => i !== selected) });
        setSelected(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  /** Ảnh xuất (đã cắt) dạng data URL. */
  function render(jpg: boolean): string {
    const crop = doc.crop;
    const full = document.createElement("canvas");
    full.width = img!.naturalWidth;
    full.height = img!.naturalHeight;
    const g = full.getContext("2d")!;
    g.drawImage(img!, 0, 0);
    doc.items.forEach((it) => draw(g, it, img!));
    if (!crop) return full.toDataURL(jpg ? "image/jpeg" : "image/png", 0.92);
    const [x0, x1] = norm(crop.x0, crop.x1).map((v) => Math.round(Math.max(0, Math.min(full.width, v))));
    const [y0, y1] = norm(crop.y0, crop.y1).map((v) => Math.round(Math.max(0, Math.min(full.height, v))));
    const out = document.createElement("canvas");
    out.width = Math.max(1, x1 - x0);
    out.height = Math.max(1, y1 - y0);
    out.getContext("2d")!.drawImage(full, x0, y0, out.width, out.height, 0, 0, out.width, out.height);
    return out.toDataURL(jpg ? "image/jpeg" : "image/png", 0.92);
  }

  async function save(jpg: boolean) {
    const r = await commands.annotSave(path, jpg, render(jpg), JSON.stringify(doc));
    if (r.status === "error") {
      setMessage(t("annot.saveFailed", { detail: r.error }));
      return null;
    }
    setMessage(t("annot.saved", { name: r.data.split(/[\\/]/).pop() }));
    return r.data;
  }

  const it = selected != null ? doc.items[selected] : null;
  const setSel = (patch: Partial<Item>) => {
    if (selected == null) return;
    commit({ ...doc, items: doc.items.map((x, i) => (i === selected ? ({ ...x, ...patch } as Item) : x)) });
  };

  return (
    <div className="annot">
      <div className="annot-top row">
        <button onClick={() => navigate(-1)}>←</button>
        <strong className="ellipsis">{path.split(/[\\/]/).pop()}</strong>
        <span style={{ flex: 1 }} />
        <button disabled={!history.length} onClick={undo} title="Ctrl+Z">
          ↶
        </button>
        <button disabled={!future.length} onClick={redo} title="Ctrl+Y">
          ↷
        </button>
        <button onClick={() => save(false)}>{t("annot.savePng")}</button>
        <button onClick={() => save(true)}>{t("annot.saveJpg")}</button>
        <button
          onClick={async () => {
            const p = await save(false);
            if (!p) return;
            const r = await commands.clipboardCopyImage(p);
            setMessage(r.status === "ok" ? t("annot.copied") : t("annot.copyFailed", { detail: r.error }));
          }}
        >
          {t("annot.copy")}
        </button>
        {hasProject && (
          <button
            className="primary"
            onClick={async () => {
              const p = await save(false);
              if (!p) return;
              const r = await commands.mediaImport([p]);
              setMessage(r.status === "ok" ? t("annot.addedToProject") : t("annot.saveFailed", { detail: JSON.stringify(r.error) }));
            }}
          >
            {t("annot.addToProject")}
          </button>
        )}
      </div>
      <div className="annot-tools row">
        {TOOLS.map((x) => (
          <button key={x.id} className={tool === x.id ? "on" : ""} title={t(`annot.tool_${x.id}`)} onClick={() => (setTool(x.id), setSelected(null))}>
            {x.icon}
          </button>
        ))}
        <span className="sep" />
        {[...new Set(["#E2557B", "#FFD54A", "#4FC3F7", "#2F9E6B", "#1D1B26", "#FFFFFF", ...brand.colors])].slice(0, 10).map((c) => (
          <button key={c} className={c === color ? "swatch on" : "swatch"} style={{ background: c }} aria-label={c} onClick={() => (setColor(c), it && "color" in it && setSel({ color: c } as Partial<Item>))} />
        ))}
        <span className="sep" />
        <label className="row small">
          {t("annot.width")}
          <input type="range" min={2} max={20} value={width} onChange={(e) => setWidth(Number(e.target.value))} />
        </label>
        {doc.crop && <button onClick={() => commit({ ...doc, crop: null })}>{t("annot.clearCrop")}</button>}
        {it && (
          <button onClick={() => (commit({ ...doc, items: doc.items.filter((_, i) => i !== selected) }), setSelected(null))}>
            {t("annot.delete")}
          </button>
        )}
        {it && (it.kind === "text" || it.kind === "callout") && <button onClick={() => setEditing({ index: selected!, value: it.text })}>{t("annot.editText")}</button>}
      </div>
      {note && <div className="info-box small">{t(`snip.note_${note}`)}</div>}
      {message && <div className="info-box small">{message}</div>}
      <div className="annot-stage">
        <canvas ref={canvas} className={`annot-canvas tool-${tool}`} onMouseDown={down} onMouseMove={moveMouse} onMouseUp={up} onMouseLeave={up} />
      </div>
      {editing && (
        <div className="annot-edit row">
          <input
            autoFocus
            value={editing.value}
            maxLength={200}
            onChange={(e) => setEditing({ ...editing, value: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                const items = doc.items.map((x, i) => (i === editing.index && (x.kind === "text" || x.kind === "callout") ? { ...x, text: editing.value || " " } : x));
                setDoc({ ...doc, items });
                setEditing(null);
              }
              if (e.key === "Escape") setEditing(null);
            }}
          />
          <span className="muted small">{t("annot.enterToApply")}</span>
        </div>
      )}
      <p className="muted small">{t("annot.hint")}</p>
    </div>
  );
}
