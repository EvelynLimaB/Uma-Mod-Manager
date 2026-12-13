# Voice profile for the narration

Everything below was measured on this machine, in December 2026. If a number here disagrees with a
newer run, the newer run wins and this file is wrong. Nothing in the pipeline should be tuned by
feel: each line exists because a test failed or succeeded loudly enough to be recorded.

## The chain

```
docs/narration/en/cap-NN.txt        speech script, one file per chapter
        |
        v  qwen-tts + Lure weights, ICL mode, sentence by sentence
   24 kHz mono audio, 300 ms of silence between sentences
        |
        v  ffmpeg: loudnorm I=-16, atempo=1.06, libmp3lame
   docs/narration/en/audio/cap-NN.mp3
```

## Engine

| | |
|---|---|
| weights | `Tesslate/Lure-TTS-0.6B`, Apache-2.0, 2.34 GB |
| runtime | Python 3.12 venv, `torch 2.15.0+cpu`, `qwen-tts 0.1.1` |
| the official engine | `lure-tts` C++ backend **does not build**: the repository lists 13 sources under `backends/cpp/src/models/qwen3_tts/` and ships none of them. No submodules, no tags, 4 commits |
| consequence | the free-text direction (`instruct`) is unavailable, because `qwen-tts` disables it for 0.6B checkpoints. Tone must come from the reference and the script |

## Reference voice

| | |
|---|---|
| clip | `ref-2-nolaugh.wav`, 6.15 s, cut from candidate 2 before the laugh |
| transcript | `You don't ask me for anything. Not even affection. And I don't even need to give it to you.` |
| normalisation | -20 LUFS, true peak -1.5 dB (source master sat 22 dB low) |
| cut at 6.15 s | because the laugh is co-articulated with the word "totally": cutting the laugh takes the word with it. Cutting earlier keeps both clean and drops the laugh |
| source | permission on record in `REFERENCE_VOICE.md`, personal use only |

## Settings that were measured

| setting | value | why this value |
|---|---|---|
| mode | **ICL** | `xvec` clones only the speaker embedding. ICL carries prosody, and the difference was audible: xvec sounded like reading, ICL like explaining |
| temperature | 1.15 | 0.9 was flat; the difference was not subtle |
| sentence gap | 0.30 s | without a gap, the breath at the end of one sentence butted against the breath at the start of the next and the result sounded like panting |
| trailing silence | trimmed per sentence | so the gap is the same everywhere instead of the sum of two variable tails |
| speed | +6% (`atempo=1.06`) | reads as energy. Pitch is preserved, so it does not sound like a chipmunk |
| loudness | `loudnorm I=-16` | chapters are heard one at a time; a chapter 6 dB louder than the previous one is unpleasant |
| threads | 6 (`OMP_NUM_THREADS`) | the CPU has 6 cores and no SMT |

## Tag vocabulary: what actually happens

Tested one tag at a time, in short sentences, on the same voice.

| tag | result |
|---|---|
| `(sigh)` | **sighs** — the only tag confirmed to do what it says |
| `(giggle)` | nothing |
| `(laugh)` | nothing, or a breath |
| `(chuckle)` | a **cough** |
| `(nervous laugh)` | "uhum" |
| `(snort)` | not tested |

So: **no laugh tag works in this engine.** An earlier attempt to get a laugh produced two deep
breaths, then a cough, then silence — each on a different tag. The vocabulary is partial and nothing
in the engine's documentation says so.

Two consequences, and they matter more than the tag table:

1. A stray tag is not harmless. `(chuckle)` inserts a cough into an explanation about journals.
   The script may therefore contain **only `(sigh)`**, nothing else in parentheses.
2. Humour has to come from the writing: short sentences, direct address, a rhetorical question, a
   repetition that lands. That was always the stronger lever — the tags were a shortcut that does
   not exist here.

## Laughs: an asset, not a tag

Since no tag produces laughter, the laugh in the audio is a **real recording of the same voice**,
cut by hand and spliced in by our code.

| | |
|---|---|
| source | `PODCAST HALLOWEEN.wav`, 12:24.5 |
| cut | the owner's own selection in Audacity, exported as `Documents\Audacity4\laugh.wav`, 1.41 s |
| processed | noise reduction, -18 LUFS, true peak -1.5 dB, 24 kHz mono |
| chosen over automation | a detector written for this found 22 candidates and zero laughs; its own known-positive (the 6.5 s laugh in the ASMR recording) never ranked. The instrument was wrong, not the audio |
| marker in the script | `{{LAUGH}}` |
| why a marker | tags are half understood by this engine; a marker in double braces is read by our code and never reaches the model |
| placement | 120 ms of silence on each side, so the laugh does not butt against either neighbour |

The transcript of the reference clip proves the pattern: a laugh that overlaps speech cannot be
separated by cutting, because the two sounds are one signal. A laugh between phrases can.

The real laugh from the source recording is co-articulated with a word, so it cannot be spliced in
cleanly. A scan of the full 14-minute recording for laugh-like regions (voiced plus 3.5-9 Hz
amplitude modulation) produced five candidates in `scripts/find_laughs.py`; if one of them is a laugh
without speech over it, it becomes an asset to splice at scripted points.

## Speed, measured

| configuration | RTF | whole course (84 min) |
|---|---|---|
| xvec, temp 0.9 | 6.44 | ~9.0 h |
| ICL, temp 1.15, gap 0.30 | 8.06 | ~11.3 h |
| Kokoro (different voice entirely) | 0.37 | ~31 min |

Machine: Ryzen 5 3500X, 6 cores, 15.9 GB RAM, no CUDA (Radeon RX 5700 is RDNA1; ROCm on Windows does
not support it). Loading the model costs about 9 s, so one process should generate every chapter in
a single run rather than one process per chapter.

## What is still open

- Does `(giggle)` sound like the same person laughing? Confirmed to fire, not confirmed to be in
  character.
- The last third of the flow: ICL fixed the "interested" problem, and the remaining lever is the
  script itself — shorter sentences, direct address, fewer subordinate clauses.
- No sample has been generated from a chapter longer than three sentences yet.
