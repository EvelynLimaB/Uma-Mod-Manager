"""Finds and cuts the best 8-12 s reference clip out of a longer recording.

Why this exists: Lure clones from 3-12 seconds of clean speech plus its exact
transcript. Picking that window by ear is fine; picking it by measurement is
faster and it tells you *why* a window is bad.

    python pick_reference_clip.py <input.wav> [outdir]

What it scores, per candidate window:
  speech  fraction of frames loud enough to be speech (more is better)
  steady  how flat the loudness is (a window that jumps is a window with acting
          in it — a laugh, a sigh, a door)
  quiet   how silent the pauses are (if they are not silent, there is music or
          room tone, and the clone will inherit it for the whole course)

The output is WAV at 24 kHz mono, which is what the model works at anyway.
"""

import os
import subprocess
import sys
import wave

import numpy as np

MIN_SECONDS = 8.0
MAX_SECONDS = 12.0
FRAME = 0.25


def read_mono(path):
    with wave.open(path, "rb") as handle:
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        rate = handle.getframerate()
        raw = handle.readframes(handle.getnframes())
    if width != 2:
        raise SystemExit(f"expected 16-bit PCM, got {width * 8}-bit")
    data = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    if channels > 1:
        data = data.reshape(-1, channels).mean(axis=1)
    return data, rate


def frames_db(samples, rate):
    size = int(rate * FRAME)
    count = len(samples) // size
    trimmed = samples[: count * size].reshape(count, size)
    rms = np.sqrt((trimmed ** 2).mean(axis=1) + 1e-12)
    return 20 * np.log10(rms + 1e-12), size


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2

    source = sys.argv[1]
    outdir = sys.argv[2] if len(sys.argv) > 2 else os.path.dirname(os.path.abspath(source))
    os.makedirs(outdir, exist_ok=True)

    samples, rate = read_mono(source)
    total = len(samples) / rate
    db, frame_size = frames_db(samples, rate)

    loudest = float(np.percentile(db, 95))
    speech_gate = loudest - 22.0
    is_speech = db > speech_gate
    quiet_gate = loudest - 45.0

    # Background check: if the quietest frames are not really quiet, there is
    # music, room tone or a hiss. That background is cloned along with the voice.
    quiet_frames = db <= np.percentile(db, 10)
    quiet_level = float(np.mean(db[quiet_frames])) if quiet_frames.any() else -120.0

    print(f"file      {source}")
    print(f"duration  {total:.1f} s | {rate} Hz | {len(samples)} samples")
    print(f"loudest  {loudest:.1f} dBFS | speech gate {speech_gate:.1f} | quiet frames {quiet_level:.1f}")
    verdict = "limpo" if quiet_level < quiet_gate else "tem fundo (musica/ruido) - a clonagem herda isso"
    print(f"fundo     {verdict}")

    per_frame = frame_size / rate
    min_frames = int(MIN_SECONDS / per_frame)
    max_frames = int(MAX_SECONDS / per_frame)

    candidates = []
    for length in range(min_frames, max_frames + 1):
        for start in range(0, len(db) - length + 1):
            window = db[start : start + length]
            speech = is_speech[start : start + length]
            coverage = float(speech.mean())
            if coverage < 0.90:
                continue
            steady = float(np.std(window))
            silence_ratio = float((window < quiet_gate).mean())
            score = coverage - 0.02 * steady - 0.5 * silence_ratio
            candidates.append((score, start, length, coverage, steady, silence_ratio))

    if not candidates:
        print("no window with 90% speech coverage; the recording may be continuous action")
        return 1

    candidates.sort(reverse=True)

    # Keep the winners apart from each other so the three options differ.
    chosen = []
    for candidate in candidates:
        start = candidate[1] * per_frame
        end = start + candidate[2] * per_frame
        if any(not (end < other[0] or start > other[1]) for other in chosen):
            continue
        chosen.append((start, end, candidate))
        if len(chosen) == 3:
            break

    print("")
    for index, (start, end, (score, _, length, coverage, steady, silence)) in enumerate(chosen, start=1):
        name = os.path.join(outdir, f"ref-candidate-{index}.wav")
        subprocess.run(
            [
                "ffmpeg", "-y", "-loglevel", "error",
                "-ss", f"{start:.2f}", "-t", f"{end - start:.2f}", "-i", source,
                "-ac", "1", "-ar", "24000", "-c:a", "pcm_s16le", name,
            ],
            check=True,
        )
        print(
            f"{index}. {start:7.2f} - {end:7.2f} s  ({end - start:.1f} s)  "
            f"speech {coverage * 100:.0f}%  steady {steady:.1f} dB  "
            f"pauses {silence * 100:.0f}%  -> {os.path.basename(name)}"
        )

    print("")
    print("Listen to all three, pick one, and write down its words exactly.")
    print("A wrong transcript makes the model skip or repeat words.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
