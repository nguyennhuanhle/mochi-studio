import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useHidePreview } from "./Dialog";

export type PaletteCommand = {
  id: string;
  label: string;
  /** Phím tắt sẵn có của lệnh (chỉ để hiển thị). */
  shortcut?: string;
  disabled?: boolean;
  run: () => void;
};

/** Bỏ dấu tiếng Việt + chữ thường để gõ "chen chu" vẫn tìm ra "Chèn chữ". */
function fold(s: string) {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "d").toLowerCase();
}

/** E22 (v2): bảng lệnh Ctrl+K — tìm và chạy mọi lệnh của editor bằng bàn phím. */
export default function CommandPalette(props: { commands: PaletteCommand[]; onClose: () => void }) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  // Preview là cửa sổ native nằm trên giao diện web → phải ẩn, không thì che mất bảng lệnh.
  useHidePreview();

  const shown = useMemo(() => {
    const words = fold(query).split(/\s+/).filter(Boolean);
    return props.commands.filter((c) => {
      const hay = fold(`${c.label} ${c.shortcut ?? ""}`);
      return words.every((w) => hay.includes(w));
    });
  }, [query, props.commands]);

  useEffect(() => input.current?.focus(), []);
  useEffect(() => setIndex(0), [query]);
  useEffect(() => {
    list.current?.children[index]?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const run = (c: PaletteCommand | undefined) => {
    if (!c || c.disabled) return;
    props.onClose();
    c.run();
  };

  return (
    <div className="palette-backdrop" onMouseDown={props.onClose}>
      <div className="palette" role="dialog" aria-label={t("palette.title")} onMouseDown={(e) => e.stopPropagation()}>
        <input
          ref={input}
          value={query}
          placeholder={t("palette.placeholder")}
          aria-label={t("palette.placeholder")}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") props.onClose();
            else if (e.key === "ArrowDown") {
              e.preventDefault();
              setIndex((i) => Math.min(shown.length - 1, i + 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setIndex((i) => Math.max(0, i - 1));
            } else if (e.key === "Enter") {
              e.preventDefault();
              run(shown[index]);
            }
          }}
        />
        <ul ref={list} className="palette-list" role="listbox">
          {shown.map((c, i) => (
            <li
              key={c.id}
              role="option"
              aria-selected={i === index}
              aria-disabled={c.disabled}
              className={[i === index ? "on" : "", c.disabled ? "disabled" : ""].join(" ")}
              onMouseEnter={() => setIndex(i)}
              onClick={() => run(c)}
            >
              <span>{c.label}</span>
              {c.shortcut && <kbd>{c.shortcut}</kbd>}
            </li>
          ))}
          {shown.length === 0 && <li className="muted">{t("palette.none")}</li>}
        </ul>
      </div>
    </div>
  );
}
