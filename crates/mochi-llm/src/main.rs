//! mochi-llm — chạy mô hình ngôn ngữ (GGUF, llama.cpp) cho E26 (v2): đọc một yêu cầu JSON từ stdin, in
//! kết quả JSON ra stdout, tiến độ ra stderr ("progress <đã sinh> <tối đa>"). Chạy ở tiến trình riêng vì
//! ggml của llama.cpp xung đột với ggml của whisper.cpp khi ghép chung một file thực thi.
//! Đầu ra bị ràng buộc bằng ngữ pháp GBNF → luôn là JSON đúng khuôn (không có phần "suy nghĩ").

use llama_cpp_2::{
    context::params::LlamaContextParams,
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaChatMessage, LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
};
use serde::{Deserialize, Serialize};
use std::{io::Read, num::NonZeroU32};

#[derive(Deserialize)]
struct Request {
    model: std::path::PathBuf,
    system: String,
    user: String,
    /// Ngữ pháp GBNF (gốc "root") cho đầu ra.
    grammar: String,
    max_tokens: usize,
    #[serde(default)]
    threads: Option<i32>,
}

#[derive(Serialize)]
struct Response {
    text: String,
    prompt_tokens: usize,
    generated_tokens: usize,
    seconds: f64,
}

fn main() {
    let result = run();
    match result {
        Ok(r) => println!("{}", serde_json::to_string(&r).unwrap_or_default()),
        Err(e) => {
            eprintln!("error {e:#}");
            std::process::exit(1);
        }
    }
}

fn run() -> anyhow::Result<Response> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let req: Request = serde_json::from_str(&input)?;
    let started = std::time::Instant::now();
    let mut backend = LlamaBackend::init()?;
    backend.void_logs();
    let model = LlamaModel::load_from_file(&backend, &req.model, &LlamaModelParams::default())?;
    let template = model.chat_template(None)?;
    let messages = vec![LlamaChatMessage::new("system".into(), req.system.clone())?, LlamaChatMessage::new("user".into(), req.user.clone())?];
    let prompt = model.apply_chat_template(&template, &messages, true)?;
    let vocab = model.vocab();
    let tokens = vocab.tokenize(prompt.as_bytes(), true, true);
    anyhow::ensure!(!tokens.is_empty(), "prompt rỗng");
    let n_ctx = (tokens.len() + req.max_tokens + 64).next_power_of_two().clamp(2048, 32_768) as u32;
    anyhow::ensure!(tokens.len() + req.max_tokens < n_ctx as usize, "transcript quá dài cho mô hình ({} token)", tokens.len());
    let threads = req.threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get() as i32).clamp(2, 8));
    let params = LlamaContextParams::default().with_n_ctx(NonZeroU32::new(n_ctx)).with_n_batch(512).with_n_threads(threads).with_n_threads_batch(threads);
    let mut ctx = model.new_context(&backend, params)?;
    // Đưa prompt vào theo từng lô 512 token.
    let mut batch = LlamaBatch::new(512, 1);
    let last = tokens.len() - 1;
    for (chunk_i, chunk) in tokens.chunks(512).enumerate() {
        batch.clear();
        for (j, t) in chunk.iter().enumerate() {
            let pos = chunk_i * 512 + j;
            batch.add(*t, pos as i32, &[0], pos == last)?;
        }
        ctx.decode(&mut batch)?;
    }
    let mut chain = vec![];
    if !req.grammar.is_empty() {
        chain.push(LlamaSampler::grammar(&model, &req.grammar, "root")?);
    }
    chain.push(LlamaSampler::temp(0.3));
    chain.push(LlamaSampler::dist(1234));
    let mut sampler = LlamaSampler::chain_simple(chain);
    let mut out = String::new();
    let mut decoder = encoding_rs::UTF_8.new_decoder();
    let mut pos = tokens.len() as i32;
    let mut generated = 0;
    while generated < req.max_tokens {
        // `sample` của llama.cpp đã tự "accept" token (gọi thêm → bộ ngữ pháp nhận hai lần và ném lỗi).
        let token = sampler.sample(&ctx, batch.n_tokens() - 1);
        if vocab.is_eog(token) {
            break;
        }
        let bytes = vocab.token_to_piece(token, false, None);
        let mut piece = String::with_capacity(32);
        let _ = decoder.decode_to_string(&bytes, &mut piece, false);
        out.push_str(&piece);
        generated += 1;
        if generated % 16 == 0 {
            eprintln!("progress {generated} {}", req.max_tokens);
        }
        batch.clear();
        batch.add(token, pos, &[0], true)?;
        pos += 1;
        ctx.decode(&mut batch)?;
    }
    Ok(Response { text: out, prompt_tokens: tokens.len(), generated_tokens: generated, seconds: started.elapsed().as_secs_f64() })
}
