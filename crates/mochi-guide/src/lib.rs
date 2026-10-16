//! mochi-guide — hướng dẫn từng bước (v2):
//! - R17: dữ liệu ghi được khi bật "ghi bước" — mỗi lần click: ảnh màn hình, vị trí click, tên / loại phần
//!   tử dưới con trỏ (UI Automation; không có tên với ô mật khẩu / app không cho đọc).
//! - E23: bản hướng dẫn sửa được (câu mô tả, thứ tự, gộp / xóa bước, ảnh đã chú thích C03).
//! - X12: xuất HTML (một file, ảnh nhúng), Markdown (kèm thư mục ảnh), Word (.docx) và PDF (in bản HTML qua
//!   Microsoft Edge có sẵn của Windows; lỗi → giữ HTML / Markdown).
//!
//! Một hướng dẫn = một thư mục `<tên>.mochi-guide/` gồm `guide.json` + ảnh từng bước.

use anyhow::Context;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

pub const FILE: &str = "guide.json";

/// Phần tử dưới con trỏ lúc click (UI Automation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    /// Tên (nhãn) của nút / mục — không bao giờ là nội dung ô nhập liệu; rỗng với ô mật khẩu.
    pub name: String,
    /// Loại: "button", "menuItem", "tabItem", "hyperlink", "checkBox", "edit", "listItem", "comboBox", … hoặc "".
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GuideStep {
    pub id: String,
    /// Giây tính từ lúc bắt đầu ghi (khớp thời gian bản quay khi ghi cùng video).
    pub t: f64,
    /// Ảnh màn hình lúc click (tên file trong thư mục hướng dẫn).
    pub image: String,
    /// Vị trí click trong ảnh (0–1).
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub element: Option<Element>,
    /// Bấm đúp.
    #[serde(default)]
    pub double: bool,
    /// Câu mô tả (sửa được; "**…**" = chữ đậm). Rỗng = UI tự sinh theo `element`.
    #[serde(default)]
    pub text: String,
    /// Dùng cả màn hình thay vì vùng quanh chỗ click.
    #[serde(default)]
    pub full: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Guide {
    pub version: u32,
    pub title: String,
    pub created_at: String,
    /// Project bản quay đi kèm (khi ghi bước cùng lúc quay video).
    #[serde(default)]
    pub source_project: Option<PathBuf>,
    pub steps: Vec<GuideStep>,
}

impl Guide {
    pub fn new(title: &str) -> Self {
        Self { version: 1, title: title.into(), created_at: chrono::Local::now().to_rfc3339(), source_project: None, steps: vec![] }
    }

    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(dir.join(FILE)).with_context(|| format!("đọc {}", dir.join(FILE).display()))?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        let tmp = dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, dir.join(FILE))?;
        Ok(())
    }
}

/// Ảnh của bước: bản đã chú thích (C03, `… (chú thích).png`) nếu có, không thì ảnh gốc.
pub fn step_image_path(dir: &Path, step: &GuideStep) -> PathBuf {
    let original = dir.join(&step.image);
    let stem = original.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let annotated = original.with_file_name(format!("{stem} (chú thích).png"));
    if annotated.is_file() { annotated } else { original }
}

/// Ảnh để xuất: cắt vùng quanh chỗ click (½ chiều rộng / cao màn hình) trừ khi `full`, khoanh chỗ click
/// (bỏ qua với ảnh đã chú thích — người dùng tự đánh dấu), thu về tối đa 1400 px ngang.
pub fn export_image(dir: &Path, step: &GuideStep, ring: [u8; 3]) -> anyhow::Result<image::RgbaImage> {
    let path = step_image_path(dir, step);
    let annotated = path != dir.join(&step.image);
    let mut img = image::open(&path).with_context(|| format!("mở {}", path.display()))?.to_rgba8();
    let (w, h) = (img.width() as f64, img.height() as f64);
    let (cx, cy) = (step.x.clamp(0.0, 1.0) * w, step.y.clamp(0.0, 1.0) * h);
    if !annotated {
        let r = (w.min(h) * 0.025).max(14.0);
        let thick = (r * 0.18).max(3.0);
        for py in ((cy - r - 2.0 * thick).max(0.0) as u32)..((cy + r + 2.0 * thick).min(h - 1.0) as u32) {
            for px in ((cx - r - 2.0 * thick).max(0.0) as u32)..((cx + r + 2.0 * thick).min(w - 1.0) as u32) {
                // Vòng đôi: viền trắng ngoài + màu nhấn trong → thấy rõ trên mọi nền (kể cả nút cùng màu).
                let d = ((px as f64 - cx).powi(2) + (py as f64 - cy).powi(2)).sqrt();
                if (d - r).abs() <= thick / 2.0 {
                    img.put_pixel(px, py, image::Rgba([ring[0], ring[1], ring[2], 255]));
                } else if (d - r).abs() <= thick / 2.0 + thick * 0.6 {
                    img.put_pixel(px, py, image::Rgba([255, 255, 255, 255]));
                }
            }
        }
    }
    if !step.full && !annotated {
        let (cw, ch) = ((w * 0.5).max(400.0_f64.min(w)), (h * 0.5).max(300.0_f64.min(h)));
        let x0 = (cx - cw / 2.0).clamp(0.0, w - cw);
        let y0 = (cy - ch / 2.0).clamp(0.0, h - ch);
        img = image::imageops::crop_imm(&img, x0 as u32, y0 as u32, cw as u32, ch as u32).to_image();
    }
    if img.width() > 1400 {
        let nh = (img.height() as u64 * 1400 / img.width() as u64) as u32;
        img = image::imageops::resize(&img, 1400, nh.max(1), image::imageops::FilterType::Triangle);
    }
    Ok(img)
}

fn png_bytes(img: &image::RgbaImage) -> anyhow::Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)?;
    Ok(buf.into_inner())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// "**…**" → các đoạn (chữ, đậm?).
pub fn runs(text: &str) -> Vec<(String, bool)> {
    let mut out = vec![];
    for (i, part) in text.split("**").enumerate() {
        if !part.is_empty() {
            out.push((part.to_string(), i % 2 == 1));
        }
    }
    out
}

/// Nhãn dùng khi xuất (theo ngôn ngữ của người dùng).
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Labels {
    /// "Bước {n}" — `{n}` được thay bằng số bước.
    pub step: String,
    /// Chân trang, vd. "Tạo bằng Mochi Studio".
    pub footer: String,
    /// Thuộc tính `lang` của HTML ("vi" / "en").
    pub lang: String,
}

/// Câu mô tả của bước (đã có `text`; rỗng → "Bước n").
fn sentence(step: &GuideStep, n: usize, labels: &Labels) -> String {
    if step.text.trim().is_empty() { labels.step.replace("{n}", &n.to_string()) } else { step.text.clone() }
}

/// X12: một file HTML, ảnh nhúng sẵn.
pub fn export_html(dir: &Path, guide: &Guide, labels: &Labels, out: &Path) -> anyhow::Result<()> {
    let mut body = String::new();
    for (i, s) in guide.steps.iter().enumerate() {
        let img = export_image(dir, s, [226, 85, 123])?;
        let data = base64::engine::general_purpose::STANDARD.encode(png_bytes(&img)?);
        let text: String = runs(&sentence(s, i + 1, labels)).iter().map(|(t, b)| if *b { format!("<strong>{}</strong>", escape(t)) } else { escape(t) }).collect();
        body.push_str(&format!(
            "<section class=\"step\"><h2><span class=\"n\">{}</span> {}</h2><img alt=\"{}\" src=\"data:image/png;base64,{data}\" width=\"{}\"></section>\n",
            i + 1,
            text,
            escape(&labels.step.replace("{n}", &(i + 1).to_string())),
            img.width().min(900)
        ));
    }
    let html = format!(
        "<!doctype html>\n<html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title>\n<style>\
         body{{font-family:\"Segoe UI\",system-ui,sans-serif;max-width:960px;margin:32px auto;padding:0 16px;color:#1d1b26;line-height:1.5}}\
         h1{{font-size:28px;margin-bottom:24px}}h2{{font-size:18px;font-weight:600;display:flex;gap:10px;align-items:baseline}}\
         .n{{display:inline-flex;min-width:28px;height:28px;border-radius:14px;background:#e2557b;color:#fff;font-size:15px;align-items:center;justify-content:center}}\
         .step{{margin-bottom:32px;page-break-inside:avoid}}img{{max-width:100%;height:auto;border:1px solid #ddd;border-radius:8px}}\
         footer{{color:#888;font-size:12px;margin-top:40px}}</style></head>\n<body><h1>{title}</h1>\n{body}<footer>{footer}</footer></body></html>\n",
        lang = escape(&labels.lang),
        title = escape(&guide.title),
        footer = escape(&labels.footer)
    );
    std::fs::write(out, html)?;
    Ok(())
}

/// X12: Markdown + thư mục ảnh `<tên>_images/` cạnh file.
pub fn export_markdown(dir: &Path, guide: &Guide, labels: &Labels, out: &Path) -> anyhow::Result<()> {
    let stem = out.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "guide".into());
    let img_dir_name = format!("{stem}_images");
    let img_dir = out.with_file_name(&img_dir_name);
    std::fs::create_dir_all(&img_dir)?;
    let mut md = format!("# {}\n\n", guide.title);
    for (i, s) in guide.steps.iter().enumerate() {
        let name = format!("step-{:02}.png", i + 1);
        export_image(dir, s, [226, 85, 123])?.save(img_dir.join(&name))?;
        md.push_str(&format!("## {}. {}\n\n![{}]({}/{})\n\n", i + 1, sentence(s, i + 1, labels), labels.step.replace("{n}", &(i + 1).to_string()), img_dir_name.replace(' ', "%20"), name));
    }
    md.push_str(&format!("---\n\n_{}_\n", labels.footer));
    std::fs::write(out, md)?;
    Ok(())
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// X12: Word (.docx) — OOXML tối thiểu: tiêu đề, "n. câu mô tả" (đậm theo **…**), ảnh nhúng rộng tối đa 6 inch.
pub fn export_docx(dir: &Path, guide: &Guide, labels: &Labels, out: &Path) -> anyhow::Result<()> {
    const EMU_PER_PX: u64 = 9525; // 96 dpi
    const MAX_W: u64 = 6 * 914_400;
    let file = std::fs::File::create(out)?;
    let mut z = zip::ZipWriter::new(file);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut body = String::new();
    let run = |text: &str, bold: bool, size: u32| {
        format!(
            "<w:r><w:rPr>{}<w:sz w:val=\"{size}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            if bold { "<w:b/>" } else { "" },
            xml(text)
        )
    };
    body.push_str(&format!("<w:p><w:pPr><w:spacing w:after=\"240\"/></w:pPr>{}</w:p>", run(&guide.title, true, 40)));
    let mut rels = String::new();
    for (i, s) in guide.steps.iter().enumerate() {
        let n = i + 1;
        let mut p = run(&format!("{n}. "), true, 26);
        for (t, b) in runs(&sentence(s, n, labels)) {
            p.push_str(&run(&t, b, 26));
        }
        body.push_str(&format!("<w:p><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"120\"/></w:pPr>{p}</w:p>"));
        let img = export_image(dir, s, [226, 85, 123])?;
        let (pw, ph) = (img.width() as u64 * EMU_PER_PX, img.height() as u64 * EMU_PER_PX);
        let (cx, cy) = if pw > MAX_W { (MAX_W, ph * MAX_W / pw) } else { (pw, ph) };
        let rid = format!("rIdImg{n}");
        z.start_file(format!("word/media/image{n}.png"), opt)?;
        z.write_all(&png_bytes(&img)?)?;
        rels.push_str(&format!("<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/image{n}.png\"/>"));
        body.push_str(&format!(
            "<w:p><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"{alt}\"/>\
             <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
             <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"image{n}.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
             <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
             </a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            alt = xml(&labels.step.replace("{n}", &n.to_string()))
        ));
    }
    body.push_str(&format!("<w:p><w:pPr><w:spacing w:before=\"480\"/></w:pPr>{}</w:p>", run(&labels.footer, false, 18)));
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
         xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{body}\
         <w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"709\" w:footer=\"709\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    z.start_file("word/document.xml", opt)?;
    z.write_all(document.as_bytes())?;
    z.start_file("word/_rels/document.xml.rels", opt)?;
    z.write_all(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>").as_bytes())?;
    z.start_file("_rels/.rels", opt)?;
    z.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>")?;
    z.start_file("[Content_Types].xml", opt)?;
    z.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>")?;
    z.finish()?;
    Ok(())
}

/// Microsoft Edge có sẵn của Windows (in HTML → PDF). Không có (đã gỡ) → None.
pub fn edge_path() -> Option<PathBuf> {
    let mut c = vec![];
    for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            c.push(PathBuf::from(base).join("Microsoft").join("Edge").join("Application").join("msedge.exe"));
        }
    }
    c.into_iter().find(|p| p.is_file())
}

/// X12: PDF = bản HTML in qua Edge ở chế độ không giao diện. Lỗi → Err (UI báo, giữ HTML / Markdown).
pub fn export_pdf(dir: &Path, guide: &Guide, labels: &Labels, out: &Path) -> anyhow::Result<()> {
    let edge = edge_path().context("không thấy Microsoft Edge để in PDF")?;
    let html = out.with_extension("print.html");
    export_html(dir, guide, labels, &html)?;
    let url = format!("file:///{}", html.display().to_string().replace('\\', "/").replace(' ', "%20"));
    let profile = std::env::temp_dir().join(format!("mochi-pdf-{}", std::process::id()));
    let _ = std::fs::remove_file(out);
    let status = std::process::Command::new(edge)
        .args(["--headless=new", "--disable-gpu", "--no-first-run", "--no-pdf-header-footer", "--disable-extensions"])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--print-to-pdf={}", out.display()))
        .arg(url)
        .status()
        .context("chạy Edge")?;
    // msedge.exe có thể thoát trước khi tiến trình in ghi xong file → chờ file xuất hiện và đứng yên cỡ.
    let mut last = 0u64;
    let mut stable = 0;
    for _ in 0..150 {
        let len = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
        if len > 1000 && len == last {
            stable += 1;
            if stable >= 3 {
                break;
            }
        } else {
            stable = 0;
        }
        last = len;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let _ = std::fs::remove_file(&html);
    let _ = std::fs::remove_dir_all(&profile);
    anyhow::ensure!(status.success() && last > 1000 && stable >= 3, "Edge không in được PDF");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_runs() {
        assert_eq!(runs("Bấm nút **Lưu** rồi chờ"), vec![("Bấm nút ".into(), false), ("Lưu".into(), true), (" rồi chờ".into(), false)]);
        assert_eq!(runs("**A**"), vec![("A".into(), true)]);
    }
}
