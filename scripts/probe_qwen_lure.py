"""Probes the Lure weights through qwen-tts, one sentence at a time.

Two things are being tested here, both discovered by reading the package rather
than guessing:

  mode xvec   clones from the clip alone (x_vector_only_mode=True), so no
              transcript is needed. Slightly less faithful than ICL, but it
              unblocks the whole pipeline.
  mode icl    clones from clip plus transcript. Needs the exact words.

And one thing is being fixed: the text is split into sentences and generated one
at a time, which is what the official engine does. A whole paragraph in a single
pass comes out flat, and flat is exactly the complaint.

    python probe_qwen_lure.py <xvec|icl> [out name] [temperature]

Audio is 24 kHz mono. Timing is per sentence and total, so the real time factor
of the whole course can be extrapolated instead of guessed.
"""

import os
import re
import sys
import time

import numpy as np
import soundfile as sf
import torch

MODEL = os.path.join(os.environ["LOCALAPPDATA"], "tts", "models", "lure")
REF = os.path.join(os.environ["LOCALAPPDATA"], "tts", "ref", "ref-hybrid-3pluslaugh.wav")

TEXT = (
    "Everybody asks how to install a mod. "
    "(laugh) Wrong question. "
    "(sigh) The question that actually decides whether you keep your mods is a different one."
)

# Only used in icl mode. Placeholder until the real transcript is supplied.
REF_TEXT = "This is a placeholder transcript used only to measure generation time."


def sentences(text):
    parts = re.split(r"(?<=[.!?])\s+", text.strip())
    return [part for part in parts if part]


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "xvec"
    out = sys.argv[2] if len(sys.argv) > 2 else f"probe-{mode}.wav"
    temperature = float(sys.argv[3]) if len(sys.argv) > 3 else 0.9

    from qwen_tts import Qwen3TTSModel

    print(f"mode     {mode}")
    print(f"temp     {temperature}")

    started = time.perf_counter()
    model = Qwen3TTSModel.from_pretrained(MODEL, device_map="cpu", dtype=torch.float32)
    print(f"loaded   {time.perf_counter() - started:.1f} s")

    pieces = []
    total_audio = 0.0
    total_generated = 0.0
    xvec = mode == "xvec"

    for sentence in sentences(TEXT):
        started = time.perf_counter()
        wavs, rate = model.generate_voice_clone(
            text=sentence,
            language="English",
            ref_audio=REF,
            ref_text=None if xvec else REF_TEXT,
            x_vector_only_mode=xvec,
            non_streaming_mode=True,
            temperature=temperature,
        )
        elapsed = time.perf_counter() - started
        audio = np.asarray(wavs[0], dtype=np.float32).squeeze()
        seconds = len(audio) / rate
        total_audio += seconds
        total_generated += elapsed
        pieces.append(audio)
        print(f"  {seconds:5.1f} s audio  {elapsed:5.1f} s gerado  | {sentence[:52]}")

    combined = np.concatenate(pieces)
    path = os.path.join(os.environ["LOCALAPPDATA"], "tts", "ref", out)
    sf.write(path, combined, rate)

    print("")
    print(f"audio total     {total_audio:.1f} s")
    print(f"gerado total    {total_generated:.1f} s")
    print(f"RTF             {total_generated / total_audio:.2f}")
    print(f"curso de 84 min {84 * total_generated / total_audio / 60:.1f} h")
    print(f"file            {path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
