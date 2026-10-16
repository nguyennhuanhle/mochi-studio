import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router";
import {
  commands,
  events,
  type CaptureTarget,
  type DeviceList,
  type DisplayInfo,
  type CursorHighlight,
  type HotkeyConflict,
  type KeystrokeMode,
  type RecorderError,
  type RecordingConfig,
  type RecordingPreset,
  type RecordingQuality,
  type Settings,
  type WindowInfo,
  type ScheduledRecording,
} from "../bindings";
import { recorderErrorText } from "../lib/recorder";
import { formatTimecode } from "../lib/editor";
import { useCameraPreview, useMicLevel, useSystemAudioLevel } from "../lib/media";
import Dialog from "../components/Dialog";
import HotkeysDialog from "../components/HotkeysDialog";
import GpuWarning from "../components/GpuWarning";
import PresetBar from "../components/PresetBar";
import HighlightControls, { DEFAULT_HIGHLIGHT } from "../components/HighlightControls";

type AreaField = "x" | "y" | "width" | "height";

type Tab = "display" | "window" | "area";

/** Màn thiết lập quay: R01 (vùng quay), R02 (nguồn), R04 (đếm ngược, phím tắt), R06 (chất lượng). */
/** So hai cấu hình không phụ thuộc thứ tự khóa (cấu hình đọc lại từ settings có thứ tự khác). */
function sameConfig(a: unknown, b: unknown): boolean {
  const norm = (v: unknown): unknown =>
    v && typeof v === "object" && !Array.isArray(v)
      ? Object.fromEntries(Object.keys(v as object).sort().filter((k) => (v as Record<string, unknown>)[k] != null).map((k) => [k, norm((v as Record<string, unknown>)[k])]))
      : v;
  return JSON.stringify(norm(a)) === JSON.stringify(norm(b));
}

export default function Record() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<Settings | null>(null);
  // R16 (v2): mở từ editor bằng "Quay bổ sung" → bản quay chèn vào project đang mở tại `insertAt`.
  const insert = (useLocation().state as { insertAt?: number; projectName?: string } | null) ?? null;
  const insertAt = insert?.insertAt ?? null;
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [devices, setDevices] = useState<DeviceList>({ mics: [], cameras: [] });
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  // R01: ảnh xem trước cửa sổ đang chọn (để biết sắp quay cửa sổ nào).
  const [winThumb, setWinThumb] = useState<{ id: string; src: string | null } | null>(null);

  const [tab, setTab] = useState<Tab>("display");
  const [target, setTarget] = useState<CaptureTarget | null>(null);
  const [areaDisplay, setAreaDisplay] = useState<string>("");
  const [mic, setMic] = useState<string | null>(null);
  const [camera, setCamera] = useState<string | null>(null);
  const [systemAudio, setSystemAudio] = useState(true);
  const [fps, setFps] = useState(60);
  const [quality, setQuality] = useState<RecordingQuality>("high");
  const [countdown, setCountdown] = useState(3);
  const [keystrokes, setKeystrokes] = useState<KeystrokeMode>("off");
  /** R13: highlight con trỏ (chỉ có trong preview / video xuất, không vẽ lên màn hình lúc quay). */
  const [highlight, setHighlight] = useState<CursorHighlight>(DEFAULT_HIGHLIGHT);
  /** R08: thêm nền & khung cho clip mới (tắt = xuất trọn khung hình đã quay). */
  const [frame, setFrame] = useState(true);
  /** R10 (v1): quay cửa sổ → chỉ thu tiếng của app đó. */
  const [appAudioOnly, setAppAudioOnly] = useState(false);
  const [appAudioOk, setAppAudioOk] = useState(true);
  // R15 (v2): tự dừng sau N phút, tự tạm dừng khi không có thao tác, hẹn giờ bắt đầu.
  const [autoStop, setAutoStop] = useState(0);
  const [idlePause, setIdlePause] = useState(0);
  const [bufferSecs, setBufferSecs] = useState(60);
  const [schedule, setSchedule] = useState<ScheduledRecording | null>(null);
  // R14 (v2): teleprompter cần loại cửa sổ khỏi bản quay (Windows 10 2004+).
  const [excludeOk, setExcludeOk] = useState(true);
  // R17 (v2): ghi bước cho lần quay sắp tới; rời trang = tắt (không "nhớ" cho lần sau).
  const [stepsOn, setStepsOn] = useState(false);
  useEffect(() => {
    commands.stepsArm(stepsOn);
  }, [stepsOn]);
  useEffect(() => () => void commands.stepsArm(false), []);
  const [tpError, setTpError] = useState<string | null>(null);
  useEffect(() => {
    commands.captureExclusionSupported().then(setExcludeOk);
  }, []);
  const [scheduleAt, setScheduleAt] = useState("");
  const [scheduleError, setScheduleError] = useState<string | null>(null);
  useEffect(() => {
    commands.scheduleGet().then(setSchedule);
  }, []);
  useEffect(() => {
    commands.appAudioSupported().then(setAppAudioOk);
  }, []);
  const [confirmAllKeys, setConfirmAllKeys] = useState(false);

  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<RecorderError | null>(null);
  const [conflicts, setConflicts] = useState<HotkeyConflict[]>([]);
  const [editHotkeys, setEditHotkeys] = useState(false);

  const cameraName = devices.cameras.find((c) => c.id === camera)?.name ?? null;
  const cam = useCameraPreview(cameraName);
  const micLevel = useMicLevel(mic);
  const sysLevel = useSystemAudioLevel(systemAudio && !starting);

  // R01: nhập tay vùng quay theo pixel thật; lưu theo đơn vị logic (như khung chọn vùng).
  const areaDisp = displays.find((d) => d.id === areaDisplay);
  const scale = areaDisp && areaDisp.logicalWidth > 0 ? areaDisp.physicalWidth / areaDisp.logicalWidth : 1;
  const area =
    target?.kind === "area" && target.displayId === areaDisplay
      ? target
      : areaDisp
        ? {
            kind: "area" as const,
            displayId: areaDisplay,
            x: 0,
            y: 0,
            width: Math.min(1280 / scale, areaDisp.logicalWidth),
            height: Math.min(720 / scale, areaDisp.logicalHeight),
          }
        : null;
  function setAreaField(field: AreaField, physical: number) {
    if (!area || !areaDisp || !Number.isFinite(physical)) return;
    const W = areaDisp.logicalWidth;
    const H = areaDisp.logicalHeight;
    const next = { ...area, [field]: physical / scale };
    next.width = Math.min(Math.max(next.width, 16), W);
    next.height = Math.min(Math.max(next.height, 16), H);
    next.x = Math.min(Math.max(next.x, 0), W - next.width);
    next.y = Math.min(Math.max(next.y, 0), H - next.height);
    setTarget(next);
  }

  // Nạp dữ liệu + khôi phục cấu hình lần trước.
  useEffect(() => {
    (async () => {
      const [s, ds, ws, dv, hk] = await Promise.all([
        commands.settingsGet(),
        commands.recorderListDisplays(),
        commands.recorderListWindows(),
        commands.recorderListDevices(),
        commands.hotkeysApply(),
      ]);
      setSettings(s);
      setDisplays(ds);
      setWindows(ws);
      setDevices(dv);
      setConflicts(hk);
      setAreaDisplay(ds[0]?.id ?? "");
      const last = s.lastRecording;
      if (last) {
        applyConfig(last, dv);
      } else if (ds[0]) {
        setTarget({ kind: "display", id: ds[0].id });
        setCountdown(s.countdownSecs);
      }
      for (const d of ds) {
        commands.recorderThumbnail({ kind: "display", id: d.id }).then((r) => {
          if (r.status === "ok") setThumbs((prev) => ({ ...prev, [d.id]: r.data }));
        });
      }
    })();
  }, []);

  /** R11: áp một cấu hình quay (lần trước hoặc preset). Thiết bị không còn → bỏ chọn. */
  function applyConfig(c: RecordingConfig, dv: typeof devices = devices) {
    setTab(c.target.kind);
    if (c.target.kind === "area") setAreaDisplay(c.target.displayId);
    setTarget(c.target);
    setMic(c.mic && dv?.mics.includes(c.mic) ? c.mic : null);
    setCamera(c.camera && dv?.cameras.some((x) => x.id === c.camera) ? c.camera : null);
    setSystemAudio(c.systemAudio);
    setFps(c.fps);
    setQuality(c.quality);
    setCountdown(c.countdownSecs);
    setKeystrokes(c.keystrokes);
    if (c.cursorHighlight) setHighlight(c.cursorHighlight);
    setFrame(c.frame ?? true);
    setAppAudioOnly(c.appAudioOnly ?? false);
    setAutoStop(c.autoStopMinutes ?? 0);
    setIdlePause(c.idlePauseMinutes ?? 0);
  }

  /** Cấu hình đang chọn trên màn hình (dùng để bắt đầu quay và lưu preset). */
  function currentConfig(): RecordingConfig | null {
    if (!target || !settings?.outputRoot) return null;
    return {
      target,
      mic,
      camera,
      systemAudio,
      fps,
      quality,
      countdownSecs: countdown,
      keystrokes,
      outputRoot: settings.outputRoot,
      cursorHighlight: highlight,
      frame,
      appAudioOnly: tab === "window" && appAudioOnly && appAudioOk,
      autoStopMinutes: autoStop,
      idlePauseMinutes: idlePause,
    };
  }

  /** R18 (v2): bật bộ đệm phát lại với cấu hình đang chọn. */
  async function startBuffer() {
    const c = currentConfig();
    if (!c) return;
    setError(null);
    setStarting(true);
    cam.release();
    micLevel.release();
    // Ghi bước (R17) chỉ đi cùng một lần quay thường — bộ đệm chạy liên tục nên không bao giờ ghi bước.
    setStepsOn(false);
    await commands.stepsArm(false);
    const res = await commands.recorderStart({ ...c, replayBufferSecs: bufferSecs });
    setStarting(false);
    if (res.status === "error") setError(res.error);
  }

  async function setScheduled() {
    const c = currentConfig();
    const at = new Date(scheduleAt).getTime();
    if (!c || !Number.isFinite(at)) return;
    setScheduleError(null);
    const r = await commands.scheduleSet(at, c);
    if (r.status === "error") setScheduleError(t(r.error === "past" ? "record.schedulePast" : "record.scheduleFailed"));
    else setSchedule(await commands.scheduleGet());
  }

  async function savePresets(next: RecordingPreset[]) {
    const s = await commands.settingsGet();
    const saved = await commands.settingsSet({ ...s, recordingPresets: next });
    setSettings(saved.status === "ok" ? saved.data : { ...s, recordingPresets: next });
  }

  useEffect(() => {
    const un = events.regionSelected.listen((e) => {
      if (e.payload) setTarget(e.payload);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (target?.kind !== "window") return setWinThumb(null);
    const id = target.id;
    setWinThumb({ id, src: null });
    commands.recorderThumbnail(target).then((r) => setWinThumb((cur) => (cur?.id === id ? { id, src: r.status === "ok" ? r.data : null } : cur)));
  }, [target]);

  async function refreshWindows() {
    setWindows(await commands.recorderListWindows());
  }

  const targetValid = useMemo(() => {
    if (!target) return false;
    if (tab === "display") return target.kind === "display";
    if (tab === "window") return target.kind === "window" && windows.some((w) => w.id === target.id);
    return target.kind === "area";
  }, [target, tab, windows]);

  async function start() {
    if (!target || !settings?.outputRoot) return;
    setError(null);
    setStarting(true);
    // Nhả webcam/mic của phần xem trước để pipeline quay mở được thiết bị.
    cam.release();
    micLevel.release();
    const res = insertAt !== null ? await commands.recorderStartInsert(currentConfig()!, insertAt) : await commands.recorderStart(currentConfig()!);
    setStarting(false);
    if (res.status === "error") setError(res.error);
  }

  function chooseKeystrokes(mode: KeystrokeMode) {
    if (mode === "all") setConfirmAllKeys(true);
    else setKeystrokes(mode);
  }

  const hk = settings?.hotkeys;
  const moreSummary = [
    keystrokes !== "off" && t("record.keystrokes"),
    autoStop > 0 && t("record.autoStop") + " " + t("record.minutes", { n: autoStop }),
    idlePause > 0 && t("record.idlePause") + " " + t("record.minutes", { n: idlePause }),
    schedule && t("record.schedule"),
    frame && t("record.frameTitle"),
    highlight.enabled && t("highlight.title"),
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="page record-page">
      <header className="row">
        <Link to={insertAt !== null ? "/editor" : "/"} className="icon-link" aria-label={t("common.back")}>
          ←
        </Link>
        <h2 style={{ margin: 0 }}>{insertAt !== null ? t("record.insertTitle") : t("record.title")}</h2>
        <span style={{ flex: 1 }} />
        {/* R11: preset cấu hình quay có tên (chưa chọn vùng quay → không lưu được). */}
        <PresetBar
          names={(settings?.recordingPresets ?? []).map((p) => p.name)}
          onApply={(name) => {
            const p = settings?.recordingPresets.find((x) => x.name === name);
            if (p) applyConfig(p.config);
          }}
          onSave={(name) => {
            const config = currentConfig();
            if (config) savePresets([...(settings?.recordingPresets ?? []).filter((p) => p.name !== name), { name, config }]);
          }}
          onDelete={(name) => savePresets((settings?.recordingPresets ?? []).filter((p) => p.name !== name))}
          isCurrent={(name) => {
            const p = settings?.recordingPresets.find((x) => x.name === name);
            const c = currentConfig();
            return !!p && !!c && sameConfig(p.config, c);
          }}
          cannotSave={currentConfig() ? undefined : t("preset.needTarget")}
        />
      </header>
      {insertAt !== null && (
        <div className="info-box small">{t("record.insertBanner", { name: insert?.projectName ?? "", at: formatTimecode(insertAt) })}</div>
      )}

      {/* GPU / driver dưới mức tối thiểu: báo cả ở màn thiết lập quay (vẫn cho quay). */}
      <GpuWarning />
      <div className="record-grid">
        <section className="panel">
          <h3>{t("record.what")}</h3>
          <div className="tabs" role="tablist">
            {(["display", "window", "area"] as Tab[]).map((k) => (
              <button
                key={k}
                role="tab"
                aria-selected={tab === k}
                className={tab === k ? "tab active" : "tab"}
                onClick={() => {
                  setTab(k);
                  if (k === "display" && displays[0]) setTarget({ kind: "display", id: displays[0].id });
                  if (k === "window") {
                    refreshWindows();
                    setTarget(null);
                  }
                  // Vùng mặc định (1280×720 ở góc trên trái) dùng được ngay — khớp với số trong ô X / Y / Rộng / Cao.
                  if (k === "area") setTarget(area);
                }}
              >
                {t(`record.tab${k[0].toUpperCase()}${k.slice(1)}`)}
              </button>
            ))}
          </div>

          {tab === "display" && (
            <div className="display-grid">
              {displays.map((d) => {
                const selected = target?.kind === "display" && target.id === d.id;
                return (
                  <button
                    key={d.id}
                    className={selected ? "display-card selected" : "display-card"}
                    onClick={() => setTarget({ kind: "display", id: d.id })}
                  >
                    <div className="thumb">{thumbs[d.id] && <img src={thumbs[d.id]} alt="" />}</div>
                    <div className="card-label">
                      {d.name} · {d.physicalWidth}×{d.physicalHeight} · {d.refreshRate} Hz
                    </div>
                  </button>
                );
              })}
            </div>
          )}

          {tab === "window" && (
            <>
              {winThumb && (
                <div className="window-preview">
                  <div className="thumb">{winThumb.src ? <img src={winThumb.src} alt="" /> : <span className="muted small">…</span>}</div>
                  <span className="muted small">{windows.find((w) => w.id === winThumb.id)?.title}</span>
                </div>
              )}
              <div className="row" style={{ justifyContent: "flex-end" }}>
                <button onClick={refreshWindows}>{t("record.refresh")}</button>
              </div>
              <ul className="window-list">
                {windows.length === 0 && <li className="muted">{t("record.noWindows")}</li>}
                {windows.map((w) => {
                  const selected = target?.kind === "window" && target.id === w.id;
                  return (
                    <li key={w.id}>
                      <button
                        className={selected ? "window-item selected" : "window-item"}
                        onClick={() => setTarget({ kind: "window", id: w.id })}
                      >
                        {w.icon ? <img src={w.icon} alt="" width={20} height={20} /> : <span className="icon-ph" />}
                        <span className="window-title">{w.title}</span>
                        <span className="muted">{w.app}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}

          {tab === "area" && (
            <div className="stack">
              <label className="row">
                <span>{t("record.areaOn")}</span>
                <select value={areaDisplay} onChange={(e) => setAreaDisplay(e.target.value)}>
                  {displays.map((d) => (
                    <option key={d.id} value={d.id}>
                      {d.name} · {d.physicalWidth}×{d.physicalHeight}
                    </option>
                  ))}
                </select>
              </label>
              <button onClick={() => commands.regionPickerOpen(areaDisplay)}>{t("record.pickArea")}</button>
              {area && areaDisp && (
                <div className="area-inputs">
                  {(["x", "y", "width", "height"] as AreaField[]).map((f) => {
                    const value = Math.round(area[f] * scale);
                    return (
                      <label key={f} className="field inline">
                        <span>{t(`record.area_${f}`)}</span>
                        <input
                          key={`${f}-${value}`}
                          type="number"
                          defaultValue={value}
                          min={f === "x" || f === "y" ? 0 : 16}
                          onBlur={(e) => setAreaField(f, Number(e.target.value))}
                          onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
                        />
                      </label>
                    );
                  })}
                  <span className="muted small">
                    {t("record.areaUnits", { w: areaDisp.physicalWidth, h: areaDisp.physicalHeight })}
                  </span>
                </div>
              )}
              <p className="muted">
                {target?.kind === "area"
                  ? t("record.areaSelected", {
                      w: Math.round(target.width * scale),
                      h: Math.round(target.height * scale),
                      x: Math.round(target.x * scale),
                      y: Math.round(target.y * scale),
                    })
                  : t("record.areaNone")}
              </p>
            </div>
          )}
        </section>

        <section className="panel">
          <h3>{t("record.sources")}</h3>
          <label className="field">
            <span>{t("record.camera")}</span>
            <select value={camera ?? ""} onChange={(e) => setCamera(e.target.value || null)}>
              <option value="">{t("common.none")}</option>
              {devices.cameras.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          {camera && (
          <div className="cam-preview">
            {!cam.error ? (
              <video ref={cam.videoRef} autoPlay muted playsInline />
            ) : cam.error === "denied" ? (
              <span className="warn small">
                {t("record.previewDenied", { kind: t("device.camera") })}{" "}
                <button className="link-btn" onClick={() => commands.openPrivacySettings("camera")}>
                  {t("common.openSettings")}
                </button>
              </span>
            ) : (
              <span className="muted">{t(cam.error === "noFrames" ? "record.previewNoFrames" : "record.previewFailed")}</span>
            )}
          </div>
          )}

          <label className="field">
            <span>{t("record.mic")}</span>
            <select value={mic ?? ""} onChange={(e) => setMic(e.target.value || null)}>
              <option value="">{t("common.none")}</option>
              {devices.mics.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          </label>
          <div className="meter" aria-hidden>
            <div className="meter-fill" style={{ width: `${Math.round(micLevel.level * 100)}%` }} />
          </div>
          {mic && micLevel.error === "denied" && (
            <span className="warn small">
              {t("record.previewDenied", { kind: t("device.microphone") })}{" "}
              <button className="link-btn" onClick={() => commands.openPrivacySettings("microphone")}>
                {t("common.openSettings")}
              </button>
            </span>
          )}

          <label className="check">
            <input type="checkbox" checked={systemAudio} onChange={(e) => setSystemAudio(e.target.checked)} />
            <span>
              {t("record.systemAudio")}
              <small className="muted"> — {t("record.systemAudioHint")}</small>
            </span>
          </label>
          {systemAudio && tab === "window" && (
            <label className="check" style={{ marginLeft: 24 }}>
              <input
                type="checkbox"
                checked={appAudioOnly && appAudioOk}
                disabled={!appAudioOk}
                onChange={(e) => setAppAudioOnly(e.target.checked)}
              />
              <span>
                {t("record.appAudioOnly")}
                <small className="muted"> — {appAudioOk ? t("record.appAudioOnlyHint") : t("record.appAudioUnsupported")}</small>
              </span>
            </label>
          )}
          {systemAudio && (
            <>
              <div className="meter" aria-hidden>
                <div className="meter-fill" style={{ width: `${Math.round(sysLevel.level * 100)}%` }} />
              </div>
              <span className="muted small">
                {sysLevel.error
                  ? t("record.systemAudioError", { detail: sysLevel.error })
                  : sysLevel.device
                    ? t("record.systemAudioDevice", { name: sysLevel.device })
                    : "…"}
              </span>
            </>
          )}

          <h3>{t("record.quality")}</h3>
          <div className="row wrap">
            <label className="field inline">
              <span>{t("record.fps")}</span>
              <select value={fps} onChange={(e) => setFps(Number(e.target.value))}>
                <option value={30}>30</option>
                <option value={60}>60</option>
              </select>
            </label>
            <label className="field inline">
              <span>{t("record.quality")}</span>
              <select value={quality} onChange={(e) => setQuality(e.target.value as RecordingQuality)}>
                <option value="standard">{t("record.qualityStandard")}</option>
                <option value="high">{t("record.qualityHigh")}</option>
                <option value="max">{t("record.qualityMax")}</option>
              </select>
            </label>
            <label className="field inline">
              <span>{t("record.countdown")}</span>
              <select value={countdown} onChange={(e) => setCountdown(Number(e.target.value))}>
                {[0, 3, 5, 10].map((n) => (
                  <option key={n} value={n}>
                    {n === 0 ? t("record.keystrokesOff") : t("record.seconds", { n })}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <p className="muted small">{t("record.qualityHint")}</p>

          {/* Tùy chọn ít dùng gom lại để màn thiết lập không dài quá (nút Bắt đầu quay luôn thấy). */}
          <details className="more-opts" id="record-more">
            <summary>
              <strong>{t("record.moreTitle")}</strong>
              <span className="muted small">{moreSummary}</span>
            </summary>
          <label className="field">
            <span>{t("record.keystrokes")}</span>
            <select value={keystrokes} onChange={(e) => chooseKeystrokes(e.target.value as KeystrokeMode)}>
              <option value="off">{t("record.keystrokesOff")}</option>
              <option value="modifiersOnly">{t("record.keystrokesModifiers")}</option>
              <option value="all">{t("record.keystrokesAll")}</option>
            </select>
          </label>
          <p className="muted small">{t("record.keystrokesHint")}</p>

          <h3>{t("record.timingTitle")}</h3>
          <div className="row wrap">
            <label className="field inline">
              <span>{t("record.autoStop")}</span>
              <select value={autoStop} onChange={(e) => setAutoStop(Number(e.target.value))}>
                {[0, 5, 10, 15, 30, 45, 60, 90, 120].map((n) => (
                  <option key={n} value={n}>
                    {n === 0 ? t("record.keystrokesOff") : t("record.minutes", { n })}
                  </option>
                ))}
              </select>
            </label>
            <label className="field inline">
              <span>{t("record.idlePause")}</span>
              <select value={idlePause} onChange={(e) => setIdlePause(Number(e.target.value))}>
                {[0, 1, 2, 3, 5, 10].map((n) => (
                  <option key={n} value={n}>
                    {n === 0 ? t("record.keystrokesOff") : t("record.minutes", { n })}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <p className="muted small">{t("record.idlePauseHint")}</p>
          {schedule ? (
            <p className="row small">
              <span>{t("record.scheduledAt", { at: new Date(schedule.atMs).toLocaleString() })}</span>
              <button
                className="link-btn"
                onClick={async () => {
                  await commands.scheduleClear();
                  setSchedule(null);
                }}
              >
                {t("record.scheduleCancel")}
              </button>
            </p>
          ) : (
            <div className="row wrap">
              <label className="field inline">
                <span>{t("record.schedule")}</span>
                <input type="datetime-local" value={scheduleAt} onChange={(e) => setScheduleAt(e.target.value)} />
              </label>
              <button disabled={!targetValid || !scheduleAt} onClick={setScheduled}>
                {t("record.scheduleSet")}
              </button>
            </div>
          )}
          {scheduleError && <p className="warn small">{scheduleError}</p>}
          <p className="muted small">{t("record.scheduleHint")}</p>

          {insertAt === null && (
            <>
              <h3>{t("record.bufferTitle")}</h3>
              <div className="row wrap">
                <label className="field inline">
                  <span>{t("record.bufferKeep")}</span>
                  <select value={bufferSecs} onChange={(e) => setBufferSecs(Number(e.target.value))}>
                    {[30, 60, 120, 180, 300].map((n) => (
                      <option key={n} value={n}>
                        {n < 60 ? t("record.seconds", { n }) : t("record.minutes", { n: n / 60 })}
                      </option>
                    ))}
                  </select>
                </label>
                <button disabled={!targetValid || starting} onClick={startBuffer}>
                  {t("record.bufferStart")}
                </button>
              </div>
              <p className="muted small">{t("record.bufferHint", { key: hk?.saveReplay ?? "" })}</p>
            </>
          )}

          <h3>{t("record.frameTitle")}</h3>
          <label className="check">
            <input type="checkbox" checked={frame} onChange={(e) => setFrame(e.target.checked)} />
            <span>{t("record.frame")}</span>
          </label>
          <p className="muted small">{t("record.frameHint")}</p>

          <h3>{t("highlight.title")}</h3>
          <HighlightControls value={highlight} onChange={setHighlight} />
          <p className="muted small">{t("highlight.recordHint")}</p>
          </details>

          <p className="muted small">
            {t("record.saveTo")}: {settings?.outputRoot}
          </p>
        </section>
      </div>

      <footer className="record-footer">
        <div className="stack">
          {hk && (
            <span className="muted small">
              {t("record.hotkeys", { record: hk.recordPause, stop: hk.stop, cancel: hk.cancel })}{" "}
              <button className="link-btn" onClick={() => setEditHotkeys(true)}>
                {t("record.changeHotkeys")}
              </button>
            </span>
          )}
          {conflicts.length > 0 && (
            <span className="warn small">
              {t("record.hotkeyConflict", { keys: conflicts.map((c) => c.key).join(", ") })}{" "}
              <button className="link-btn" onClick={() => setEditHotkeys(true)}>
                {conflicts.some((c) => c.suggestion) ? t("record.hotkeyFix") : t("record.changeHotkeys")}
              </button>
            </span>
          )}
          {error && (
            <div className="error-box" role="alert">
              {recorderErrorText(t, error)}
              {error.code === "permissionDenied" && (
                <button onClick={() => commands.openPrivacySettings(error.kind)}>{t("common.openSettings")}</button>
              )}
            </div>
          )}
        </div>
        <div className="stack" style={{ alignItems: "flex-end" }}>
          {/* R17 (v2): ghi bước cùng lúc quay — chỉ cho lần quay này (opt-in). */}
          <label className="check small" title={t("guide.withVideoHint")}>
            <input type="checkbox" checked={stepsOn} onChange={(e) => setStepsOn(e.target.checked)} />
            <span>📋 {t("guide.withVideo")}</span>
          </label>
          <button
            disabled={!excludeOk}
            title={excludeOk ? t("tp.openHint") : t("tp.unsupported")}
            onClick={async () => {
              const r = await commands.teleprompterOpen();
              setTpError(r.status === "error" ? t("tp.unsupported") : null);
            }}
          >
            📜 {t("tp.open")}
          </button>
          {(!excludeOk || tpError) && <span className="muted small">{tpError ?? t("tp.unsupported")}</span>}
        </div>
        <button className="primary big" disabled={!targetValid || starting} onClick={start}>
          {starting ? t("record.starting") : `● ${t("record.start")}`}
        </button>
      </footer>

      {editHotkeys && settings && (
        <HotkeysDialog
          initial={settings.hotkeys}
          conflicts={conflicts}
          onClose={(saved) => {
            setEditHotkeys(false);
            if (saved) {
              setSettings({ ...settings, hotkeys: saved.hotkeys });
              setConflicts(saved.conflicts);
            }
          }}
        />
      )}

      {confirmAllKeys && (
        <Dialog
          title={t("record.keystrokesAllTitle")}
          onClose={() => setConfirmAllKeys(false)}
          actions={
            <>
              <button onClick={() => setConfirmAllKeys(false)}>{t("common.cancel")}</button>
              <button
                className="danger"
                onClick={() => {
                  setKeystrokes("all");
                  setConfirmAllKeys(false);
                }}
              >
                {t("record.keystrokesAllConfirm")}
              </button>
            </>
          }
        >
          <p>{t("record.keystrokesAllBody")}</p>
        </Dialog>
      )}
    </div>
  );
}
