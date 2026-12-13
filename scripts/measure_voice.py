"""Measures whether a clip is voiced speech or whisper.

A whispered clip has no pitch: the vocal folds do not vibrate, so the waveform is
noise shaped by the mouth. That matters because Lure clones the register of the
reference, so a whisper reference produces a whispered course.

For each frame the script estimates the fundamental frequency by autocorrelation
and reports:
  voiced   share of frames with a clear period (whisper gives almost none)
  pitch    median fundamental frequency of the voiced frames

Run it on the candidate clips, not on the whole video.
"""

import sys
import wave

import numpy as np

RATE_EXPECT = None
FRAME = 0.04  # 40 ms: long enough for a low male voice, short enough to be local
HOP = 0.02
MIN_HZ, MAX_HZ = 60.0, 420.0
PERIODICITY_FLOOR = 0.45


def read_mono(path):
    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        rate = handle.getframerate()
        raw = handle.readframes(handle.getnframes())
    data = np.frombuffer(raw, dtype=np.int16).astype(np.float64) / 32768.0
    if channels > 1:
        data = data.reshape(-1, channels).mean(axis=1)
    return data, rate


def analyse(path):
    samples, rate = read_mono(path)
    size = int(rate * FRAME)
    hop = int(rate * HOP)
    if len(samples) < size:
        return None

    min_lag = int(rate / MAX_HZ)
    max_lag = int(rate / MIN_HZ)

    pitches = []
    periodic = 0
    frames = 0

    for start in range(0, len(samples) - size, hop):
        frame = samples[start : start + size]
        energy = np.sqrt((frame ** 2).mean())
        if energy < 1e-3:
            continue
        frames += 1
        frame = frame - frame.mean()
        corr = np.correlate(frame, frame, mode="full")[size - 1 :]
        if corr[0] <= 0:
            continue
        corr = corr / corr[0]
        window = corr[min_lag:max_lag]
        if not len(window):
            continue
        peak = int(np.argmax(window))
        if window[peak] >= PERIODICITY_FLOOR:
            periodic += 1
            pitches.append(rate / (peak + min_lag))

    if not frames:
        return None
    voiced = periodic / frames
    median = float(np.median(pitches)) if pitches else 0.0
    return voiced, median, frames


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2

    print(f"{'file':<30} {'voiced':>7} {'pitch':>8}  verdict")
    for path in sys.argv[1:]:
        result = analyse(path)
        name = path.rsplit("\\", 1)[-1].rsplit("/", 1)[-1]
        if not result:
            print(f"{name:<30} {'-':>7} {'-':>8}  sem audio")
            continue
        voiced, pitch, frames = result
        if voiced >= 0.55:
            verdict = "voz cheia (bom para clonar)"
        elif voiced >= 0.30:
            verdict = "voz mista: fala suave com alguma vibracao"
        else:
            verdict = "SUSSURRO: sem pitch, nao use como referencia"
        print(f"{name:<30} {voiced * 100:6.0f}% {pitch:7.0f}Hz  {verdict}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
