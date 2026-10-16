import { useEffect, useState } from "react";
import { commands } from "../bindings";

/** Phím tắt chụp ảnh màn hình hiện tại (C01) để hiện trong gợi ý. */
export function useHotkeyLabel(): string {
  const [key, setKey] = useState("");
  useEffect(() => {
    commands.settingsGet().then((s) => setKey(s.hotkeys.screenshot ?? ""));
  }, []);
  return key;
}
