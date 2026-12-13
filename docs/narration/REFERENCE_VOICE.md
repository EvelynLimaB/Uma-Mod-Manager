# Reference voice for the narration

The audio course in `docs/narration/` is narrated by cloning a reference clip. This
file records where that voice came from and what it is allowed to be used for, so
that the answer to "who said this, and with what permission" is in the repository
and not in someone's memory.

## Permission

| | |
|---|---|
| Voice | an ASMR artist, who granted permission directly to the project owner |
| Scope granted | **personal use and study only** |
| Wording, as reported | permission to use her voice for this, on the condition that it stays personal use and study |
| Stored where | the message where she grants it, kept by the project owner with its date |

What that authorises, in practice:

- cloning the voice locally, for narration the owner listens to;
- keeping the generated audio on this machine.

What it does **not** authorise:

- publishing the narration anywhere (YouTube, streaming, podcast, social);
- sharing the generated audio files, in whole or in part;
- monetising it, directly or indirectly;
- producing speech that sounds like she said something she did not say.

If the scope ever changes, this file changes first, and the generated audio is
regenerated or deleted.

## Source recording

| | |
|---|---|
| file | `pranking your sugar mommy.wav` |
| duration | 14 min 15 s |
| format | 44.1 kHz, mono, 16-bit PCM |
| typical peak | **-22.4 dBFS** (quiet master) |
| pause floor | **-81.9 dBFS** — clean, no music, no room tone worth cloning |

The clean floor matters: Lure copies the microphone and the room of the reference,
so a clip with background music would have produced 84 minutes of narrated course
with that music underneath.

## Candidate clips

Cut by `scripts/pick_reference_clip.py`, which scores windows of 8-12 s on speech
coverage, loudness steadiness and pause silence. Voicing was then measured by
`scripts/measure_voice.py`: a whisper has no pitch, and Lure clones the register as
well as the timbre, so a whispered reference makes a whispered course.

| # | position in source | length | speech | steady | voicing | pitch | verdict |
|---|---|---|---|---|---|---|---|
| 1 | 8:38 – 8:46 | 8.5 s | 97% | 5.4 dB | **48%** | 173 Hz | soft, near whisper — rejected |
| 2 | 7:11 – 7:20 | 9.0 s | 97% | 7.3 dB | 68% | 207 Hz | alternate |
| 3 | 8:58 – 9:07 | 8.8 s | 94% | 6.4 dB | **74%** | 171 Hz | **chosen** |

Highest speech coverage was not the best clip: candidate 1 was the least voiced of
the three. Coverage measures "is somebody talking", voicing measures "is it speech
or breath" — and only the second one decides the register of the whole course.

Clips were normalised to -20 LUFS (`loudnorm`, true peak -1.5 dB) because the source
master sits about 22 dB below the usual level, and cloning from a quiet reference
carries that quietness into every generated file.

## Chosen clip

| | |
|---|---|
| file | `%LOCALAPPDATA%\tts\ref\ref-candidate-3-norm.wav` |
| length | 8.8 s |
| normalised | mean -17.2 dB, peak -1.6 dB |
| transcript | **pending** — supplied by the project owner, word for word |

Lure requires the exact transcript of the reference clip. A transcript that does not
match makes the generated speech skip or repeat words, and the error is not obvious
from the output alone — it sounds like a stutter in the model, not a mistake in our
data.
