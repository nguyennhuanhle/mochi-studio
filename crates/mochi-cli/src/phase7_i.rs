//! Phase 7 lượt I (v2): hướng dẫn từng bước — kiểm thật bộ xuất (X12) trên hướng dẫn tổng hợp 3 bước
//! (ảnh "màn hình" tổng hợp, không chụp màn hình thật): HTML (ảnh nhúng), Markdown (+ thư mục ảnh), Word
//! (.docx — cấu trúc zip + XML hợp lệ, số ảnh), PDF (in bằng Edge — header, số trang).

use mochi_guide::{Element, Guide, GuideStep, Labels};
use std::io::Read;

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("i");
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("Demo.mochi-guide");
    std::fs::create_dir_all(&dir)?;
    println!("== X12 xuất hướng dẫn từng bước (3 bước tổng hợp) ==");
    // Ảnh "màn hình" 1920×1080 tổng hợp: nền + một nút hồng ở (340–520, 560–610).
    for (i, shade) in [(1, 245u8), (2, 235), (3, 225)] {
        let img = image::RgbaImage::from_fn(1920, 1080, |x, y| {
            if (340..520).contains(&x) && (560..610).contains(&y) {
                image::Rgba([226, 85, 123, 255])
            } else if y < 40 {
                image::Rgba([32, 33, 36, 255])
            } else {
                image::Rgba([shade, shade, shade + 5, 255])
            }
        });
        img.save(dir.join(format!("step-{i:03}.png")))?;
    }
    let step = |i: usize, x: f64, y: f64, el: Option<(&str, &str)>, text: &str| GuideStep {
        id: format!("s{i}"),
        t: i as f64 * 2.0,
        image: format!("step-{i:03}.png"),
        x,
        y,
        element: el.map(|(n, k)| Element { name: n.into(), kind: k.into() }),
        double: false,
        text: text.into(),
        full: i == 3,
    };
    let mut g = Guide::new("Đổi tên hiển thị");
    g.steps = vec![
        step(1, 0.225, 0.54, Some(("Lưu thay đổi", "button")), "Bấm nút **Lưu thay đổi**"),
        step(2, 0.05, 0.02, Some(("Tệp", "menuItem")), "Chọn **Tệp** trong menu"),
        // Ô mật khẩu: không có tên → câu mặc định.
        step(3, 0.5, 0.5, Some(("", "edit")), "Bấm vào đây"),
    ];
    g.save(&dir)?;
    let labels = Labels { step: "Bước {n}".into(), footer: "Tạo bằng Mochi Studio".into(), lang: "vi".into() };
    let out = dir.join("export");
    std::fs::create_dir_all(&out)?;

    let html = out.join("guide.html");
    mochi_guide::export_html(&dir, &g, &labels, &html)?;
    let text = std::fs::read_to_string(&html)?;
    println!(
        "  HTML: {} KB, {} ảnh nhúng, chữ đậm \"<strong>Lưu thay đổi</strong>\": {}, lang=vi: {}",
        text.len() / 1024,
        text.matches("<img ").count(),
        text.contains("<strong>Lưu thay đổi</strong>"),
        text.contains("lang=\"vi\"")
    );

    let md = out.join("guide.md");
    mochi_guide::export_markdown(&dir, &g, &labels, &md)?;
    let imgs = std::fs::read_dir(out.join("guide_images"))?.count();
    println!("  Markdown: {} dòng, {} ảnh trong guide_images/; dòng đầu: {:?}", std::fs::read_to_string(&md)?.lines().count(), imgs, std::fs::read_to_string(&md)?.lines().next().unwrap_or(""));

    let docx = out.join("guide.docx");
    mochi_guide::export_docx(&dir, &g, &labels, &docx)?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(&docx)?)?;
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).map(|f| f.name().to_string()).unwrap_or_default()).collect();
    let mut doc = String::new();
    z.by_name("word/document.xml")?.read_to_string(&mut doc)?;
    println!(
        "  Word: {} KB, {} phần ({}), {} ảnh nhúng, có \"Lưu thay đổi\": {}",
        std::fs::metadata(&docx)?.len() / 1024,
        names.len(),
        names.join(", "),
        doc.matches("<w:drawing>").count(),
        doc.contains("Lưu thay đổi")
    );

    let pdf = out.join("guide.pdf");
    match mochi_guide::export_pdf(&dir, &g, &labels, &pdf) {
        Ok(()) => {
            let bytes = std::fs::read(&pdf)?;
            let pages = String::from_utf8_lossy(&bytes).matches("/Type /Page").count() - String::from_utf8_lossy(&bytes).matches("/Type /Pages").count();
            println!("  PDF: {} KB, header {:?}, {} trang", bytes.len() / 1024, String::from_utf8_lossy(&bytes[..5]), pages);
        }
        Err(e) => println!("  PDF lỗi: {e:#}"),
    }
    println!("  file: {}", out.display());
    Ok(())
}
