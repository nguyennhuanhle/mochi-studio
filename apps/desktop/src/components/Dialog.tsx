import { useEffect, type ReactNode } from "react";
import { commands } from "../bindings";

/** Số hộp thoại đang mở — preview native (HWND con) phải ẩn khi có hộp thoại đè lên. */
let openDialogs = 0;
/** Số thứ tự lệnh ẩn / hiện gửi sang Rust (lệnh có thể tới sai thứ tự — Rust bỏ lệnh cũ). */
let seq = 0;

/** Ẩn preview native trong lúc component này hiện (hộp thoại, bảng lệnh Ctrl+K…). */
export function useHidePreview() {
  useEffect(() => {
    if (openDialogs++ === 0) commands.previewSetVisible(false, ++seq);
    return () => {
      if (--openDialogs === 0) commands.previewSetVisible(true, ++seq);
    };
  }, []);
}

/** Hộp thoại modal đơn giản; Esc để đóng. */
export default function Dialog(props: {
  title: string;
  children: ReactNode;
  actions: ReactNode;
  onClose: () => void;
}) {
  const { onClose } = props;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  useHidePreview();
  return (
    <div className="dialog-backdrop" onClick={onClose}>
      <div className="dialog" role="dialog" aria-modal="true" aria-label={props.title} onClick={(e) => e.stopPropagation()}>
        <h3>{props.title}</h3>
        <div>{props.children}</div>
        <div className="dialog-actions">{props.actions}</div>
      </div>
    </div>
  );
}
