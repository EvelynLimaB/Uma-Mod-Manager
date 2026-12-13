"""Generates the narrated course, one chapter at a time, with resume.

Every setting below was measured and is recorded in docs/narration/VOICE_PROFILE.md.
Nothing here is a preference.

    python narrate_chapters.py                 # all missing chapters
    python narrate_chapters.py --only 03       # one chapter
    python narrate_chapters.py --force         # regenerate even if done
    python narrate_chapters.py --dry-run       # say what would happen

Resume works on the hash of the script, not on the presence of the file: edit a chapter and it
regenerates; leave it alone and it is skipped. That matters because a full run is about eleven hours
of CPU on this machine, and eleven hours is easy to lose to a typo in a filename.

Tags: only (sigh) survives. This engine turns (chuckle) into a cough and ignores every laugh tag, so
any other parenthesised word is stripped before generation. A stray tag is not harmless noise; it is
a cough in the middle of an explanation.
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import time

import numpy as np
import soundfile as sf
import torch

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPTS = os.path.join(ROOT, "docs", "narration", "en")
AUDIO = os.path.join(SCRIPTS, "audio")
STATE = os.path.join(AUDIO, "state.json")

TTS = os.path.join(os.environ["LOCALAPPDATA"], "tts")
MODEL = os.path.join(TTS, "models", "lure")
REF = os.path.join(TTS, "ref", "ref-2-nolaugh.wav")
REF_TEXT = (
    "You don't ask me for anything. Not even affection. "
    "And I don't even need to give it to you."
)

SAMPLE_RATE = 24000
TEMPERATURE = 1.15
GAP = 0.30
TRIM_DB = -45.0
TEMPO = 1.06
LOUDNESS = "I=-16:TP=-1.5:LRA=11"

KEEP_TAG = re.compile(r"\(sigh\)", re.IGNORECASE)
ANY_TAG = re.compile(r"\([a-zA-Z ]+\)")

# Where a laugh goes, marked in the script as {{LAUGH}}. Not a parenthesised tag: this engine
# turns (chuckle) into a cough and ignores (laugh), and a marker it cannot mispronounce is safer
# than a tag it half understands. The asset is the real laugh, cut by hand from the source
# recording, normalised to -18 LUFS.
LAUGH_TOKEN = "{{LAUGH}}"
LAUGH_ASSET = os.path.join(os.environ["LOCALAPPDATA"], "tts", "podcast", "asset-riso.wav")


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(65536), b""):
            digest.update(block)
    return digest.hexdigest()


def sentences(text):
    """Splits on sentence ends, keeping only the sigh tag.

    Other tags are removed rather than trusted: the engine implements a partial vocabulary and
    invents sounds for the rest.
    """
    text = ANY_TAG.sub(lambda m: "(sigh)" if KEEP_TAG.fullmatch(m.group(0)) else " ", text)
    text = re.sub(r"[ \t]{2,}", " ", text)
    parts = re.split(r"(?<=[.!?])\s+", text.strip())
    return [part.strip() for part in parts if part.strip()]


def trim(audio, rate):
    frame = max(1, int(rate * 0.02))
    count = len(audio) // frame
    if not count:
        return audio
    shaped = audio[: count * frame].reshape(count, frame)
    rms = np.sqrt((shaped ** 2).mean(axis=1) + 1e-12)
    db = 20 * np.log10(rms + 1e-12)
    keep = np.where(db > TRIM_DB)[0]
    if not len(keep):
        return audio
    return shaped[keep[0] : keep[-1] + 1].reshape(-1)


def load_state():
    if os.path.exists(STATE):
        with open(STATE, encoding="utf-8") as handle:
            return json.load(handle)
    return {}


def save_state(state):
    os.makedirs(AUDIO, exist_ok=True)
    with open(STATE, "w", encoding="utf-8") as handle:
        json.dump(state, handle, indent=2, sort_keys=True)


def chapters():
    found = []
    for name in sorted(os.listdir(SCRIPTS)):
        match = re.fullmatch(r"cap-(\d+)\.txt", name)
        if match:
            found.append((match.group(1), os.path.join(SCRIPTS, name)))
    return found


def encode(wav_path, mp3_path):
    subprocess.run(
        [
            "ffmpeg", "-y", "-loglevel", "error", "-i", wav_path,
            "-af", f"atempo={TEMPO},loudnorm={LOUDNESS}",
            "-codec:a", "libmp3lame", "-q:a", "4", mp3_path,
        ],
        check=True,
    )


def narrate(number, script_path, model, state):
    with open(script_path, encoding="utf-8") as handle:
        text = handle.read()

    laugh = None
    if LAUGH_TOKEN in text:
        if not os.path.exists(LAUGH_ASSET):
            raise SystemExit(f"script asks for a laugh but the asset is missing: {LAUGH_ASSET}")
        laugh, laugh_rate = sf.read(LAUGH_ASSET, dtype="float32")
        if laugh_rate != SAMPLE_RATE:
            raise SystemExit(f"laugh asset is {laugh_rate} Hz, expected {SAMPLE_RATE}")

    pieces = []
    audio_seconds = 0.0
    generated = 0.0

    # The laugh token splits the chapter into parts; each part is generated as sentences and the
    # asset is dropped between them, with a breath of silence on both sides so it does not butt
    # against either neighbour.
    for part_index, part in enumerate(text.split(LAUGH_TOKEN)):
        if part_index > 0 and laugh is not None:
            pieces.append(np.zeros(int(SAMPLE_RATE * 0.12), dtype=np.float32))
            pieces.append(laugh)
            pieces.append(np.zeros(int(SAMPLE_RATE * 0.12), dtype=np.float32))
            audio_seconds += len(laugh) / SAMPLE_RATE + 0.24

        for sentence in sentences(part):
            started = time.perf_counter()
            wavs, rate = model.generate_voice_clone(
                text=sentence,
                language="English",
                ref_audio=REF,
                ref_text=REF_TEXT,
                x_vector_only_mode=False,
                non_streaming_mode=True,
                temperature=TEMPERATURE,
            )
            elapsed = time.perf_counter() - started
            audio = np.asarray(wavs[0], dtype=np.float32).squeeze()
            audio = trim(audio, rate)
            audio_seconds += len(audio) / rate
            generated += elapsed
            pieces.append(audio)
            pieces.append(np.zeros(int(rate * GAP), dtype=np.float32))
            print(
                f"  {len(audio) / rate:5.1f}s audio {elapsed:5.1f}s gerado | {sentence[:56]}",
                flush=True,
            )

    os.makedirs(AUDIO, exist_ok=True)
    wav_path = os.path.join(AUDIO, f"cap-{number}.wav")
    mp3_path = os.path.join(AUDIO, f"cap-{number}.mp3")
    sf.write(wav_path, np.concatenate(pieces), rate)
    encode(wav_path, mp3_path)
    os.remove(wav_path)

    state[number] = {
        "script_sha256": sha256(script_path),
        "audio_seconds": round(audio_seconds, 2),
        "generated_seconds": round(generated, 2),
        "rtf": round(generated / audio_seconds, 2) if audio_seconds else None,
        "mp3_bytes": os.path.getsize(mp3_path),
        "finished_at": time.strftime("%Y-%m-%d %H:%M:%S"),
    }
    save_state(state)

    print(
        f"  capitulo {number}: {audio_seconds / 60:.1f} min de audio, "
        f"RTF {state[number]['rtf']}, {state[number]['mp3_bytes'] / 1048576:.1f} MB",
        flush=True,
    )


def main() -> int:
    only = None
    force = False
    dry = False
    for index, argument in enumerate(sys.argv[1:]):
        if argument == "--only":
            only = sys.argv[index + 2].zfill(2)
        elif argument == "--force":
            force = True
        elif argument == "--dry-run":
            dry = True

    state = load_state()
    todo = []
    for number, path in chapters():
        if only and number != only:
            continue
        done = state.get(number, {}).get("script_sha256") == sha256(path)
        if done and not force:
            print(f"cap-{number}: pronto, pulando")
            continue
        todo.append((number, path))

    if not todo:
        print("nada a fazer")
        return 0

    total = len(todo)
    print(f"{total} capitulo(s) a gerar")
    if dry:
        for number, path in todo:
            print(f"  cap-{number}: {len(sentences(open(path, encoding='utf-8').read()))} frases")
        return 0

    from qwen_tts import Qwen3TTSModel

    started = time.perf_counter()
    model = Qwen3TTSModel.from_pretrained(MODEL, device_map="cpu", dtype=torch.float32)
    print(f"modelo carregado em {time.perf_counter() - started:.1f}s", flush=True)

    for position, (number, path) in enumerate(todo, start=1):
        print(f"[{position}/{total}] cap-{number}", flush=True)
        narrate(number, path, model, state)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
