#!/usr/bin/env python3
"""Synthesize Mosh's UI sounds.

Every sound is built here from scratch: layered sine and soft triangle tones,
gentle attacks, a little pitch movement and a short synthetic room. Nothing is
sampled. Output: web/static/sounds/<name>.ogg (Vorbis) and <name>.m4a (AAC, for
Safari versions that can't decode Ogg), all at the same loudness.

    python3 sounds/generate.py            # writes the files
    python3 sounds/generate.py --wav DIR  # also keeps the raw WAVs, for listening

Needs numpy and ffmpeg (with libvorbis).
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

import numpy as np

SR = 48_000
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "web" / "static" / "sounds"

# Loudness every sound is matched to (K-weighted, over the audible part), and
# the highest sample peak allowed afterwards.
TARGET_LUFS = -20.0
PEAK_LIMIT_DB = -1.5

rng = np.random.default_rng(7)  # fixed seed: the same files every run


def note(name: str) -> float:
    """'A4' -> 440.0. Sharps as '#'."""
    names = {"C": -9, "D": -7, "E": -5, "F": -4, "G": -2, "A": 0, "B": 2}
    semis = names[name[0]]
    rest = name[1:]
    if rest.startswith("#"):
        semis += 1
        rest = rest[1:]
    elif rest.startswith("b"):
        semis -= 1
        rest = rest[1:]
    octave = int(rest)
    return 440.0 * 2 ** ((semis + 12 * (octave - 4)) / 12)


def silence(seconds: float) -> np.ndarray:
    return np.zeros(int(seconds * SR))


def envelope(n: int, attack: float, decay: float, hold: float = 0.0) -> np.ndarray:
    """Raised-cosine attack, optional hold, exponential decay (decay = time to -60 dB)."""
    t = np.arange(n) / SR
    env = np.ones(n)
    a = max(1, int(attack * SR))
    env[:a] = 0.5 - 0.5 * np.cos(np.pi * np.arange(a) / a)
    start = attack + hold
    k = np.log(1000) / decay
    tail = t >= start
    env[tail] *= np.exp(-k * (t[tail] - start))
    # Fade the last 5 ms so nothing ends on a step.
    f = min(n, int(0.005 * SR))
    env[n - f :] *= np.linspace(1, 0, f)
    return env


def phase_of(freq: np.ndarray) -> np.ndarray:
    return 2 * np.pi * np.cumsum(freq) / SR


def glide(f0: float, n: int, cents: float, time: float) -> np.ndarray:
    """Frequency curve that moves `cents` from f0, settling over `time` seconds."""
    t = np.arange(n) / SR
    shape = 1 - np.exp(-t / max(time, 1e-4))
    return f0 * 2 ** ((cents * shape) / 1200)


def tone(
    f0: float,
    dur: float,
    *,
    attack: float = 0.006,
    decay: float | None = None,
    hold: float = 0.0,
    bend: float = 0.0,
    bend_time: float = 0.04,
    start_bend: float = 0.0,
    tri: float = 0.25,
    detune: float = 4.0,
    vibrato: float = 0.0,
) -> np.ndarray:
    """A warm voice: sine core + a band-limited triangle layer + a detuned sine.

    bend: cents the pitch moves to over bend_time (positive = up).
    start_bend: start this many cents off and settle onto the note (a soft scoop).
    """
    n = int(dur * SR)
    t = np.arange(n) / SR
    f = glide(f0, n, bend, bend_time)
    if start_bend:
        f = f * 2 ** ((start_bend * np.exp(-t / 0.02)) / 1200)
    if vibrato:
        f = f * 2 ** ((vibrato * np.sin(2 * np.pi * 5.2 * t)) / 1200)
    ph = phase_of(f)
    sig = np.sin(ph)
    # Triangle from its first odd harmonics only: soft, never buzzy.
    trisig = np.zeros(n)
    for k in (1, 3, 5, 7):
        if f0 * k > 9000:
            break
        trisig += ((-1) ** ((k - 1) // 2)) * np.sin(k * ph) / (k * k)
    trisig *= 8 / np.pi**2
    sig = (1 - tri) * sig + tri * trisig
    if detune:
        sig = 0.82 * sig + 0.18 * np.sin(phase_of(f * 2 ** (detune / 1200)))
    return sig * envelope(n, attack, decay if decay is not None else dur, hold)


def mallet(f0: float, dur: float, *, decay: float = 0.35, bright: float = 0.18, bend: float = 0.0) -> np.ndarray:
    """A soft wooden mallet: fundamental, a quiet octave and a fast-fading inharmonic partial."""
    n = int(dur * SR)
    f = glide(f0, n, bend, 0.03)
    ph = phase_of(f)
    body = np.sin(ph) * envelope(n, 0.0025, decay)
    octave = 0.22 * np.sin(2 * ph) * envelope(n, 0.0025, decay * 0.5)
    knock = bright * np.sin(3.98 * ph) * envelope(n, 0.0015, min(0.06, decay * 0.25))
    return body + octave + knock


def bell(f0: float, dur: float, *, decay: float = 1.2) -> np.ndarray:
    """A round, glassy bell: a few gently inharmonic partials, the high ones die first."""
    n = int(dur * SR)
    out = np.zeros(n)
    for ratio, amp, d in ((1.0, 1.0, 1.0), (2.0, 0.35, 0.55), (3.01, 0.12, 0.3), (4.17, 0.05, 0.18)):
        if f0 * ratio > 10_000:
            continue
        out += amp * np.sin(2 * np.pi * f0 * ratio * np.arange(n) / SR) * envelope(n, 0.004, decay * d)
    return out


def click(f0: float, *, dur: float = 0.11, drop: float = -500, noise: float = 0.25, decay: float = 0.09) -> np.ndarray:
    """A short tactile click: a sine blip that falls (or rises) in pitch, with a tiny soft transient."""
    n = int(dur * SR)
    f = glide(f0, n, drop, 0.025)
    body = np.sin(phase_of(f)) * envelope(n, 0.0015, decay)
    burst = rng.standard_normal(n) * envelope(n, 0.0005, 0.012)
    burst = lowpass(burst, 2500)
    return body + noise * burst


def place(dst: np.ndarray, src: np.ndarray, at: float, gain: float = 1.0) -> np.ndarray:
    i = int(at * SR)
    end = i + len(src)
    if end > len(dst):
        dst = np.concatenate([dst, np.zeros(end - len(dst))])
    dst[i:end] += gain * src
    return dst


# ---------- filters (frequency domain; the sounds are short) ----------


def _spectral(x: np.ndarray, shape, circular: bool = False) -> np.ndarray:
    n = len(x)
    size = n if circular else 1 << int(np.ceil(np.log2(n * 2)))
    X = np.fft.rfft(x, size)
    freqs = np.fft.rfftfreq(size, 1 / SR)
    return np.fft.irfft(X * shape(freqs), size)[:n]


def lowpass(x: np.ndarray, cutoff: float, order: int = 2, circular: bool = False) -> np.ndarray:
    return _spectral(x, lambda f: 1 / np.sqrt(1 + (f / cutoff) ** (2 * order)), circular)


def highpass(x: np.ndarray, cutoff: float, order: int = 2, circular: bool = False) -> np.ndarray:
    return _spectral(x, lambda f: 1 / np.sqrt(1 + (cutoff / np.maximum(f, 1e-3)) ** (2 * order)), circular)


# ---------- room ----------


def room_ir(seconds: float, damp: float) -> tuple[np.ndarray, np.ndarray]:
    """A small, soft room: decaying noise, darker as it fades. Two decorrelated channels."""
    n = int(seconds * SR)
    t = np.arange(n) / SR
    out = []
    for _ in range(2):
        noise = rng.standard_normal(n)
        early = lowpass(noise, damp * 1.6)
        late = lowpass(noise, damp * 0.5)
        mix = np.linspace(0, 1, n) ** 0.7
        ir = (early * (1 - mix) + late * mix) * np.exp(-np.log(1000) * t / seconds)
        # A short pre-delay keeps the dry sound clear.
        ir = np.concatenate([np.zeros(int(0.012 * SR)), ir])
        out.append(ir / np.sqrt(np.sum(ir**2)))
    return out[0], out[1]


def reverb(x: np.ndarray, *, size: float = 0.6, wet: float = 0.18, damp: float = 3500, loop: bool = False) -> np.ndarray:
    """Mono in, stereo out. With loop=True the tail wraps to the start so the file loops seamlessly."""
    irl, irr = room_ir(size, damp)
    n = len(x)
    chans = []
    for ir in (irl, irr):
        if loop:
            # Circular convolution: the tail that runs past the end continues at the start.
            size_fft = n
            y = np.fft.irfft(np.fft.rfft(x, size_fft) * np.fft.rfft(np.resize(np.concatenate([ir, np.zeros(max(0, n - len(ir)))]), n), size_fft), size_fft)
        else:
            m = n + len(ir)
            size_fft = 1 << int(np.ceil(np.log2(m)))
            y = np.fft.irfft(np.fft.rfft(x, size_fft) * np.fft.rfft(ir, size_fft), size_fft)[:m]
        chans.append(y)
    length = len(chans[0])
    dry = np.zeros(length)
    dry[:n] = x
    stereo = np.stack([dry * (1 - wet) + wet * chans[0], dry * (1 - wet) + wet * chans[1]], axis=1)
    if not loop:
        # Trim the tail where it has died away.
        level = np.max(np.abs(stereo), axis=1)
        alive = np.nonzero(level > 10 ** (-70 / 20) * np.max(level))[0]
        end = min(length, alive[-1] + int(0.02 * SR)) if len(alive) else length
        stereo = stereo[:end]
        f = int(0.03 * SR)
        stereo[-f:] *= np.linspace(1, 0, f)[:, None]
    return stereo


def warm(x: np.ndarray, top: float = 7000, loop: bool = False) -> np.ndarray:
    """Tame the very top and the sub rumble so nothing sounds harsh or boomy.

    The filters are zero-phase, so a little energy lands before the first
    sample: pad first, and `tidy` trims back to the real onset later.
    """
    if loop:
        # Loops wrap around instead, keeping their exact length.
        return highpass(lowpass(x, top, order=1, circular=True), 90, order=2, circular=True)
    pad = np.zeros(int(0.02 * SR))
    return highpass(lowpass(np.concatenate([pad, x]), top, order=1), 90, order=2)


def tidy(stereo: np.ndarray, loop: bool) -> np.ndarray:
    """Start right at the onset with a 2 ms fade-in, so playback is instant and pop-free."""
    if loop:
        return stereo
    level = np.max(np.abs(stereo), axis=1)
    onset = np.nonzero(level > np.max(level) * 10 ** (-60 / 20))[0][0]
    fade = int(0.002 * SR)
    start = max(0, onset - fade)
    out = stereo[start:].copy()
    out[:fade] *= np.linspace(0, 1, fade)[:, None]
    return out


# ---------- loudness ----------


def k_weight(x: np.ndarray) -> np.ndarray:
    """ITU-R BS.1770 K-weighting (high shelf +4 dB around 1.5 kHz, then a 38 Hz high-pass)."""
    def shelf(f):
        g = 10 ** (4 / 20)
        r = (f / 1681.97) ** 2
        return np.sqrt((1 + g * g * r) / (1 + r))

    return highpass(_spectral(x, shelf), 38.1, order=2)


def loudness(stereo: np.ndarray) -> float:
    """K-weighted loudness of the audible part (100 ms windows within 25 dB of the loudest).

    BS.1770's 400 ms gating is meant for programme material; most of these
    sounds are shorter than one block, so we gate on short windows instead.
    """
    weighted = np.stack([k_weight(stereo[:, c]) for c in range(stereo.shape[1])], axis=1)
    power = np.sum(weighted**2, axis=1)
    win = int(0.1 * SR)
    hop = int(0.01 * SR)
    if len(power) < win:
        power = np.pad(power, (0, win - len(power)))
    blocks = np.array([power[i : i + win].mean() for i in range(0, len(power) - win + 1, hop)])
    gate = blocks.max() * 10 ** (-25 / 10)
    loud = blocks[blocks >= gate]
    return -0.691 + 10 * np.log10(loud.mean() + 1e-20)


def true_peak_db(stereo: np.ndarray) -> float:
    """Peak after 4x oversampling, so inter-sample peaks are counted too."""
    peaks = []
    for c in range(stereo.shape[1]):
        x = stereo[:, c]
        n = len(x)
        X = np.fft.rfft(x)
        up = np.fft.irfft(X, n * 4) * 4
        peaks.append(np.max(np.abs(up)))
    return 20 * np.log10(max(peaks) + 1e-20)


def normalize(stereo: np.ndarray) -> tuple[np.ndarray, float, float]:
    gain_db = TARGET_LUFS - loudness(stereo)
    out = stereo * 10 ** (gain_db / 20)
    peak = true_peak_db(out)
    if peak > PEAK_LIMIT_DB:
        # Too peaky to reach the target: give up a little loudness rather than clip.
        out *= 10 ** ((PEAK_LIMIT_DB - peak) / 20)
    return out, loudness(out), true_peak_db(out)


# ---------- the sounds ----------
# Pitches lean on a warm major colour; joins rise, leaves fall.


def s_message() -> np.ndarray:
    x = silence(0.4)
    x = place(x, mallet(note("A5"), 0.3, decay=0.26), 0.0)
    x = place(x, mallet(note("D6"), 0.32, decay=0.3), 0.075, 0.8)
    return reverb(warm(x), size=0.45, wet=0.16)


def s_mention() -> np.ndarray:
    # Like a message, but a third note and a soft bell on top make it stand out.
    x = silence(0.6)
    x = place(x, mallet(note("D6"), 0.3, decay=0.24), 0.0)
    x = place(x, mallet(note("F#6"), 0.3, decay=0.24), 0.07, 0.85)
    x = place(x, mallet(note("A6"), 0.45, decay=0.4), 0.14, 0.85)
    x = place(x, bell(note("A5"), 0.6, decay=0.5), 0.14, 0.22)
    return reverb(warm(x, 8000), size=0.55, wet=0.18)


def arpeggio(notes: list[str], step: float, length: float, bend: float, decay: float, tri: float = 0.3) -> np.ndarray:
    x = silence(step * len(notes) + length)
    for i, nm in enumerate(notes):
        g = 0.75 + 0.25 * (i / max(1, len(notes) - 1))
        x = place(x, tone(note(nm), length, attack=0.008, decay=decay, bend=bend, bend_time=0.06, tri=tri), i * step, g)
    return x


def s_join() -> np.ndarray:
    return reverb(warm(arpeggio(["G4", "C5", "E5"], 0.075, 0.38, 14, 0.36)), size=0.7, wet=0.2)


def s_leave() -> np.ndarray:
    return reverb(warm(arpeggio(["E5", "C5", "G4"], 0.075, 0.38, -14, 0.36)), size=0.7, wet=0.2)


def s_user_join() -> np.ndarray:
    x = silence(0.4)
    x = place(x, tone(note("D5"), 0.22, attack=0.007, decay=0.22, bend=10, tri=0.2), 0.0, 0.8)
    x = place(x, tone(note("A5"), 0.3, attack=0.007, decay=0.28, bend=10, tri=0.2), 0.07)
    return reverb(warm(x), size=0.5, wet=0.17)


def s_user_leave() -> np.ndarray:
    x = silence(0.4)
    x = place(x, tone(note("A5"), 0.22, attack=0.007, decay=0.22, bend=-10, tri=0.2), 0.0)
    x = place(x, tone(note("D5"), 0.3, attack=0.007, decay=0.28, bend=-10, tri=0.2), 0.07, 0.8)
    return reverb(warm(x), size=0.5, wet=0.17)


def s_mute() -> np.ndarray:
    return reverb(warm(click(310, drop=-420, noise=0.22), 4000), size=0.25, wet=0.1)


def s_unmute() -> np.ndarray:
    return reverb(warm(click(560, drop=180, noise=0.18, decay=0.1), 6000), size=0.25, wet=0.1)


def s_deafen() -> np.ndarray:
    x = silence(0.25)
    x = place(x, click(330, drop=-300, noise=0.18), 0.0)
    x = place(x, click(220, drop=-300, noise=0.18, decay=0.12), 0.075, 0.9)
    return reverb(warm(x, 4000), size=0.3, wet=0.12)


def s_undeafen() -> np.ndarray:
    x = silence(0.25)
    x = place(x, click(370, drop=150, noise=0.15), 0.0, 0.9)
    x = place(x, click(555, drop=150, noise=0.15, decay=0.11), 0.075)
    return reverb(warm(x, 6000), size=0.3, wet=0.12)


def s_ring_in() -> np.ndarray:
    # A friendly four-note bell figure, then a rest. Loops every 2.4 s.
    x = silence(2.4)
    for i, (nm, at) in enumerate((("E5", 0.0), ("G#5", 0.14), ("B5", 0.28), ("G#5", 0.42))):
        x = place(x, bell(note(nm), 0.9, decay=0.85), at, 0.9 if i else 1.0)
        x = place(x, tone(note(nm) / 2, 0.5, attack=0.01, decay=0.45, tri=0.1, detune=0), at, 0.25)
    x = x[: int(2.4 * SR)]
    return reverb(warm(x, 7500, loop=True), size=0.8, wet=0.2, loop=True)


def s_ring_out() -> np.ndarray:
    # Softer and lower than the incoming ring: two gentle pulses, then a long rest.
    x = silence(3.0)
    for at in (0.0, 0.42):
        for nm, g in (("A4", 1.0), ("C#5", 0.6)):
            x = place(x, tone(note(nm), 0.34, attack=0.03, decay=0.3, hold=0.06, tri=0.15, vibrato=6), at, g)
    x = x[: int(3.0 * SR)]
    return reverb(warm(x, 5000, loop=True), size=0.7, wet=0.18, loop=True)


def s_call_end() -> np.ndarray:
    x = silence(0.6)
    x = place(x, tone(note("G4"), 0.3, attack=0.01, decay=0.28, bend=-20, tri=0.25), 0.0)
    x = place(x, tone(note("D4"), 0.45, attack=0.01, decay=0.42, bend=-30, tri=0.25), 0.12, 0.9)
    return reverb(warm(x, 5000), size=0.6, wet=0.18)


def s_stream_start() -> np.ndarray:
    x = silence(0.6)
    for i, nm in enumerate(("C5", "G5", "C6")):
        x = place(x, tone(note(nm), 0.45, attack=0.01, decay=0.42, start_bend=-60, tri=0.2), i * 0.05, 0.8 + 0.1 * i)
    x = place(x, bell(note("G6"), 0.5, decay=0.45), 0.12, 0.12)
    return reverb(warm(x, 8000), size=0.7, wet=0.2)


def s_stream_end() -> np.ndarray:
    x = silence(0.6)
    for i, nm in enumerate(("C6", "G5", "C5")):
        x = place(x, tone(note(nm), 0.42, attack=0.01, decay=0.4, start_bend=60, tri=0.2), i * 0.05, 0.9 - 0.05 * i)
    return reverb(warm(x, 6000), size=0.7, wet=0.2)


def s_ptt_on() -> np.ndarray:
    return reverb(warm(click(740, dur=0.08, drop=60, noise=0.04, decay=0.065), 6000), size=0.2, wet=0.08)


def s_ptt_off() -> np.ndarray:
    return reverb(warm(click(520, dur=0.08, drop=-60, noise=0.04, decay=0.065), 5000), size=0.2, wet=0.08)


def s_disconnected() -> np.ndarray:
    x = silence(0.8)
    x = place(x, tone(note("E4"), 0.35, attack=0.012, decay=0.3, bend=-25, tri=0.35, vibrato=8), 0.0)
    x = place(x, tone(note("C4"), 0.55, attack=0.012, decay=0.5, bend=-45, tri=0.35, vibrato=8), 0.16, 0.95)
    return reverb(warm(x, 4500), size=0.6, wet=0.18)


SOUNDS = {
    "message": s_message,
    "mention": s_mention,
    "join": s_join,
    "leave": s_leave,
    "user_join": s_user_join,
    "user_leave": s_user_leave,
    "mute": s_mute,
    "unmute": s_unmute,
    "deafen": s_deafen,
    "undeafen": s_undeafen,
    "ring_in": s_ring_in,
    "ring_out": s_ring_out,
    "call_end": s_call_end,
    "stream_start": s_stream_start,
    "stream_end": s_stream_end,
    "ptt_on": s_ptt_on,
    "ptt_off": s_ptt_off,
    "disconnected": s_disconnected,
}


def write_wav(path: Path, stereo: np.ndarray) -> None:
    pcm = np.clip(stereo, -1, 1)
    pcm = (pcm * 32767).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


def encode(wav: Path, dst: Path, args: list[str]) -> None:
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(wav), *args, str(dst)], check=True)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--wav", type=Path, help="also keep the WAV files in this folder")
    ap.add_argument("--only", nargs="*", help="render only these sounds")
    args = ap.parse_args()
    if not shutil.which("ffmpeg"):
        print("ffmpeg is needed to encode the files", file=sys.stderr)
        return 1
    OUT.mkdir(parents=True, exist_ok=True)
    if args.wav:
        args.wav.mkdir(parents=True, exist_ok=True)
    report = {}
    with tempfile.TemporaryDirectory() as tmp:
        for name, fn in SOUNDS.items():
            if args.only and name not in args.only:
                continue
            stereo, lufs, peak = normalize(tidy(fn(), name.startswith("ring_")))
            wav = Path(tmp) / f"{name}.wav"
            write_wav(wav, stereo)
            if args.wav:
                shutil.copy(wav, args.wav / wav.name)
            encode(wav, OUT / f"{name}.ogg", ["-c:a", "libvorbis", "-q:a", "6"])
            encode(wav, OUT / f"{name}.m4a", ["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"])
            report[name] = {"seconds": round(len(stereo) / SR, 3), "lufs": round(lufs, 1), "peak_db": round(peak, 1)}
            print(f"{name:13s} {len(stereo) / SR:5.2f}s  {lufs:6.1f} LUFS  peak {peak:5.1f} dB")
    if not args.only:
        (Path(__file__).parent / "levels.json").write_text(json.dumps(report, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
