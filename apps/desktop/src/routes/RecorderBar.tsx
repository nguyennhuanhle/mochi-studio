import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  events,
  type DeviceKind,
  type RecorderState,
  type RecorderWarning,
  type RecordingStats,
} from "../bindings";
import { formatBytes, formatDuration, isSevere, warningMessage } from "../lib/recorder";

/** Thanh điều khiển nổi khi đang quay (R07). Cửa sổ này bị loại khỏi bản quay. */
export default function RecorderBar() {
  const { t } = useTranslation();
  const [state, setState] = useState<RecorderState>("countdown");
  const [stats, setStats] = useState<RecordingStats | null>(null);
  const [warning, setWarning] = useState<RecorderWarning | null>(null);
  const [hasMic, setHasMic] = useState(false);
  /** R07: các nguồn của phiên quay (ngoài màn hình) và nguồn nào đang mất kết nối. */
  const [sources, setSources] = useState<DeviceKind[]>([]);
  const [lost, setLost] = useState<DeviceKind[]>([]);
  // R12 (v2): bút vẽ lên màn hình (cần Windows 10 2004+ để lớp vẽ không lọt vào bản quay).
  const [canDraw, setCanDraw] = useState<boolean | null>(null);
  const [drawKey, setDrawKey] = useState("");
  // R18 (v2): bộ đệm phát lại — thông báo ngắn sau khi lưu.
  const [saveKey, setSaveKey] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    document.documentElement.classList.add("overlay-window");
    commands.recorderState().then((r) => r.status === "ok" && setState(r.data));
    commands.captureExclusionSupported().then(setCanDraw);
    commands.settingsGet().then((s) => {
      const c = s.lastRecording;
      setHasMic(!!c?.mic);
      setDrawKey(s.hotkeys.draw ?? "");
      setSaveKey(s.hotkeys.saveReplay ?? "");
      setSources([...(c?.camera ? (["camera"] as const) : []), ...(c?.systemAudio ? (["systemAudio"] as const) : [])]);
    });
    let timer: number | undefined;
    const un = events.recorderEventMsg.listen(({ payload }) => {
      if (payload.type === "stateChanged") setState(payload.state);
      if (payload.type === "stats") setStats(payload.stats);
      if (payload.type === "replaySaved") {
        setNotice(t("bar.replaySaved", { name: payload.recording.name }));
        window.setTimeout(() => setNotice(null), 6000);
      }
      if (payload.type === "warning") {
        const w = payload.warning;
        if (w.code === "deviceLost") setLost((l) => [...new Set([...l, w.kind])]);
        if (w.code === "deviceRestored") setLost((l) => l.filter((k) => k !== w.kind));
        setWarning(payload.warning);
        clearTimeout(timer);
        // R15 (v2): "đã tạm dừng vì không có thao tác" giữ nguyên tới khi người dùng chọn quay tiếp / dừng.
        if (w.code !== "idlePaused") timer = window.setTimeout(() => setWarning(null), isSevere(payload.warning) ? 12000 : 6000);
      }
      if (payload.type === "stateChanged" && payload.state !== "paused") setWarning((w) => (w?.code === "idlePaused" ? null : w));
    });
    return () => {
      un.then((f) => f());
      clearTimeout(timer);
    };
  }, []);

  const busy = state === "finalizing" || state === "preparing" || saving;
  const paused = state === "paused";
  const buffer = (stats?.bufferLimitSecs ?? 0) > 0;

  async function saveReplay() {
    setSaving(true);
    await commands.recorderSaveReplay();
    setSaving(false);
  }

  if (buffer) {
    // R18 (v2): luôn hiện khi bộ đệm chạy (luật KHÔNG THỂ: không đệm ẩn). Tắt = xóa dữ liệu đệm.
    return (
      <div className="recorder-bar buffering" data-tauri-drag-region>
        <span className={paused ? "rec-dot paused" : "rec-dot buffer"} data-tauri-drag-region />
        <span className="rec-time" data-tauri-drag-region>
          {state === "finalizing"
            ? t("bar.replaySaving")
            : t("bar.buffering", {
                held: formatDuration((stats?.bufferHeldSecs ?? 0) * 1000),
                limit: formatDuration((stats?.bufferLimitSecs ?? 0) * 1000),
              })}
        </span>
        <span className="rec-size muted" data-tauri-drag-region>
          {paused ? t("bar.paused") : ""}
        </span>
        <div className="rec-actions">
          {hasMic && (
            <button
              className={stats?.micMuted ? "icon-btn off" : "icon-btn"}
              title={stats?.micMuted ? t("bar.unmute") : t("bar.mute")}
              aria-label={stats?.micMuted ? t("bar.unmute") : t("bar.mute")}
              disabled={busy}
              onClick={() => commands.recorderSetMicMuted(!stats?.micMuted)}
            >
              {stats?.micMuted ? "🔇" : "🎙"}
            </button>
          )}
          {paused && (
            <button className="icon-btn" title={t("bar.resume")} aria-label={t("bar.resume")} disabled={busy} onClick={() => commands.recorderResume()}>
              ▶
            </button>
          )}
          <button className="primary" title={t("bar.replaySaveHint", { key: saveKey })} disabled={busy} onClick={saveReplay}>
            💾 {t("bar.replaySave")}
          </button>
          <button className="icon-btn" title={t("bar.bufferOff")} aria-label={t("bar.bufferOff")} disabled={busy} onClick={() => commands.recorderCancel()}>
            ✕
          </button>
        </div>
        {(notice || warning) && (
          <div className={!notice && warning && isSevere(warning) ? "bar-warning severe" : "bar-warning"} role="status">
            {notice ?? (warning ? warningMessage(t, warning) : "")}
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="recorder-bar" data-tauri-drag-region>
      <span className={paused ? "rec-dot paused" : "rec-dot"} data-tauri-drag-region />
      <span className="rec-time" data-tauri-drag-region>
        {state === "finalizing" ? t("bar.finalizing") : formatDuration(stats?.elapsedMs ?? 0)}
      </span>
      <span className="rec-size muted" data-tauri-drag-region>
        {paused ? t("bar.paused") : stats ? formatBytes(stats.bytes) : ""}
      </span>
      <div className="rec-sources">
        {sources.map((k) => (
          <span
            key={k}
            className={lost.includes(k) ? "src-chip lost" : "src-chip"}
            title={t(lost.includes(k) ? "bar.sourceLost" : "bar.sourceOk", { name: t(`device.${k}`) })}
            aria-label={t(lost.includes(k) ? "bar.sourceLost" : "bar.sourceOk", { name: t(`device.${k}`) })}
          >
            {k === "camera" ? "📷" : "🔊"}
          </span>
        ))}
        {hasMic && lost.includes("microphone") && (
          <span className="src-chip lost" title={t("bar.sourceLost", { name: t("device.microphone") })}>
            🎙
          </span>
        )}
      </div>
      <div className="rec-actions">
        {hasMic && (
          <button
            className={stats?.micMuted ? "icon-btn off" : "icon-btn"}
            title={stats?.micMuted ? t("bar.unmute") : t("bar.mute")}
            aria-label={stats?.micMuted ? t("bar.unmute") : t("bar.mute")}
            disabled={busy}
            onClick={() => commands.recorderSetMicMuted(!stats?.micMuted)}
          >
            {stats?.micMuted ? "🔇" : "🎙"}
          </button>
        )}
        {/* Máy không loại được cửa sổ khỏi bản quay (Windows < 10 2004) → khóa kèm lý do. */}
        {canDraw !== null && (
          <button
            className="icon-btn"
            title={canDraw ? t("bar.draw", { key: drawKey }) : t("tp.unsupported")}
            aria-label={t("bar.draw", { key: drawKey })}
            disabled={!canDraw || busy || state !== "recording"}
            onClick={() => commands.drawToggle()}
          >
            ✏
          </button>
        )}
        <button
          className="icon-btn"
          title={paused ? t("bar.resume") : t("bar.pause")}
          aria-label={paused ? t("bar.resume") : t("bar.pause")}
          disabled={busy || state === "countdown"}
          onClick={() => (paused ? commands.recorderResume() : commands.recorderPause())}
        >
          {paused ? "▶" : "❚❚"}
        </button>
        <button
          className="icon-btn stop"
          title={t("bar.stop")}
          aria-label={t("bar.stop")}
          disabled={busy}
          onClick={() => commands.recorderStop()}
        >
          ■
        </button>
        <button
          className="icon-btn"
          title={t("bar.cancel")}
          aria-label={t("bar.cancel")}
          disabled={busy}
          onClick={() => commands.recorderCancel()}
        >
          ✕
        </button>
      </div>
      {warning && (
        <div className={isSevere(warning) ? "bar-warning severe" : "bar-warning"} role="status">
          {warningMessage(t, warning)}
        </div>
      )}
    </div>
  );
}
