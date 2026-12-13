"""Narrates a plain-text speech script with Kokoro-82M, and measures itself.

This exists for the audio course in `docs/narration/`. It is not part of the mod
manager: nothing here touches a game folder.

    python narrate_kokoro.py <script.txt> [voice] [out.mp3]

Why Kokoro: Apache-2.0 weights, 82M parameters, ONNX-sized, and the only one of
the candidates that runs near real time on a six-core CPU with no CUDA. It is a
voice for testing the pipeline, not the final voice — Kokoro has no emotion
control, so it cannot be told to sound like a specific person.

The number that matters is printed at the end: real time factor, generation time
divided by audio time. Below 1.0 means faster than the audio it produces.
"""

import os
import subprocess
import sys
import time

import numpy as np
import soundfile as sf
from kokoro import KPipeline

SAMPLE_RATE = 24000


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2

    script = sys.argv[1]
    voice = sys.argv[2] if len(sys.argv) > 2 else "af_bella"
    mp3 = sys.argv[3] if len(sys.argv) > 3 else os.path.splitext(script)[0] + ".mp3"

    with open(script, encoding="utf-8") as handle:
        text = handle.read().strip()
    if not text:
        print("empty script")
        return 1

    # lang_code 'a' is American English. Kokoro splits long text itself.
    pipeline = KPipeline(lang_code="a")

    started = time.perf_counter()
    pieces = []
    for _, _, audio in pipeline(text, voice=voice, speed=1.0):
        if hasattr(audio, "numpy"):
            audio = audio.numpy()
        pieces.append(np.asarray(audio, dtype=np.float32))
    generated = time.perf_counter() - started

    if not pieces:
        print("no audio produced")
        return 1

    samples = np.concatenate(pieces)
    seconds = len(samples) / SAMPLE_RATE

    wav = os.path.splitext(mp3)[0] + ".wav"
    sf.write(wav, samples, SAMPLE_RATE)

    # Keep a consistent loudness between chapters: the course is listened to in
    # pieces, and a chapter that jumps 6 dB louder is genuinely unpleasant.
    encode = [
        "ffmpeg", "-y", "-loglevel", "error", "-i", wav,
        "-af", "loudnorm=I=-16:TP=-1.5:LRA=11",
        "-codec:a", "libmp3lame", "-q:a", "4", mp3,
    ]
    subprocess.run(encode, check=True)
    os.remove(wav)

    print(f"script   {script}")
    print(f"voice    {voice}")
    print(f"audio    {seconds:.1f} s ({seconds / 60:.1f} min)")
    print(f"generated {generated:.1f} s")
    print(f"RTF      {generated / seconds:.2f}")
    print(f"file     {mp3} ({os.path.getsize(mp3) / 1024 / 1024:.1f} MB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
