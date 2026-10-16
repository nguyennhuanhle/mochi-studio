"""Tạo thư viện nhạc nền đi kèm Mochi Studio (E21 / A11, v2).

Mọi bản nhạc được tổng hợp hoàn toàn bằng script này (không dùng mẫu âm thanh hay bản ghi của ai),
và được dành cho phạm vi công cộng theo CC0 1.0. Mỗi bản là một vòng lặp liền mạch: dựng hai vòng
liên tiếp rồi lấy vòng thứ hai (đuôi vang của vòng trước đã nằm sẵn ở đầu), nên lặp lại không có chỗ nối.

Chạy:  python scripts/make_music.py apps/desktop/src-tauri/resources/music
Cần numpy + ffmpeg (libopus) trong PATH. Ra: <id>.ogg (Opus 96 kb/s) + music.json (danh mục).
"""
import json
import os
import subprocess
import sys

import numpy as np

SR = 48_000
RNG = np.random.default_rng(20261016)


def midi(n):
    return 440.0 * 2 ** ((n - 69) / 12)


def env(n, a, d, s, r, hold):
    """ADSR (giây) cho `n` mẫu: lên a, xuống d tới mức s, giữ tới `hold`, tắt r."""
    t = np.arange(n) / SR
    e = np.where(t < a, t / max(a, 1e-4), s + (1 - s) * np.exp(-(t - a) / max(d, 1e-4)))
    rel = np.clip((t - hold) / max(r, 1e-4), 0, 1)
    return e * (1 - rel) * (t < hold + r)


def lowpass_fast(x, fc):
    from scipy.signal import lfilter

    a = np.exp(-2 * np.pi * fc / SR)
    return lfilter([1 - a], [1, -a], x)


def reverb(x, mix=0.25, size=1.0):
    """Vang Schroeder: 4 comb song song + 2 all-pass nối tiếp, hai kênh lệch nhau cho rộng."""
    from scipy.signal import lfilter

    def chain(sig, delays, ap):
        out = np.zeros_like(sig)
        for d in delays:
            d = int(d * size)
            g = 0.82
            b = np.zeros(d + 1)
            b[d] = 1
            a = np.zeros(d + 1)
            a[0] = 1
            a[d] = -g
            out += lfilter(b, a, sig)
        out /= len(delays)
        for d in ap:
            g = 0.6
            b = np.zeros(d + 1)
            b[0] = -g
            b[d] = 1
            a = np.zeros(d + 1)
            a[0] = 1
            a[d] = -g
            out = lfilter(b, a, out)
        return out

    left = chain(x, [1557, 1617, 1491, 1422], [225, 556])
    right = chain(x, [1277, 1356, 1188, 1116], [341, 441])
    dry = 1 - mix
    return np.stack([dry * x + mix * left, dry * x + mix * right], axis=1)


def place(buf, sig, at):
    at = int(at * SR)
    end = min(len(buf), at + len(sig))
    if end > at:
        buf[at:end] += sig[: end - at]


def pad(freq, dur, amp=0.12):
    n = int((dur + 1.5) * SR)
    t = np.arange(n) / SR
    s = np.zeros(n)
    for det in (-0.08, 0.0, 0.07):
        f = freq * 2 ** (det / 12)
        s += 2 * ((t * f) % 1) - 1  # răng cưa
    s = lowpass_fast(s / 3, 900)
    return amp * s * env(n, 0.6, 1.0, 0.8, 1.2, dur)


def bell(freq, amp=0.08, dur=2.5):
    n = int(dur * SR)
    t = np.arange(n) / SR
    s = np.sin(2 * np.pi * freq * t) + 0.3 * np.sin(2 * np.pi * freq * 2.76 * t) * np.exp(-t * 3)
    return amp * s * np.exp(-t * 1.8) * np.minimum(1, t / 0.005)


def pluck(freq, amp=0.15, dur=1.2, bright=0.5):
    """Karplus–Strong."""
    n = int(dur * SR)
    p = max(2, int(SR / freq))
    buf = RNG.uniform(-1, 1, p)
    buf = lowpass_fast(buf, 2000 + 6000 * bright)
    out = np.empty(n)
    idx = 0
    for i in range(n):
        out[i] = buf[idx]
        nxt = (idx + 1) % p
        buf[idx] = 0.996 * 0.5 * (buf[idx] + buf[nxt])
        idx = nxt
    return amp * out * np.minimum(1, np.arange(n) / 48)


def epiano(freq, amp=0.1, dur=1.8):
    n = int(dur * SR)
    t = np.arange(n) / SR
    mod = 1.2 * np.exp(-t * 4) * np.sin(2 * np.pi * freq * 14 * t)
    s = np.sin(2 * np.pi * freq * t + mod) + 0.2 * np.sin(2 * np.pi * freq * 2 * t)
    return amp * s * np.exp(-t * 1.5) * np.minimum(1, t / 0.004)


def bass(freq, dur, amp=0.18):
    n = int((dur + 0.1) * SR)
    t = np.arange(n) / SR
    s = np.sin(2 * np.pi * freq * t) + 0.25 * np.sin(2 * np.pi * 2 * freq * t)
    return amp * s * env(n, 0.01, 0.3, 0.6, 0.08, dur)


def kick(amp=0.5):
    n = int(0.35 * SR)
    t = np.arange(n) / SR
    f = 50 + 90 * np.exp(-t * 30)
    return amp * np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t * 9)


def snare(amp=0.18):
    n = int(0.25 * SR)
    t = np.arange(n) / SR
    noise = lowpass_fast(RNG.uniform(-1, 1, n), 5000)
    return amp * (noise * np.exp(-t * 18) + 0.4 * np.sin(2 * np.pi * 190 * t) * np.exp(-t * 25))


def hat(amp=0.05):
    n = int(0.06 * SR)
    t = np.arange(n) / SR
    noise = RNG.uniform(-1, 1, n)
    noise = noise - lowpass_fast(noise, 7000)
    return amp * noise * np.exp(-t * 60)


def chord(root, kind):
    iv = {"maj7": [0, 4, 7, 11], "m7": [0, 3, 7, 10], "maj": [0, 4, 7], "min": [0, 3, 7], "6": [0, 4, 7, 9], "7": [0, 4, 7, 10], "sus2": [0, 2, 7]}[kind]
    return [root + i for i in iv]


def render(build, loop_secs, rev_mix, rev_size=1.0):
    """Dựng hai vòng liên tiếp, thêm vang, lấy vòng thứ hai (liền mạch khi lặp)."""
    total = int(loop_secs * 3 * SR)
    mono = np.zeros(total)
    for cycle in range(2):
        build(mono, cycle * loop_secs)
    st = reverb(mono, rev_mix, rev_size)
    L = int(loop_secs * SR)
    out = st[L : 2 * L]
    # Cùng độ to cho mọi bản (RMS −22 dBFS), đỉnh không quá −1 dBFS; app còn âm lượng track + ducking.
    out *= 10 ** (-22 / 20) / max(1e-9, float(np.sqrt(np.mean(out**2))))
    out /= max(1.0, float(np.max(np.abs(out))) / 0.89)
    return out


def calm(buf, t0):
    # 64 bpm, Cmaj7 – Am7 – Fmaj7 – G6, mỗi hợp âm 2 nhịp × 4 phách = 7,5 s → vòng 30 s.
    beat = 60 / 64
    prog = [(48, "maj7"), (45, "m7"), (41, "maj7"), (43, "6")]
    for i, (r, k) in enumerate(prog):
        at = t0 + i * 8 * beat
        for n in chord(r + 12, k):
            place(buf, pad(midi(n), 8 * beat, 0.07), at)
        place(buf, bass(midi(r), 8 * beat, 0.12), at)
        notes = chord(r + 24, k)
        for j in range(8):
            place(buf, bell(midi(notes[(j * 3 + i) % len(notes)] + (12 if j % 4 == 3 else 0)), 0.05), at + j * beat)


def bright(buf, t0):
    # 100 bpm, D – A – Bm – G (I–V–vi–IV), 2 vòng hợp âm × 4 ô nhịp = 8 ô = 19,2 s.
    beat = 60 / 100
    prog = [(50, "maj"), (45, "maj"), (47, "min"), (43, "maj")] * 2
    for i, (r, k) in enumerate(prog):
        at = t0 + i * 4 * beat
        notes = chord(r + 24, k) + [r + 36]
        for j in range(8):
            place(buf, pluck(midi(notes[[0, 1, 2, 3, 2, 1, 2, 3][j]]), 0.11, 0.9, 0.6), at + j * beat / 2)
        place(buf, bass(midi(r), 2 * beat, 0.14), at)
        place(buf, bass(midi(r), 1.5 * beat, 0.12), at + 2.5 * beat)
        for b in range(4):
            if b % 2 == 0:
                place(buf, kick(0.35), at + b * beat)
            place(buf, hat(0.035), at + b * beat + beat / 2)


def focus(buf, t0):
    # 80 bpm lo-fi: Gm7 – C7 – Fmaj7 – Dm7 (ii–V–I–vi ở Fa), 4 ô × 2 = 24 s.
    beat = 60 / 80
    prog = [(43, "m7"), (48, "7"), (41, "maj7"), (50, "m7")] * 2
    for i, (r, k) in enumerate(prog):
        at = t0 + i * 4 * beat
        for n in chord(r + 12, k):
            place(buf, epiano(midi(n), 0.06, 2.8), at)
            place(buf, epiano(midi(n), 0.035, 1.2), at + 2.5 * beat)
        place(buf, bass(midi(r - 12 if r > 45 else r), 1.8 * beat, 0.16), at)
        place(buf, bass(midi(r + 7 - (12 if r > 45 else 0)), 0.8 * beat, 0.12), at + 3 * beat)
        place(buf, kick(0.42), at)
        place(buf, kick(0.3), at + 2.5 * beat)
        place(buf, snare(0.13), at + beat)
        place(buf, snare(0.13), at + 3 * beat)
        for h in range(8):
            place(buf, hat(0.03 if h % 2 else 0.045), at + h * beat / 2 + (0.03 if h % 2 else 0))


def corporate(buf, t0):
    # 112 bpm: C – G – Am – F, đàn gảy móc 8 nốt / ô + bass + vỗ tay; 8 ô ≈ 17,1 s.
    beat = 60 / 112
    prog = [(48, "maj"), (43, "maj"), (45, "min"), (41, "maj")] * 2
    for i, (r, k) in enumerate(prog):
        at = t0 + i * 4 * beat
        notes = chord(r + 24, k)
        for j in range(8):
            place(buf, pluck(midi(notes[j % 3] + (12 if j in (3, 7) else 0)), 0.08, 0.35, 0.9), at + j * beat / 2)
        for n in chord(r + 12, "sus2" if i % 4 == 3 else k):
            place(buf, pad(midi(n), 4 * beat, 0.035), at)
        for b in range(4):
            place(buf, bass(midi(r), 0.45 * beat, 0.15), at + b * beat)
            place(buf, kick(0.3), at + b * beat)
            if b % 2 == 1:
                place(buf, snare(0.1), at + b * beat)


TRACKS = [
    ("calm", "Êm dịu", "Calm", calm, 8 * 4 * 60 / 64, 0.35, 1.3),
    ("bright", "Tươi sáng", "Bright", bright, 8 * 4 * 60 / 100, 0.2, 1.0),
    ("focus", "Tập trung (lo-fi)", "Focus (lo-fi)", focus, 8 * 4 * 60 / 80, 0.22, 1.0),
    ("corporate", "Chuyên nghiệp", "Corporate", corporate, 8 * 4 * 60 / 112, 0.18, 0.9),
]


def main():
    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    catalog = []
    for tid, vi, en, build, secs, mix, size in TRACKS:
        y = render(build, secs, mix, size).astype(np.float32)
        raw = os.path.join(out_dir, f"{tid}.f32")
        y.tofile(raw)
        ogg = os.path.join(out_dir, f"{tid}.ogg")
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(SR), "-ac", "2", "-i", raw, "-c:a", "libopus", "-b:a", "96k",
             "-metadata", f"title={en}", "-metadata", "artist=Mochi Studio", "-metadata", "copyright=CC0 1.0", ogg],
            check=True,
        )
        os.remove(raw)
        catalog.append({"id": tid, "file": f"{tid}.ogg", "nameVi": vi, "nameEn": en, "seconds": round(len(y) / SR, 3), "license": "CC0-1.0"})
        print(f"{tid}: {len(y) / SR:.1f} s, {os.path.getsize(ogg) // 1024} KB")
    with open(os.path.join(out_dir, "music.json"), "w", encoding="utf-8") as f:
        json.dump({"source": "scripts/make_music.py (tổng hợp, CC0 1.0)", "tracks": catalog}, f, ensure_ascii=False, indent=2)


if __name__ == "__main__":
    main()
