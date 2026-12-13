"""Probes the Lure weights through qwen-tts with sentence-level assembly that sounds right.

Three things changed after listening, and each one has a reason:

  gap       300 ms of silence between sentences. Concatenating raw generations butts the
            breath at the end of one sentence against the breath at the start of the next,
            which reads as panting. A pause is what makes a breath sound like a pause.
  trim      leading and trailing silence removed per sentence before the gap is added,
            so the gap is the same everywhere instead of the sum of two variable tails.
  strip     optional removal of (tag) markers. In this engine the tags come out as breaths
            rather than as the sound they name, so by default they make the problem worse.

    python probe_qwen_lure.py <xvec|icl> [out] [temperature] [gap seconds] [strip]

LURE_REF selects the reference clip. ICL mode needs LURE_REF_TEXT.
"""

import os
import re
import sys
import time

import numpy as np
import soundfile as sf
import torch

MODEL = os.path.join(os.environ["LOCALAPPDATA"], "tts", "models", "lure")
REF = os.environ.get(
    "LURE_REF",
    os.path.join(os.environ["LOCALAPPDATA"], "tts", "ref", "ref-candidate-2-norm.wav"),
)
REF_TEXT = os.environ.get("LURE_REF_TEXT", "")

TEXT = os.environ.get(
    "LURE_TEXT",
    (
        "Everybody asks how to install a mod. "
        "(laugh) Wrong question. "
        "(sigh) The question that actually decides whether you keep your mods is a different one."
    ),
)

TRIM_DB = -45.0


def sentences(text, strip_tags):
    if strip_tags:
        text = re.sub(r"\([a-z ]+\)", " ", text)
        text = re.sub(r"\s{2,}", " ", text)
    parts = re.split(r"(?<=[.!?])\s+", text.strip())
    return [part.strip() for part in parts if part.strip()]


def trim(audio, rate):
    frame = max(1, int(rate * 0.02))
    count = len(audio) // frame
    if not count:
        return audio
    reshaped = audio[: count * frame].reshape(count, frame)
    rms = np.sqrt((reshaped ** 2).mean(axis=1) + 1e-12)
    db = 20 * np.log10(rms + 1e-12)
    keep = np.where(db > TRIM_DB)[0]
    if not len(keep):
        return audio
    return reshaped[keep[0] : keep[-1] + 1].reshape(-1)


def main() -> int:
    mode = sys.argv[1] if len(sys.argv) > 1 else "xvec"
    out = sys.argv[2] if len(sys.argv) > 2 else f"probe-{mode}.wav"
    temperature = float(sys.argv[3]) if len(sys.argv) > 3 else 1.15
    gap = float(sys.argv[4]) if len(sys.argv) > 4 else 0.3
    strip_tags = (sys.argv[5] if len(sys.argv) > 5 else "strip") == "strip"

    from qwen_tts import Qwen3TTSModel

    print(f"mode     {mode}")
    print(f"ref      {os.path.basename(REF)}")
    print(f"temp     {temperature}  gap {gap}s  strip tags {strip_tags}")

    model = Qwen3TTSModel.from_pretrained(MODEL, device_map="cpu", dtype=torch.float32)

    pieces = []
    total_audio = 0.0
    total_generated = 0.0
    xvec = mode == "xvec"

    for sentence in sentences(TEXT, strip_tags):
        started = time.perf_counter()
        wavs, rate = model.generate_voice_clone(
            text=sentence,
            language="English",
            ref_audio=REF,
            ref_text=None if xvec else (REF_TEXT or None),
            x_vector_only_mode=xvec,
            non_streaming_mode=True,
            temperature=temperature,
        )
        elapsed = time.perf_counter() - started
        audio = np.asarray(wavs[0], dtype=np.float32).squeeze()
        audio = trim(audio, rate)
        seconds = len(audio) / rate
        total_audio += seconds
        total_generated += elapsed
        pieces.append(audio)
        pieces.append(np.zeros(int(rate * gap), dtype=np.float32))
        print(f"  {seconds:5.1f} s audio  {elapsed:5.1f} s gerado  | {sentence[:50]}")

    combined = np.concatenate(pieces)
    path = os.path.join(os.environ["LOCALAPPDATA"], "tts", "ref", out)
    sf.write(path, combined, rate)

    print("")
    print(f"audio    {total_audio:.1f} s + {gap}s x {len(pieces) // 2} gaps")
    print(f"RTF      {total_generated / total_audio:.2f}")
    print(f"curso    {84 * total_generated / total_audio / 60:.1f} h")
    print(f"file     {path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
