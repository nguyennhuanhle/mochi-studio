import { commands } from "../bindings";

/**
 * Bài tự kiểm Phase 7 (use case v2) trong app — chỉ bản dev (MOCHI_UI_SNAPSHOT_MODE=v2a…).
 * Dùng bản sao project tổng hợp `recordings/phase7/ui/Bg.mochi` (bản quay giả, không có màn hình thật).
 * Không bao giờ quay màn hình: lịch quay chỉ được đặt ở tương lai xa rồi hủy, lịch "đã lỡ" được ghi thẳng
 * vào cài đặt với giờ trong quá khứ.
 */
type Ctx = {
  navigate: (to: string) => void;
  outDir: string;
  snap: (label: string, name: string) => Promise<void>;
  log: string[];
  sleep: (ms: number) => Promise<unknown>;
};

const T = 705_600_000;
const byText = <E extends Element>(sel: string, rx: RegExp) => [...document.querySelectorAll<E>(sel)].find((e) => rx.test(e.textContent ?? ""));
const select = (c: string | null) =>
  (window as unknown as { __mochiSelect?: (c: string | null, z: string | null) => void }).__mochiSelect?.(c, null);
const key = (k: string, ctrl = false) => window.dispatchEvent(new KeyboardEvent("keydown", { key: k, ctrlKey: ctrl, bubbles: true }));
const setInput = (el: HTMLInputElement | HTMLTextAreaElement, v: string) => {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(el, v);
  el.dispatchEvent(new Event("input", { bubbles: true }));
};
function choose(label: RegExp, value: string, scope: ParentNode = document) {
  const l = [...scope.querySelectorAll<HTMLLabelElement>("label.field")].find((x) => label.test(x.querySelector("span")?.textContent ?? ""));
  const sel = l?.querySelector<HTMLSelectElement>("select");
  if (!sel) return false;
  sel.value = value;
  sel.dispatchEvent(new Event("change", { bubbles: true }));
  return true;
}
function openSection(title: RegExp) {
  const s = [...document.querySelectorAll<HTMLDetailsElement>("details.insp-section")].find((d) => title.test(d.querySelector("summary")?.textContent ?? ""));
  if (s) s.open = true;
  return s ?? null;
}
const checkbox = (rx: RegExp) => byText<HTMLLabelElement>("label.check", rx)?.querySelector<HTMLInputElement>("input") ?? null;

export async function runV2(mode: string, c: Ctx) {
  if (mode === "v2a") await roundA(c);
  if (mode === "v2b") await roundB(c);
  if (mode === "v2c") await roundC(c);
  if (mode === "v2d") await roundD(c);
  if (mode === "v2e") await roundE(c);
  if (mode === "v2g") await roundG(c);
  if (mode === "v2h") await roundH(c);
  if (mode === "v2i") await roundI(c);
  if (mode === "v2j") await roundJ(c);
  if (mode === "v2k") await roundK(c);
  if (mode === "v2fix") await roundFix(c);
}

/** Lượt C: teleprompter, quay bổ sung (chỉ màn thiết lập — không quay), mục "Nét vẽ" trong bảng thuộc tính. */
async function roundC({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const before = await commands.settingsGet();
  try {
    // ---- R14: teleprompter ----
    log.push(`R14 máy hỗ trợ loại cửa sổ khỏi bản quay: ${await commands.captureExclusionSupported()}`);
    await commands.teleprompterSave({ ...before.teleprompter, text: "Xin chào, đây là ghi chú thử của Mochi.\nDòng thứ hai.\nDòng thứ ba.", speed: 60, fontSize: 30 });
    const tp = await commands.teleprompterOpen();
    log.push(`R14 mở teleprompter: ${tp.status}`);
    await sleep(2500);
    await snap("teleprompter", "v2c-1-teleprompter");
    log.push(`R14 thiết lập đã lưu: ${JSON.stringify((await commands.teleprompterGet()).speed)}`);

    // ---- R16: editor → "Quay bổ sung" → màn thiết lập có banner (không bấm quay) ----
    const open = await commands.projectOpen(`${root}/phase7/ui/Bg.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    // R12: thêm hai nét vẽ giả vào clip bản quay để xem mục "Nét vẽ".
    const v0 = (await commands.projectView())!;
    const clip = v0.project.clips.find((x) => x.content.type === "recording")!;
    if (clip.content.type === "recording") {
      const pt = (x: number, y: number, t: number) => ({ x, y, t: Math.round(t * T) });
      const fx = { ...clip.content.fx!, strokes: [
        { id: "a", start: Math.round(0.5 * T), tool: "pen" as const, color: "#E2557B", width: 1, hold: Math.round(2 * T), hidden: false, points: [pt(0.3, 0.3, 0), pt(0.6, 0.35, 0.4)] },
        { id: "b", start: Math.round(1.5 * T), tool: "arrow" as const, color: "#FFD54A", width: 0.6, hold: null, hidden: false, points: [pt(0.7, 0.7, 0), pt(0.5, 0.5, 0.3)] },
      ] };
      await commands.timelineApply({ op: "setRecordingFx", clipId: clip.id, fx });
    }
    navigate("/editor");
    await sleep(6000);
    const c2 = (await commands.projectView())!.project.clips.find((x) => x.content.type === "recording")!;
    (window as unknown as { __mochiSelect?: (c: string | null, z: string | null) => void }).__mochiSelect?.(c2.id, null);
    await sleep(800);
    const sec = [...document.querySelectorAll<HTMLDetailsElement>("details.insp-section")].find((d) => /nét vẽ|drawings/i.test(d.querySelector("summary")?.textContent ?? ""));
    if (sec) {
      sec.open = true;
      sec.scrollIntoView();
    }
    log.push(`R12 mục nét vẽ: ${sec ? sec.querySelector("summary")?.textContent : "KHÔNG THẤY"}; ${sec?.querySelectorAll(".stroke-list li").length ?? 0} dòng`);
    await commands.playerSeek(Math.round(1.0 * T));
    await sleep(1500);
    await snap("main", "v2c-2-strokes");
    sec?.querySelector<HTMLInputElement>(".stroke-list li input[type=checkbox]")?.click();
    await sleep(800);
    const c3 = (await commands.projectView())!.project.clips.find((x) => x.content.type === "recording")!;
    log.push(`R12 bỏ chọn nét đầu → hidden = ${c3.content.type === "recording" ? c3.content.fx!.strokes?.[0]?.hidden : "?"}`);

    byText<HTMLButtonElement>(".editor-top button", /quay bổ sung|record into/i)?.click();
    await sleep(2500);
    log.push(`R16 màn quay bổ sung: tiêu đề "${document.querySelector(".record-page h2")?.textContent}"; banner: ${document.querySelector(".record-page .info-box")?.textContent ?? "KHÔNG CÓ"}`);
    document.querySelectorAll(".record-page .thumb img").forEach((i) => i.remove());
    await snap("main", "v2c-3-insert-setup");
    log.push(`R16 lần quay sau không nhớ "vào project": targetProject của cấu hình gần nhất = ${JSON.stringify((await commands.settingsGet()).lastRecording?.targetProject ?? null)}`);
    navigate("/editor");
    await sleep(1500);
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2c error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, teleprompter: before.teleprompter, lastRecording: before.lastRecording, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

/** Lượt B: "Tìm đoạn thừa" + transcript trên project giọng đọc tổng hợp (`mochi-cli phase7-b` tạo sẵn). */
async function roundB({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const before = await commands.settingsGet();
  try {
    const open = await commands.projectOpen(`${root}/phase7/ui/Speech.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(6000);
    const view = async () => (await commands.projectView())!;
    const dur = async () => ((await view()).duration / T).toFixed(2);
    log.push(`mở project: ${await dur()} s, ${(await view()).project.captions?.length} dòng phụ đề`);

    // ---- E17: tìm khoảng lặng + từ đệm, duyệt, áp dụng ----
    byText<HTMLButtonElement>(".editor-toolbar button", /đoạn thừa|dead air/i)?.click();
    await sleep(800);
    byText<HTMLButtonElement>(".dialog button", /^(tìm|find)$/i)?.click();
    for (let i = 0; i < 60 && !document.querySelector(".cut-list, .cut-review p.muted"); i++) await sleep(500);
    await sleep(500);
    const rows = [...document.querySelectorAll(".cut-list li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    log.push(`E17 đề xuất (${rows.length}): ${rows.join(" | ")}`);
    log.push(`E17 tổng kết: ${byText(".cut-review p.small", /cắt|cut/i)?.textContent}`);
    await snap("main", "v2b-1-cuts");
    byText<HTMLButtonElement>(".dialog-actions button", /áp dụng|apply/i)?.click();
    await sleep(1500);
    log.push(`E17 sau khi áp dụng: ${await dur()} s; phụ đề: ${JSON.stringify((await view()).project.captions?.map((c) => [+(c.start / T).toFixed(2), c.text]))}`);
    key("z", true);
    await sleep(1200);
    log.push(`E17 Ctrl+Z → ${await dur()} s`);

    // ---- E16: transcript — sửa chính tả (không cắt), chọn chữ rồi xóa (cắt) ----
    byText<HTMLButtonElement>(".editor-toolbar button", /📝/)?.click();
    await sleep(800);
    const word = (rx: RegExp) => [...document.querySelectorAll<HTMLElement>(".transcript .word")].find((w) => rx.test(w.textContent ?? ""));
    const machi = word(/^Machi/);
    machi?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    await sleep(300);
    const edit = document.querySelector<HTMLInputElement>(".transcript .word-edit");
    if (edit) {
      setInput(edit, "Mochi");
      edit.blur();
    }
    await sleep(1000);
    log.push(`E16 sửa chính tả: ${(await view()).project.captions?.[0]?.text}; độ dài vẫn ${await dur()} s`);
    word(/^press/)?.click();
    await sleep(300);
    word(/^F9/)?.dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    await sleep(300);
    log.push(`E16 chọn: ${document.querySelector(".transcript-actions .muted")?.textContent}`);
    await snap("main", "v2b-2-transcript");
    const d0 = await dur();
    byText<HTMLButtonElement>(".transcript-actions button", /xóa đoạn|delete selection/i)?.click();
    await sleep(1500);
    log.push(`E16 xóa "press F9": ${d0} s → ${await dur()} s; dòng 2: ${(await view()).project.captions?.[1]?.text}`);
    await snap("main", "v2b-3-after-cut");

    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2b error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, lastRecording: before.lastRecording, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

async function roundA({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const before = await commands.settingsGet();
  try {
    // ---- R15: lịch đã lỡ (giờ trong quá khứ, không bao giờ bắt đầu quay) → trang chủ báo ----
    await commands.settingsSet({ ...before, schedule: before.lastRecording ? { atMs: Date.now() - 120_000, config: before.lastRecording } : null });
    navigate("/");
    await sleep(3500);
    log.push(`R15 lỡ lịch: ${document.querySelector(".warn-box")?.textContent ?? "KHÔNG CÓ THÔNG BÁO"}; lịch còn lại: ${JSON.stringify((await commands.settingsGet()).schedule)}`);
    log.push(`S09 model đã tải: ${JSON.stringify((await commands.modelsList()).filter((m) => m.installed).map((m) => [m.info.id, m.bytes]))}`);
    await snap("main", "v2a-1-home-missed-models");

    // ---- R15: hẹn giờ ở tương lai xa (rồi hủy), tự dừng, tự tạm dừng ----
    navigate("/record");
    for (let i = 0; i < 40 && !document.querySelector(".preset-bar"); i++) await sleep(250);
    await sleep(3000);
    // Chọn màn hình đầu tiên làm vùng quay (chỉ để bật nút hẹn giờ — không quay).
    if (!document.querySelector(".display-card")) byText<HTMLButtonElement>(".record-page [role=tab]", /^(screen|màn hình)/i)?.click();
    await sleep(500);
    document.querySelector<HTMLButtonElement>(".display-card")?.click();
    await sleep(300);
    choose(/tự dừng sau|stop after/i, "30");
    choose(/tự tạm dừng|pause when idle/i, "2");
    const at = document.querySelector<HTMLInputElement>("input[type=datetime-local]");
    if (at) {
      const d = new Date(Date.now() + 3 * 24 * 3600_000);
      const pad = (n: number) => String(n).padStart(2, "0");
      setInput(at, `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`);
    }
    await sleep(300);
    byText<HTMLButtonElement>("button", /hẹn giờ quay|schedule recording/i)?.click();
    await sleep(800);
    const sch = await commands.scheduleGet();
    log.push(`R15 lịch: ${sch ? `${new Date(sch.atMs).toISOString()} autoStop=${sch.config.autoStopMinutes} idle=${sch.config.idlePauseMinutes}` : "KHÔNG LƯU ĐƯỢC"}`);
    // Ảnh thu nhỏ màn hình thật không được lọt vào ảnh chụp.
    document.querySelectorAll(".record-page .thumb img").forEach((i) => i.remove());
    byText<HTMLElement>(".record-page h3", /hẹn giờ|schedule/i)?.scrollIntoView();
    await snap("main", "v2a-2-record-timing");
    byText<HTMLButtonElement>("button", /hủy hẹn|cancel schedule/i)?.click();
    await sleep(500);
    log.push(`R15 hủy hẹn → ${JSON.stringify(await commands.scheduleGet())}`);

    // ---- mở bản sao project tổng hợp ----
    const open = await commands.projectOpen(`${root}/phase7/ui/Bg.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(7000);
    const view = async () => (await commands.projectView())!;
    const clip0 = (await view()).project.clips.find((x) => x.content.type === "recording")!;

    // ---- E04: giữ cao độ (ô chỉ hiện khi tốc độ ≠ 1) ----
    select(clip0.id);
    await sleep(800);
    // Đổi tốc độ qua ô trong bảng thuộc tính (đường đi thật của người dùng).
    const speed = [...document.querySelectorAll<HTMLLabelElement>(".inspector label.field")].find((l) => /tốc độ|speed/i.test(l.querySelector("span")?.textContent ?? ""))?.querySelector<HTMLInputElement>("input");
    if (speed) {
      speed.focus();
      setInput(speed, "2");
      speed.blur();
    }
    await sleep(1000);
    const keep = checkbox(/giữ cao độ|preserve pitch/i);
    log.push(`E04 ô giữ cao độ: ${keep ? `có, ${keep.checked ? "đang bật" : "đang tắt"}` : "KHÔNG THẤY"}`);
    keep?.click();
    await sleep(600);
    log.push(`E04 sau khi bỏ chọn: keepPitch = ${(await view()).project.clips.find((x) => x.id === clip0.id)?.keepPitch}`);
    keep?.click();
    await sleep(600);

    // ---- E20: con trỏ / webcam / zoom ----
    openSection(/con trỏ|cursor/i);
    openSection(/webcam/i);
    openSection(/^zoom/i);
    await sleep(300);
    checkbox(/nghiêng|tilt/i)?.click();
    await sleep(500);
    checkbox(/vị trí đầu|start position/i)?.click();
    await sleep(500);
    checkbox(/click lẻ|stray/i)?.click();
    await sleep(500);
    const fx = (await view()).project.clips.find((x) => x.id === clip0.id)!.content;
    if (fx.type === "recording")
      log.push(`E20 sau khi bấm: tilt=${fx.fx!.cursor.tilt} returnToStart=${fx.fx!.cursor.returnToStart} ignoreStray=${fx.fx!.zoom.ignoreStrayClicks} zoomScale=${fx.fx!.camera.zoomScale}`);
    log.push(`E20 thanh trượt webcam khi zoom: ${byText(".inspector label.field span", /khi đang zoom|while zoomed/i) ? "có" : "KHÔNG THẤY"}`);
    await snap("main", "v2a-3-inspector");

    // ---- E22: bảng lệnh Ctrl+K ----
    key("k", true);
    await sleep(500);
    const q = document.querySelector<HTMLInputElement>(".palette input");
    log.push(`E22 bảng lệnh: ${q ? `${document.querySelectorAll(".palette-list li").length} lệnh` : "KHÔNG MỞ"}`);
    if (q) setInput(q, "marker");
    await sleep(1000);
    log.push(`E22 tìm "marker": ${[...document.querySelectorAll(".palette-list li")].map((l) => l.textContent).join(" | ")}`);
    await snap("main", "v2a-4-palette");
    const markersBefore = (await view()).project.markers?.length ?? 0;
    q?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await sleep(800);
    log.push(`E22 Enter → marker ${markersBefore} → ${(await view()).project.markers?.length}; bảng lệnh còn mở: ${!!document.querySelector(".palette")}`);

    // ---- X09: chương cho YouTube ----
    // Thêm marker bằng phím M (đường đi thật) ở 0 s, 1,5 s, 3 s.
    for (const s of [0, 1.5, 3]) {
      await commands.playerSeek(Math.round(s * T));
      await sleep(400);
      key("m");
      await sleep(500);
    }
    byText<HTMLButtonElement>(".editor-toolbar button", /🔖/)?.click();
    await sleep(1200);
    log.push(`X09 chương: ${JSON.stringify(document.querySelector<HTMLTextAreaElement>(".chapters-box textarea")?.value)}; cảnh báo: ${document.querySelector(".chapters-box ul")?.textContent ?? "không"}`);
    await snap("main", "v2a-5-chapters");
    key("Escape");
    document.querySelector<HTMLButtonElement>(".dialog-actions button")?.click();
    await sleep(400);

    // ---- X10 + X09: hộp thoại xuất ----
    key("e", true);
    await sleep(1500);
    const fmt = byText<HTMLElement>(".dialog span", /định dạng|format/i)?.nextElementSibling as HTMLSelectElement | null;
    log.push(`X10 các định dạng: ${fmt ? [...fmt.options].map((o) => o.value).join(",") : "?"}`);
    log.push(`X09 ô ghi chương (MP4): ${checkbox(/ghi chương|write chapters/i) ? "có" : "KHÔNG THẤY"}`);
    if (fmt) {
      fmt.value = "webp";
      fmt.dispatchEvent(new Event("change", { bubbles: true }));
    }
    await sleep(1500);
    log.push(`X10 WebP: ${document.querySelector(".export-est")?.textContent}; đường dẫn: ${document.querySelector<HTMLInputElement>(".export-path input")?.value}`);
    await snap("main", "v2a-6-export-webp");
    document.querySelector<HTMLButtonElement>(".dialog-actions button")?.click();
    await sleep(400);

    // ---- X11: copy khung hình (ảnh) vào clipboard qua nút 📋 ----
    await commands.playerSeek(Math.round(1 * T));
    await sleep(800);
    byText<HTMLButtonElement>(".transport button", /📋/)?.click();
    await sleep(1500);
    log.push(`X11 copy khung hình: "${document.querySelector(".toast")?.textContent ?? "(không thấy thông báo)"}"`);

    await commands.projectClose(true);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2a error: ${String(e)}`);
  }
  // Trả lại cài đặt của người dùng.
  const s = await commands.settingsGet();
  await commands.settingsSet({
    ...s,
    schedule: before.schedule,
    missedSchedule: before.missedSchedule,
    lastRecording: before.lastRecording,
    recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)),
  });
}

/**
 * Lượt D: làm sạch giọng (mạnh), nền gradient động, hộp thoại "Thương hiệu cho video" (logo, nhạc nền
 * thư viện, intro mẫu + Ctrl+Z), nút "Lặp cho vừa video". Logo chọn qua MOCHI_TEST_DIALOG_PICK.
 */
async function roundD({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const before = await commands.settingsGet();
  try {
    const open = await commands.projectOpen(`${root}/phase7/ui/Bg.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(6000);
    const view = async () => (await commands.projectView())!;
    const recClip = async () => (await view()).project.clips.find((x) => x.content.type === "recording")!;
    const rec = await recClip();
    select(rec.id);
    await sleep(800);

    // ---- A7: khử ồn → mức "làm sạch giọng (mạnh)" ----
    const afx = openSection(/âm thanh nâng cao|advanced audio/i);
    checkbox(/khử ồn|noise reduction/i)?.click();
    await sleep(800);
    log.push(`A7 chọn mức mạnh: ${choose(/mức khử ồn|noise reduction level/i, "strong")}`);
    await sleep(800);
    log.push(`A7 audioFx = ${JSON.stringify((await recClip()).audioFx)}`);
    afx?.scrollIntoView();
    await snap("main", "v2d-1-denoise");

    // ---- E21: nền gradient động ----
    const bg = openSection(/nền & khung|background & frame/i);
    log.push(`E21 kiểu nền → gradient động: ${choose(/kiểu nền|background type/i, "animated")}`);
    await sleep(800);
    log.push(`E21 chọn mẫu "Sherbet": ${choose(/^(mẫu|preset)$/i, "2")}`);
    await sleep(800);
    const b1 = (await recClip()).content;
    log.push(`E21 nền = ${b1.type === "recording" ? JSON.stringify({ kind: b1.fx!.background.kind, preset: b1.fx!.background.animatedPreset, brand: b1.fx!.background.animatedBrand }) : "?"}`);
    bg?.scrollIntoView();
    await commands.playerSeek(Math.round(0.5 * T));
    await sleep(1500);
    await snap("main", "v2d-2-animated-bg");

    // ---- E21: hộp thoại thương hiệu: logo, nhạc nền, intro ----
    byText<HTMLButtonElement>(".editor-toolbar button", /thương hiệu|branding/i)?.click();
    await sleep(1200);
    const musicRows = [...document.querySelectorAll(".music-list li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    log.push(`E21 thư viện nhạc (${musicRows.length}): ${musicRows.join(" | ")}`);
    byText<HTMLButtonElement>(".brandkit button", /^(chọn ảnh…|choose image…)$/i)?.click();
    await sleep(2500);
    const v1 = await view();
    log.push(`E21 logo: ${JSON.stringify(v1.project.watermark)}; media logo: ${v1.project.media.find((m) => m.id === v1.project.watermark?.mediaId)?.name}`);
    log.push(`E21 đổi góc → dưới trái: ${choose(/^(góc|corner)$/i, "bottomLeft", document.querySelector(".brandkit") ?? document)}`);
    await sleep(800);
    log.push(`E21 góc sau khi đổi: ${(await view()).project.watermark?.corner}`);
    const tracks0 = (await view()).project.tracks.length;
    document.querySelector<HTMLButtonElement>(".music-list li button")?.click();
    await sleep(3000);
    const v2 = await view();
    const mt = v2.project.tracks.find((t) => t.kind === "audio" && /nhạc nền|music/i.test(t.name));
    const mclips = v2.project.clips.filter((c) => c.trackId === mt?.id);
    log.push(
      `E21 thêm nhạc: track ${tracks0} → ${v2.project.tracks.length}; "${mt?.name}" duck=${mt?.duck} ${mt?.volumeDb} dB; clip ${mclips.map((c) => `${(c.start / T).toFixed(2)}–${((c.start + (c.sourceOut - c.sourceIn) / c.speed) / T).toFixed(2)} mờ ${(c.fadeOut / T).toFixed(1)}`).join(", ")}; video ${(v2.duration / T).toFixed(2)} s`,
    );
    await snap("main", "v2d-3-brandkit");
    const d0 = (await view()).duration;
    const titleInput = [...document.querySelectorAll<HTMLLabelElement>(".brandkit label.field")].find((l) => /tiêu đề|^title/i.test(l.querySelector("span")?.textContent ?? ""))?.querySelector("input");
    if (titleInput) setInput(titleInput, "Mochi Studio — hướng dẫn");
    await sleep(300);
    byText<HTMLButtonElement>(".brandkit button", /chèn intro|insert intro/i)?.click();
    await sleep(1500);
    const v3 = await view();
    log.push(`E21 chèn intro: ${(d0 / T).toFixed(2)} → ${(v3.duration / T).toFixed(2)} s; chữ mới: ${v3.project.clips.filter((c) => c.content.type === "text" && c.start < 4 * T).map((c) => (c.content.type === "text" ? c.content.text : "")).join(" / ")}`);
    byText<HTMLButtonElement>(".dialog-actions button", /^(đóng|close)$/i)?.click();
    await sleep(800);
    await commands.playerSeek(Math.round(2.0 * T));
    await sleep(1500);
    await snap("main", "v2d-4-intro");
    key("z", true);
    await sleep(1200);
    log.push(`E21 Ctrl+Z một lần → ${((await view()).duration / T).toFixed(2)} s, ${(await view()).project.clips.length} clip`);

    // ---- "Lặp cho vừa video" trên clip nhạc ----
    const music = (await view()).project.clips.find((c) => c.trackId === mt?.id);
    if (music) select(music.id);
    await sleep(800);
    const loopBtn = byText<HTMLButtonElement>(".inspector button", /lặp cho vừa video|loop to fit video/i);
    log.push(`nút "Lặp cho vừa video": ${loopBtn ? "có" : "KHÔNG THẤY"}`);
    loopBtn?.click();
    await sleep(1000);
    await snap("main", "v2d-5-loop");
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2d error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)), brand: before.brand });
}

/**
 * Lượt E: "Tìm thông tin nhạy cảm" trên project chữ tổng hợp (`mochi-cli phase7-e` tạo sẵn; model OCR ở
 * MOCHI_TEST_MODELS_DIR) → duyệt → che → vùng che có keyframe → Ctrl+Z.
 */
async function roundE({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  try {
    const open = await commands.projectOpen(`${root}/phase7/ui/Redact.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(6000);
    const view = async () => (await commands.projectView())!;
    const n0 = (await view()).project.clips.length;
    byText<HTMLButtonElement>(".editor-toolbar button", /che thông tin|redact/i)?.click();
    await sleep(1200);
    log.push(`E19 model: ${JSON.stringify(await commands.redactModel())}; nút tải hiện: ${!!byText(".redact button", /tải model|download model/i)}`);
    await snap("main", "v2e-0-open");
    const ta = document.querySelector<HTMLTextAreaElement>(".redact textarea");
    if (ta) setInput(ta, "bánh mì");
    await sleep(300);
    byText<HTMLButtonElement>(".redact button", /^(tìm|find)$/i)?.click();
    for (let i = 0; i < 240 && !document.querySelector(".redact .cut-list, .redact p.muted:not(.small)"); i++) await sleep(500);
    await sleep(500);
    const rows = [...document.querySelectorAll(".redact .cut-list li")].map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    log.push(`E19 đề xuất (${rows.length}): ${rows.join(" | ")}`);
    await snap("main", "v2e-1-review");
    byText<HTMLButtonElement>(".dialog-actions button", /^(che|redact) \d/i)?.click();
    await sleep(1500);
    const v = await view();
    const blurs = v.project.clips.filter((c) => c.content.type === "blur");
    log.push(`E19 áp dụng: ${n0} → ${v.project.clips.length} clip; vùng làm mờ ${blurs.length}, có keyframe: ${blurs.filter((b) => (b.keyframes?.length ?? 0) > 1).map((b) => b.keyframes!.length).join(", ")}`);
    await commands.playerSeek(Math.round(3 * T));
    await sleep(1500);
    const moving = blurs.find((b) => (b.keyframes?.length ?? 0) > 1);
    if (moving) select(moving.id);
    await sleep(800);
    openSection(/chuyển động|motion/i)?.scrollIntoView();
    await snap("main", "v2e-2-applied");
    key("z", true);
    await sleep(1200);
    log.push(`E19 Ctrl+Z → ${(await view()).project.clips.length} clip`);
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2e error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

/** Lượt G: dải kiểu + webcam thông minh trên bản quay tổng hợp (`mochi-cli phase7-g` tạo sẵn). */
async function roundG({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  try {
    const open = await commands.projectOpen(`${root}/phase7/ui/Style.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(6000);
    const view = async () => (await commands.projectView())!;
    const rec = async () => (await view()).project.clips.find((x) => x.content.type === "recording")!;
    select((await rec()).id);
    await sleep(800);
    await commands.playerSeek(Math.round(2 * T));
    await sleep(500);
    const styleSec = openSection(/dải kiểu|style track/i);
    byText<HTMLButtonElement>(".inspector button", /khối kiểu tại đầu phát|style block at playhead/i)?.click();
    await sleep(1200);
    const c1 = await rec();
    const st = c1.content.type === "recording" ? c1.content.fx!.styles ?? [] : [];
    log.push(`E27 thêm khối: ${st.length} khối ${st.map((s) => `${(s.start / T).toFixed(1)}–${(s.end / T).toFixed(1)} ${s.background.kind}`).join(", ")}; làn Kiểu: ${document.querySelectorAll(".tl-style").length} khối`);
    log.push(`E27 đổi kiểu nền → màu: ${choose(/kiểu nền|background type/i, "color", styleSec ?? document)}`);
    await sleep(1000);
    const c2 = await rec();
    log.push(`E27 sau khi đổi: ${c2.content.type === "recording" ? c2.content.fx!.styles?.[0]?.background.kind : "?"}`);
    await commands.playerSeek(Math.round(3.5 * T));
    await sleep(1500);
    styleSec?.scrollIntoView();
    await snap("main", "v2g-1-style");

    const smart = openSection(/webcam thông minh|smart webcam/i);
    byText<HTMLButtonElement>(".inspector button", /^(phân tích|phân tích lại|analyse|analyse again)$/i)?.click();
    await sleep(500);
    // Chờ phân tích xong: nút hết bận + không còn dòng tiến độ.
    for (let i = 0; i < 240; i++) {
      await sleep(500);
      const btn = byText<HTMLButtonElement>(".inspector button", /^(phân tích|phân tích lại|analyse|analyse again)$/i);
      if (btn && !btn.disabled && !byText(".inspector span", /đang phân tích|analysing/i)) break;
    }
    await sleep(1000);
    const on = (rx: RegExp) => {
      const c = checkbox(rx);
      if (c && !c.checked) c.click();
    };
    on(/đóng khung theo mặt|frame my face/i);
    await sleep(800);
    on(/né con trỏ|avoid the cursor/i);
    await sleep(800);
    const c3 = await rec();
    const sm = c3.content.type === "recording" ? c3.content.fx!.camera.smart : undefined;
    log.push(`E24 phân tích: analyzed=${sm?.analyzed}, khung mặt ${sm?.framing.length} điểm, nói ${sm?.speech.length}, né ${sm?.avoid.length}; bật: frameFace=${sm?.frameFace}, avoidCursor=${sm?.avoidCursor}; báo không thấy mặt: ${!!byText(".inspector p", /không thấy khuôn mặt|no face found/i)}`);
    smart?.scrollIntoView();
    await snap("main", "v2g-2-smart");
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2g error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

/**
 * Lượt H: chụp ảnh (ảnh "màn hình" tổng hợp qua MOCHI_TEST_SNIP_IMAGE — không chụp màn hình thật) →
 * chọn vùng → trình chú thích (mũi tên, số bước, khảm) → lưu → mở lại (chú thích sửa được).
 */
async function roundH({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const before = await commands.settingsGet();
  // Ảnh chụp thử lưu vào recordings/, không vào thư mục thật của người dùng.
  await commands.settingsSet({ ...before, outputRoot: `${root}/phase7/h/out` });
  try {
    const o = await commands.snipOpen();
    log.push(`C01 mở màn chọn: ${o.status}`);
    await sleep(2500);
    await snap("snip", "v2h-1-snip");
    const fin = await commands.snipFinish({ x: 300, y: 160, w: 1200, h: 700 }, false);
    log.push(`C01 chụp vùng 1200×700: ${fin.status}`);
    await sleep(2500);
    const path = new URLSearchParams(location.hash.split("?")[1] ?? "").get("path") ?? "";
    log.push(`C01 → trình chú thích: ${location.hash.startsWith("#/annotate")}; file: ${path.split(/[\/]/).pop()}`);
    const canvas = document.querySelector<HTMLCanvasElement>(".annot-canvas");
    log.push(`C03 ảnh: ${canvas?.width}×${canvas?.height}`);
    const fire = (type: string, x: number, y: number) => {
      const r = canvas!.getBoundingClientRect();
      const k = r.width / canvas!.width;
      canvas!.dispatchEvent(new MouseEvent(type, { bubbles: true, button: 0, clientX: r.left + x * k, clientY: r.top + y * k }));
    };
    const dragOn = async (tool: RegExp, a: [number, number], b: [number, number]) => {
      byText<HTMLButtonElement>(".annot-tools button", tool)?.click();
      [...document.querySelectorAll<HTMLButtonElement>(".annot-tools button")].find((x) => tool.test(x.title))?.click();
      await sleep(200);
      fire("mousedown", ...a);
      fire("mousemove", (a[0] + b[0]) / 2, (a[1] + b[1]) / 2);
      fire("mousemove", ...b);
      fire("mouseup", ...b);
      await sleep(300);
    };
    await dragOn(/^(mũi tên|arrow)$/i, [700, 520], [260, 430]);
    await dragOn(/khảm|pixelate/i, [40, 135], [420, 170]);
    await dragOn(/đánh số bước|step number/i, [230, 425], [230, 425]);
    await dragOn(/đánh số bước|step number/i, [60, 100], [60, 100]);
    await snap("main", "v2h-2-annotate");
    byText<HTMLButtonElement>(".annot-top button", /lưu png|save png/i)?.click();
    await sleep(1500);
    log.push(`C03 lưu: ${[...document.querySelectorAll(".annot .info-box")].map((x) => x.textContent).join(" | ")}`);
    const saved = await commands.annotLoad(path);
    log.push(`C03 dữ liệu chú thích: ${saved ? JSON.parse(saved).items.map((x: { kind: string }) => x.kind).join(", ") : "KHÔNG CÓ"}`);
    navigate("/");
    await sleep(800);
    navigate(`/annotate?path=${encodeURIComponent(path)}`);
    await sleep(2000);
    await snap("main", "v2h-3-reopen");
    log.push(`C03 mở lại: canvas ${document.querySelector<HTMLCanvasElement>(".annot-canvas")?.width}; hoàn tác được: ${!byText<HTMLButtonElement>(".annot-top button", /↶/)?.disabled}`);
    navigate("/");
    await sleep(500);
  } catch (e) {
    log.push(`v2h error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, outputRoot: before.outputRoot });
}

/** Lượt I: trình sửa hướng dẫn (hướng dẫn tổng hợp do `mochi-cli phase7-i` tạo) + đọc tên nút qua UI Automation trên chính cửa sổ Mochi. */
async function roundI({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  const dir = `${root}/phase7/ui/Demo.mochi-guide`;
  try {
    // UI Automation: tên của nút "Chụp màn hình" ở trang chủ (tọa độ màn hình = vị trí cửa sổ + vị trí nút × DPI).
    navigate("/");
    await sleep(1500);
    const btn = byText<HTMLButtonElement>("button", /chụp màn hình|screenshot/i);
    if (btn) {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const pos = await getCurrentWindow().innerPosition();
      const r = btn.getBoundingClientRect();
      const k = window.devicePixelRatio;
      const [px, py] = [Math.round(pos.x + (r.left + r.width / 2) * k), Math.round(pos.y + (r.top + r.height / 2) * k)];
      const first = await commands.stepsProbe(px, py);
      await sleep(800);
      const again = await commands.stepsProbe(px, py);
      log.push(`R17 UI Automation tại nút "${btn.textContent?.trim()}" (${px}, ${py}): lần đầu ${JSON.stringify(first)}, lần sau ${JSON.stringify(again)} (tên, loại, là cửa sổ Mochi → app bỏ qua khi ghi bước)`);
    }
    navigate(`/guide?dir=${encodeURIComponent(dir)}`);
    await sleep(2500);
    const texts = () => [...document.querySelectorAll<HTMLTextAreaElement>(".guide-step textarea")].map((x) => x.value);
    log.push(`E23 mở: ${document.querySelectorAll(".guide-step").length} bước, ${document.querySelectorAll(".guide-shot img").length} ảnh; câu: ${texts().join(" | ")}`);
    await snap("main", "v2i-1-guide");
    // Đưa bước 2 lên trên, gộp bước 3 vào bước 2, bật "cả màn hình" ở bước 1.
    document.querySelectorAll<HTMLElement>(".guide-step")[1]?.querySelector<HTMLButtonElement>("button")?.click();
    await sleep(600);
    byText<HTMLButtonElement>(".guide-step:nth-child(3) button", /gộp với bước trên|merge with the step above/i)?.click();
    await sleep(600);
    document.querySelector<HTMLInputElement>(".guide-step:nth-child(1) input[type=checkbox]")?.click();
    await sleep(1200);
    const g = await commands.guideLoad(dir);
    log.push(`E23 sau khi sửa: ${g.status === "ok" ? g.data.steps.map((s) => `${s.image}${s.full ? " (cả màn hình)" : ""}: ${s.text}`).join(" | ") : g.error}`);
    byText<HTMLButtonElement>(".guide-page button", /xuất html|export html/i)?.click();
    for (let i = 0; i < 40 && !byText(".guide-page span", /đã xuất|exported/i); i++) await sleep(250);
    log.push(`X12 xuất từ giao diện: ${byText(".guide-page span", /đã xuất|exported/i)?.textContent}`);
    await snap("main", "v2i-2-edited");
    navigate("/");
    await sleep(500);
  } catch (e) {
    log.push(`v2i error: ${String(e)}`);
  }
}

/** Lượt J: tách người nói (hộp thoại phụ đề) + gợi ý tiêu đề / chương / tóm tắt trên project hội thoại 2 người. */
async function roundJ({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  try {
    const open = await commands.projectOpen(`${root}/phase7/ui/Talk.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(5000);
    const view = async () => (await commands.projectView())!;
    // ---- E25 ----
    byText<HTMLButtonElement>(".editor-toolbar button", /💬/)?.click();
    await sleep(1200);
    log.push(`E25 model: ${JSON.stringify(await commands.aiModel("speakers-campplus"))}`);
    byText<HTMLButtonElement>(".dialog button", /tách người nói|detect speakers/i)?.click();
    for (let i = 0; i < 120 && !(await view()).project.captions?.some((c) => c.speaker != null); i++) await sleep(500);
    await sleep(800);
    const v1 = await view();
    log.push(`E25 nhãn: ${v1.project.captions?.map((c) => (c.speaker == null ? "-" : c.speaker + 1)).join(" ")}; tên: ${JSON.stringify(v1.project.captionStyle?.speakerNames)}; hiện tên: ${v1.project.captionStyle?.showSpeakers}`);
    await snap("main", "v2j-1-speakers");
    byText<HTMLButtonElement>(".dialog-actions button", /^(đóng|close)$/i)?.click();
    await sleep(800);
    await commands.playerSeek(Math.round(3 * T));
    await sleep(1200);
    // ---- E26 ----
    const name0 = (await view()).project.name;
    const markers0 = (await view()).project.markers?.length ?? 0;
    byText<HTMLButtonElement>(".editor-toolbar button", /gợi ý|suggest/i)?.click();
    await sleep(1200);
    byText<HTMLButtonElement>(".suggest button", /^✨/)?.click();
    for (let i = 0; i < 360 && !document.querySelector(".suggest textarea"); i++) await sleep(500);
    await sleep(500);
    const titles = [...document.querySelectorAll(".suggest label.check span")].map((x) => x.textContent).filter((x) => x && !/tên project|project name/i.test(x));
    const chapters = [...document.querySelectorAll<HTMLInputElement>(".suggest li input:not([type=checkbox])")].map((x) => x.value);
    log.push(`E26 tiêu đề: ${JSON.stringify(titles)}; chương: ${JSON.stringify(chapters)}; tóm tắt: ${document.querySelector<HTMLTextAreaElement>(".suggest textarea")?.value}; ${document.querySelector(".suggest .row .muted")?.textContent}`);
    await snap("main", "v2j-2-suggest");
    byText<HTMLButtonElement>(".dialog-actions button", /áp dụng|apply/i)?.click();
    await sleep(1500);
    const v2 = await view();
    log.push(`E26 áp dụng: tên "${name0}" → "${v2.project.name}"; marker ${markers0} → ${v2.project.markers?.length}`);
    key("z", true);
    await sleep(1200);
    const v3 = await view();
    log.push(`E26 Ctrl+Z một lần: tên "${v3.project.name}", marker ${v3.project.markers?.length}`);
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2j error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

/** Lượt K: mục bộ đệm phát lại ở màn thiết lập quay (không bật — bật là quay màn hình) + che bám vật thể trên
 * video tổng hợp `phase7/ui/Follow.mochi` (`mochi-cli phase7-k` tạo sẵn; vật thể biến mất ở giây 5). */
async function roundK({ navigate, outDir, snap, log, sleep }: Ctx) {
  const root = outDir.replace(/[\\/]ui-snap.*$/, "");
  try {
    // ---- R18: chỉ màn thiết lập ----
    navigate("/record");
    await sleep(2500);
    const h3 = [...document.querySelectorAll(".record-page h3")].find((x) => /bộ đệm|replay/i.test(x.textContent ?? ""));
    const hint = h3?.nextElementSibling?.nextElementSibling?.textContent;
    log.push(`R18 mục bộ đệm: ${h3 ? "có" : "KHÔNG CÓ"}; lựa chọn giữ: ${[...(h3?.nextElementSibling?.querySelectorAll("option") ?? [])].map((o) => o.textContent).join(", ")}; nút: ${h3?.nextElementSibling?.querySelector("button")?.textContent}; ghi chú: ${hint}`);
    document.querySelectorAll(".record-page .thumb img, .record-page video").forEach((i) => i.remove());
    const more = document.querySelector<HTMLDetailsElement>("#record-more");
    if (more) more.open = true;
    h3?.scrollIntoView();
    await sleep(400);
    await snap("main", "v2k-0-record");
    // ---- E28 ----
    const open = await commands.projectOpen(`${root}/phase7/ui/Follow.mochi`);
    if (open.status !== "ok") throw new Error(JSON.stringify(open.error));
    navigate("/editor");
    await sleep(5000);
    const view = async () => (await commands.projectView())!;
    await commands.playerSeek(Math.round(1 * T));
    await sleep(1200);
    const n0 = (await view()).project.clips.length;
    byText<HTMLButtonElement>(".editor-toolbar button", /🎯/)?.click();
    for (let i = 0; i < 40 && !document.querySelector(".track-frame img"); i++) await sleep(250);
    await sleep(500);
    // Khoanh vật thể ở giây 1: x 280–440, y 180–340 trên khung 1280×720 (vẽ bằng sự kiện con trỏ giả lập).
    const f = document.querySelector<HTMLElement>(".track-frame")!;
    const r = f.getBoundingClientRect();
    const at = (x: number, y: number) => ({ clientX: r.left + (x / 1280) * r.width, clientY: r.top + (y / 720) * r.height, bubbles: true, pointerId: 1 });
    f.dispatchEvent(new PointerEvent("pointerdown", at(280, 180)));
    f.dispatchEvent(new PointerEvent("pointermove", at(360, 260)));
    f.dispatchEvent(new PointerEvent("pointermove", at(440, 340)));
    f.dispatchEvent(new PointerEvent("pointerup", at(440, 340)));
    await sleep(400);
    await snap("main", "v2k-1-box");
    byText<HTMLButtonElement>(".track-dialog button", /^(bám theo|track)$/i)?.click();
    for (let i = 0; i < 240 && !byText(".track-dialog p.small", /bám được|tracked/i); i++) await sleep(500);
    await sleep(500);
    log.push(`E28 kết quả: ${byText(".track-dialog p.small", /bám được|tracked/i)?.textContent}`);
    await snap("main", "v2k-2-tracked");
    byText<HTMLButtonElement>(".dialog-actions button", /áp dụng|apply/i)?.click();
    await sleep(1500);
    const v = await view();
    const blur = v.project.clips.find((c) => c.content.type === "blur");
    log.push(
      `E28 áp dụng: ${n0} → ${v.project.clips.length} clip; vùng che ${blur ? `${(blur.start / T).toFixed(1)}–${((blur.start + (blur.sourceOut - blur.sourceIn)) / T).toFixed(1)} s, ${blur.keyframes?.length ?? 0} keyframe` : "KHÔNG CÓ"}; marker: ${JSON.stringify(v.project.markers?.map((m) => [+(m.at / T).toFixed(1), m.label]))}`,
    );
    await commands.playerSeek(Math.round(3 * T));
    await sleep(1500);
    if (blur) select(blur.id);
    await sleep(800);
    await snap("main", "v2k-3-applied");
    key("z", true);
    await sleep(1200);
    const u = await view();
    log.push(`E28 Ctrl+Z một lần: ${u.project.clips.length} clip, marker ${u.project.markers?.length ?? 0}`);
    await commands.projectClose(false);
    navigate("/");
    await sleep(800);
  } catch (e) {
    log.push(`v2k error: ${String(e)}`);
  }
  const s = await commands.settingsGet();
  await commands.settingsSet({ ...s, recentProjects: s.recentProjects.filter((p) => !/[\\/]recordings[\\/]/i.test(p)) });
}

/** Sửa lỗi người dùng báo (2026-10-16): mở lại khung chọn vùng liên tục từng làm treo app (hủy + tạo cửa sổ
 * đan xen → deadlock trong Tauri). Không quay, không chụp màn hình: chỉ hiện lớp phủ của Mochi ~2 giây. */
async function roundFix({ navigate, snap, log, sleep }: Ctx) {
  const alive = async () => {
    const t0 = performance.now();
    const r = await Promise.race([commands.settingsGet().then(() => "ok"), sleep(3000).then(() => "TREO")]);
    return `${r} (${Math.round(performance.now() - t0)} ms)`;
  };
  try {
    navigate("/record");
    await sleep(2500);
    const displays = await commands.recorderListDisplays();
    const id = displays[0]?.id;
    if (!id) throw new Error("không có màn hình");
    // Bốn lần mở liên tiếp, không chờ nhau (bấm "Chọn vùng…" nhiều lần).
    const opens = [0, 1, 2, 3].map(() => commands.regionPickerOpen(id));
    const results = await Promise.race([Promise.all(opens).then((r) => r.map((x) => x.status).join(",")), sleep(8000).then(() => "TREO")]);
    log.push(`mở khung chọn vùng 4 lần liên tiếp: ${results}; app phản hồi: ${await alive()}`);
    await sleep(800);
    await commands.regionPickerFinish(null);
    await sleep(500);
    log.push(`đóng khung chọn vùng; app phản hồi: ${await alive()}`);
    // Mở / đóng xen kẽ nhanh.
    for (let i = 0; i < 3; i++) {
      void commands.regionPickerOpen(id);
      await sleep(60);
      void commands.regionPickerFinish(null);
    }
    await sleep(1500);
    await commands.regionPickerFinish(null);
    log.push(`mở / đóng xen kẽ 3 lần; app phản hồi: ${await alive()}`);
    const t1 = performance.now();
    const wins = await commands.recorderListWindows();
    log.push(`liệt kê cửa sổ: ${wins.length} cửa sổ, ${Math.round(performance.now() - t1)} ms (không ghi tên cửa sổ)`);
    const more = document.querySelector<HTMLDetailsElement>("#record-more");
    log.push(`mục "Tùy chọn khác": ${more ? (more.open ? "mở" : "thu gọn") : "KHÔNG CÓ"}; tóm tắt: ${more?.querySelector("summary")?.textContent}`);
    const footer = document.querySelector<HTMLElement>(".record-footer");
    const fr = footer?.getBoundingClientRect();
    log.push(`nút Bắt đầu quay trong khung nhìn: ${fr ? fr.bottom <= window.innerHeight + 1 && fr.top >= 0 : "?"} (đáy ${Math.round(fr?.bottom ?? 0)} / cao cửa sổ ${window.innerHeight})`);
    document.querySelectorAll(".record-page .thumb img, .record-page video").forEach((i) => i.remove());
    await snap("main", "v2fix-record");
  } catch (e) {
    log.push(`v2fix error: ${String(e)}`);
  }
  navigate("/");
  await sleep(500);
}
