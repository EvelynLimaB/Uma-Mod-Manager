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
| 2 | 7:11 – 7:20 | 9.0 s | 97% | 7.3 dB | 68% | 207 Hz | **chosen** — brightest delivery, contains a real laugh |
| 3 | 8:58 – 9:07 | 8.8 s | 94% | 6.4 dB | **74%** | 171 Hz | cleanest voicing, kept as the fallback |

Highest speech coverage was not the best clip: candidate 1 was the least voiced of
the three. Coverage measures "is somebody talking", voicing measures "is it speech
or breath" — and only the second one decides the register of the whole course.

Candidate 2 won over the cleanest one because the person who will listen to ninety
minutes of this preferred its delivery, and wanted the laugh available. Candidate 3
stays on disk as the fallback if the laugh in the reference starts leaking into the
narration.

Clips were normalised to -20 LUFS (`loudnorm`, true peak -1.5 dB) because the source
master sits about 22 dB below the usual level, and cloning from a quiet reference
carries that quietness into every generated file.

## Chosen clip

| | |
|---|---|
| file | `%LOCALAPPDATA%\tts\ref\ref-candidate-2-norm.wav` |
| length | 9.0 s |
| normalised | mean -19.3 dB, peak -1.5 dB |
| laugh | 6.5 s into the clip |
| transcript | supplied by the project owner, word for word |
| permission | personal use and study only, as recorded above |

Transcript, exactly as spoken, with the laugh where it lands (the words during the laugh
are part of the transcript, not a note about it):

```
You don't ask me for anything. Not even affection. And I don't even need to give it
to you. And you are (laugh) totally contempt.
```

Two things in there are deliberately ugly, because a transcript is not editing: "totally
contempt" is ungrammatical and stays as spoken, and the laugh sits *between* "you are"
and those words because that is where it happens. Fixing either one would make the
generated speech skip or repeat words, and the failure looks like a model defect rather
than a data error.

Lure requires the exact transcript of the reference clip. A transcript that does not
match makes the generated speech skip or repeat words, and the error is not obvious
from the output alone — it sounds like a stutter in the model, not a mistake in our
data.
