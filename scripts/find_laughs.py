"""Finds laugh-like regions in a long recording.

Why: the reference clip's laugh is co-articulated with a word ("totally contempt"), so
cutting it out takes the word with it. A laugh that happens *between* phrases is the
thing we actually need, and a fourteen-minute recording probably contains several.

How a laugh is recognised here, without any model:

  periodicity  the vocal folds are vibrating, so frames are voiced
  modulation   laughter pulses: the loudness envelope swings about 4 to 8 times a second
  flatness     the swing should be regular, not the ragged envelope of speech

Speech has the first but not the second. Breath has neither. A door has neither.
Windows where all three line up are worth listening to.

    python find_laughs.py <file.wav> [outdir] [count]
"""

import os
import sys
import wave

import numpy as np

FRAME = 0.04
HOP = 0.01
MIN_HZ, MAX_HZ = 80.0, 400.0
PERIODICITY_FLOOR = 0.40
WINDOW = 2.0          # seconds per candidate
MOD_LOW, MOD_HIGH = 3.5, 9.0


def read_mono(path):
    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        rate = handle.getframerate()
        raw = handle.readframes(handle.getnframes())
    if width != 2:
        raise SystemExit(f"expected 16-bit PCM, got {width * 8}-bit")
    if channels > 1:
        raise SystemExit("mono only: convert first with ffmpeg -ac 1")
    return np.frombuffer(raw, dtype=np.int16).astype(np.float64) / 32768.0, rate


def frame_features(samples, rate):
    size = int(rate * FRAME)
    hop = int(rate * HOP)
    min_lag = int(rate / MAX_HZ)
    max_lag = int(rate / MIN_HZ)

    energy = []
    voiced = []
    for start in range(0, len(samples) - size, hop):
        frame = samples[start : start + size]
        energy.append(np.sqrt((frame ** 2).mean() + 1e-12))
        centred = frame - frame.mean()
        corr = np.correlate(centred, centred, mode="full")[size - 1 :]
        if corr[0] <= 0:
            voiced.append(0.0)
            continue
        corr = corr / corr[0]
        window = corr[min_lag:max_lag]
        voiced.append(float(window.max()) if len(window) else 0.0)

    return np.array(energy), np.array(voiced), hop / rate


def score_windows(energy, voiced, step):
    per_window = int(WINDOW / step)
    step_frames = max(1, int(0.25 / step))
    out = []

    for start in range(0, len(energy) - per_window, step_frames):
        chunk = energy[start : start + per_window]
        vchunk = voiced[start : start + per_window]
        if chunk.size < 8 or chunk.max() <= 0:
            continue

        voiced_share = float((vchunk > PERIODICITY_FLOOR).mean())
        if voiced_share < 0.45:
            continue

        # Envelope modulation: laughs pulse, sustained speech does not.
        centred = chunk - chunk.mean()
        spectrum = np.abs(np.fft.rfft(centred))
        freqs = np.fft.rfftfreq(len(centred), d=step)
        band = (freqs >= MOD_LOW) & (freqs <= MOD_HIGH)
        if not band.any():
            continue
        peak = float(spectrum[band].max())
        total = float(spectrum[1:].sum()) + 1e-12
        modulation = peak / total

        score = voiced_share * 0.6 + min(modulation * 6.0, 1.0) * 0.4
        out.append((score, voiced_share, modulation, start * step))

    return sorted(out, reverse=True)


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2

    source = sys.argv[1]
    outdir = sys.argv[2] if len(sys.argv) > 2 else os.path.dirname(os.path.abspath(source))
    count = int(sys.argv[3]) if len(sys.argv) > 3 else 5
    os.makedirs(outdir, exist_ok=True)

    samples, rate = read_mono(source)
    energy, voiced, step = frame_features(samples, rate)
    ranked = score_windows(energy, voiced, step)

    chosen = []
    for candidate in ranked:
        when = candidate[3]
        if any(abs(when - other) < WINDOW * 1.5 for other in chosen):
            continue
        chosen.append(when)
        if len(chosen) == count:
            break

    print(f"file     {source}")
    print(f"duration {len(samples) / rate:.1f} s")
    print("")
    for index, when in enumerate(chosen, start=1):
        score, share, modulation, _ = next(c for c in ranked if c[3] == when)
        name = os.path.join(outdir, f"laugh-candidate-{index}.wav")
        os.system(
            f'ffmpeg -y -loglevel error -ss {when:.2f} -t {WINDOW:.2f} -i "{source}" '
            f'-af "afade=t=in:st=0:d=0.05,afade=t=out:st={WINDOW - 0.15:.2f}:d=0.15" '
            f'-ar 24000 -ac 1 -c:a pcm_s16le "{name}"'
        )
        print(
            f"{index}. {when:7.2f} s  voiced {share * 100:3.0f}%  "
            f"modulation {modulation:.3f}  -> {os.path.basename(name)}"
        )

    print("")
    print("Listen and keep the one that is laughing, not talking.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
