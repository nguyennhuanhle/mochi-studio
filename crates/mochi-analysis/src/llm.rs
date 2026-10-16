//! E26 / B5 (v2): gợi ý tiêu đề, chương và tóm tắt từ transcript bằng mô hình ngôn ngữ chạy trên máy
//! (GGUF qua tiến trình riêng `mochi-llm.exe`). Chỉ tóm tắt / chia chương những gì đã nói — không viết nội
//! dung mới (luật KHÔNG THỂ của E26). Kết quả là đề xuất; người dùng chọn / sửa rồi mới áp dụng.

use anyhow::Context;
use mochi_project::Caption;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

/// Ngữ pháp GBNF: JSON gồm 3 tiêu đề, 2–10 chương (mm:ss + tên), một đoạn tóm tắt.
const GRAMMAR: &str = r#"root ::= "{" ws "\"titles\":" ws "[" ws str ("," ws str) ("," ws str) ws "]" "," ws "\"chapters\":" ws "[" ws chapter ("," ws chapter){1,9} ws "]" "," ws "\"summary\":" ws str ws "}"
chapter ::= "{" ws "\"time\":" ws "\"" [0-9] [0-9]? [0-9]? ":" [0-5] [0-9] "\"" "," ws "\"title\":" ws str ws "}"
str ::= "\"" char{1,400} "\""
char ::= [^"\\\x00-\x1f] | "\\" ["\\/bfnrt]
ws ::= [ \t\n]{0,3}
"#;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedChapter {
    /// Giây trên timeline.
    pub at: f64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LlmSuggestion {
    pub titles: Vec<String>,
    pub chapters: Vec<SuggestedChapter>,
    pub summary: String,
    /// Thời gian chạy (giây) và số token đầu vào — để hiện / ghi nhật ký.
    pub seconds: f64,
    pub prompt_tokens: u32,
}

#[derive(Deserialize)]
struct Raw {
    titles: Vec<String>,
    chapters: Vec<RawChapter>,
    summary: String,
}

#[derive(Deserialize)]
struct RawChapter {
    time: String,
    title: String,
}

#[derive(Deserialize)]
struct HelperOut {
    text: String,
    prompt_tokens: usize,
    seconds: f64,
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Transcript "[mm:ss] câu" — dài quá thì giữ đều các dòng (tối đa ~20 000 ký tự).
pub fn transcript(captions: &[Caption]) -> String {
    let lines: Vec<String> = captions.iter().filter(|c| !c.text.trim().is_empty()).map(|c| format!("[{}] {}", mmss(c.start.secs()), c.text.trim())).collect();
    let total: usize = lines.iter().map(|l| l.len() + 1).sum();
    if total <= 20_000 {
        return lines.join("\n");
    }
    let keep = (lines.len() as f64 * 20_000.0 / total as f64).max(1.0);
    let step = lines.len() as f64 / keep;
    (0..keep as usize).map(|i| lines[((i as f64 * step) as usize).min(lines.len() - 1)].clone()).collect::<Vec<_>>().join("\n")
}

fn prompt(captions: &[Caption], vietnamese: bool, duration: f64) -> (String, String) {
    let lang = if vietnamese { "tiếng Việt" } else { "English" };
    let system = format!(
        "You are a video editing assistant. Use ONLY what is said in the transcript; never invent facts, names or content that is not in it. Write all text in {lang}. Answer with JSON only."
    );
    let user = format!(
        "Transcript of a {} long screen recording (each line starts with its time):\n\n{}\n\n\
         Return JSON with:\n\
         - \"titles\": 3 short, specific video titles (max 70 characters each);\n\
         - \"chapters\": 3 to 8 chapters in time order; \"time\" is the mm:ss where the chapter starts, copied from a transcript line; the first chapter starts at 00:00; each chapter at least 10 seconds; \"title\" max 50 characters;\n\
         - \"summary\": 2 to 4 sentences summarising what is said.",
        mmss(duration),
        transcript(captions)
    );
    (system, user)
}

fn parse_time(s: &str) -> Option<f64> {
    let (m, s) = s.split_once(':')?;
    Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?)
}

/// Sửa kết quả: tiêu đề gọn, chương theo thứ tự, chương đầu ở 0, bỏ chương trùng / ngoài video / cách nhau < 10 s.
pub fn clean(raw: &str, duration: f64) -> anyhow::Result<(Vec<String>, Vec<SuggestedChapter>, String)> {
    let r: Raw = serde_json::from_str(raw.trim()).context("mô hình trả về JSON hỏng")?;
    let titles: Vec<String> = r.titles.into_iter().map(|t| t.trim().trim_matches('"').chars().take(100).collect::<String>()).filter(|t| !t.is_empty()).collect();
    let mut chapters: Vec<SuggestedChapter> = r
        .chapters
        .into_iter()
        .filter_map(|c| Some(SuggestedChapter { at: parse_time(&c.time)?, title: c.title.trim().chars().take(80).collect() }))
        .filter(|c| c.at < duration && !c.title.is_empty())
        .collect();
    chapters.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut kept: Vec<SuggestedChapter> = vec![];
    for c in chapters {
        if kept.last().is_none_or(|l| c.at - l.at >= 10.0) {
            kept.push(c);
        }
    }
    if let Some(first) = kept.first_mut() {
        first.at = 0.0;
    }
    let summary = r.summary.trim().to_string();
    anyhow::ensure!(!titles.is_empty() || !kept.is_empty() || !summary.is_empty(), "mô hình không trả về gì dùng được");
    Ok((titles, kept, summary))
}

/// Chạy `helper` (mochi-llm.exe) với `model` (GGUF). `progress(phần trăm)` theo số token đã sinh.
pub fn suggest(helper: &Path, model: &Path, captions: &[Caption], vietnamese: bool, duration: f64, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> anyhow::Result<LlmSuggestion> {
    anyhow::ensure!(captions.iter().any(|c| !c.text.trim().is_empty()), "noCaptions");
    let (system, user) = prompt(captions, vietnamese, duration);
    let req = serde_json::json!({ "model": model, "system": system, "user": user, "grammar": GRAMMAR, "max_tokens": 900 });
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("chạy {}", helper.display()))?;
    child.stdin.take().context("stdin")?.write_all(req.to_string().as_bytes())?;
    let stderr = child.stderr.take().context("stderr")?;
    let mut last_err = String::new();
    for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            anyhow::bail!("cancelled");
        }
        if let Some(rest) = line.strip_prefix("progress ") {
            let mut it = rest.split_whitespace().filter_map(|x| x.parse::<f32>().ok());
            if let (Some(a), Some(b)) = (it.next(), it.next()) {
                progress((a / b.max(1.0) * 100.0).min(99.0));
            }
        } else {
            last_err = line;
        }
    }
    let out = child.wait_with_output()?;
    anyhow::ensure!(out.status.success(), "mochi-llm lỗi: {}", last_err.trim_start_matches("error "));
    let h: HelperOut = serde_json::from_slice(&out.stdout).context("đọc kết quả mochi-llm")?;
    let (titles, chapters, summary) = clean(&h.text, duration)?;
    progress(100.0);
    Ok(LlmSuggestion { titles, chapters, summary, seconds: h.seconds, prompt_tokens: h.prompt_tokens as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_sorts_and_fixes_chapters() {
        let raw = r#"{"titles":["A","B",""],"chapters":[{"time":"01:30","title":"Hai"},{"time":"00:05","title":"Một"},{"time":"01:35","title":"Sát"},{"time":"99:00","title":"Ngoài"}],"summary":" Tóm tắt. "}"#;
        let (t, c, s) = clean(raw, 300.0).unwrap();
        assert_eq!(t, vec!["A", "B"]);
        assert_eq!(c.iter().map(|c| (c.at, c.title.as_str())).collect::<Vec<_>>(), vec![(0.0, "Một"), (90.0, "Hai")]);
        assert_eq!(s, "Tóm tắt.");
    }
}
