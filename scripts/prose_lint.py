"""Counts the structural markers that make documentation read as generated.

The reason this is a script and not a checklist in a wiki: the markers are ratios, and
ratios need numbers. "Feels like a machine wrote it" is unarguable; "labeled bullets are
31 percent of the prose" is a measurement.

The markers come from catalogues that document them, not from taste:

  Wikipedia WP:AISIGNS   negative parallelism, triads, copula avoidance, trailing
                         gerunds, era vocabulary, heading emoji
  Pangram 2026 corpus    markdown, era words, em dashes, bullets, triads
  Solmaz 2026 (n=18)     labeled bullets and "A, B, and C" lists separate generated
                         landing pages from pre-LLM READMEs with no overlap
  Google / Microsoft     sentences over 25 words, passive constructions

Usage:
    python prose_lint.py README.md [more files...]

Exit code is 0 always: this reports, it does not gate. Whether a marker is a problem
depends on the text -- a feature list is allowed to be a list.

Thresholds below are from the corpora, not invented here. They are a smell, not a proof.
"""

import re
import sys

ERA_WORDS = [
    "delve", "delves", "delving", "tapestry", "pivotal", "underscore", "underscores",
    "meticulously", "seamless", "seamlessly", "leverage", "leverages", "leveraging",
    "multifaceted", "robust", "comprehensive", "holistic", "testament", "landscape",
    "realm", "foster", "fosters", "showcase", "showcases", "elevate", "elevates",
    "crucial", "paramount", "vital", "game-changer", "cutting-edge", "state-of-the-art",
]

COPULA_AVOIDANCE = [
    "serves as", "stands as", "acts as a", "boasts", "offers a", "represents a",
    "functions as", "plays a role", "is designed to be",
]

VAGUE_CONNECTION = ["associated with", "in connection with", "connected to", "related to"]

CHAT_RESIDUE = [
    "certainly!", "i hope this helps", "it's important to note", "it is important to note",
    "in this section", "let's dive", "as we can see", "feel free to",
]

DISCLAIMERS = [
    "based on available information", "should be treated as", "results may vary",
    "while specific details", "to the best of our knowledge",
]

EMOJI = re.compile("[\u2600-\u27BF\uD83C-\uDBFF][\uDC00-\uDFFF\uFE0F]?")
SENTENCE_SPLIT = re.compile(r"(?<=[.!?])\s+")
TRIAD = re.compile(r"\b[\w-]+,\s+[\w-]+,\s+and\s+[\w-]+", re.IGNORECASE)
NEGATIVE_PARALLEL = re.compile(
    r"\bnot (?:only|just)\b[\s\S]{0,80}?\bbut (?:also)?\b|\brather than\b|\bisn't just\b",
    re.IGNORECASE,
)
TRAILING_GERUND = re.compile(r",\s+\w+ing\b[^.!?]*[.!?]")
LABELED_BULLET = re.compile(r"^\s*[-*]\s+\*\*[^*]+\*\*[.:]?\s")
HEADING = re.compile(r"^(#{1,6})\s+(.*)$")


def prose_lines(text):
    """Lines that carry narrative prose, not tables, code or pure lists."""
    out = []
    fenced = False
    for line in text.splitlines():
        if line.strip().startswith("```"):
            fenced = not fenced
            continue
        if fenced:
            continue
        if line.strip().startswith("|"):
            continue
        out.append(line)
    return out


def read_text(path):
    """Reads a text file whatever encoding it landed in.

    Windows tooling still emits UTF-16 with a BOM (PowerShell redirection does), and a
    linter that dies on that is a linter that gets removed from the pipeline.
    """
    with open(path, "rb") as handle:
        raw = handle.read()
    for encoding in ("utf-8-sig", "utf-8", "utf-16", "cp1252"):
        try:
            return raw.decode(encoding)
        except UnicodeDecodeError:
            continue
    return raw.decode("utf-8", errors="replace")


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2

    for path in sys.argv[1:]:
        try:
            text = read_text(path)
        except OSError as error:
            print(f"{path}: {error}")
            continue

        words = len(re.findall(r"\b[\w'-]+\b", text))
        lines = prose_lines(text)
        body = "\n".join(lines)

        sentences = [s.strip() for s in SENTENCE_SPLIT.split(body) if len(s.strip()) > 1]
        lengths = [len(re.findall(r"\b[\w'-]+\b", s)) for s in sentences]
        long_sentences = [n for n in lengths if n > 25]
        mean = sum(lengths) / len(lengths) if lengths else 0
        variance = (
            sum((n - mean) ** 2 for n in lengths) / len(lengths) if lengths else 0
        ) ** 0.5

        bullets = [l for l in lines if re.match(r"^\s*[-*]\s+", l)]
        labeled = [l for l in bullets if LABELED_BULLET.match(l)]

        headings = [HEADING.match(l) for l in text.splitlines()]
        emoji_headings = [
            m for m in headings if m and EMOJI.search(m.group(2))
        ]

        def hits(terms):
            low = text.lower()
            return sum(low.count(term) for term in terms)

        per_k = lambda n: (n * 1000.0 / words) if words else 0.0

        print(f"\n{path}")
        print(f"  words                 {words}")
        print(f"  sentences             {len(sentences)}")
        print(f"  mean length           {mean:.1f} words")
        print(f"  spread (stdev)        {variance:.1f}   (low spread reads flat)")
        print(f"  over 25 words         {len(long_sentences)}"
              f" ({len(long_sentences) * 100 // max(1, len(sentences))}%)")
        print(f"  bullets               {len(bullets)}")
        print(f"  labeled bullets       {len(labeled)}"
              f" ({len(labeled) * 100 // max(1, len(bullets))}% of bullets, flag over 30%)")
        print(f"  triads A, B, and C    {len(TRIAD.findall(body))}  ({per_k(len(TRIAD.findall(body))):.1f}/1k words)")
        print(f"  negative parallel     {len(NEGATIVE_PARALLEL.findall(body))}")
        print(f"  trailing gerunds      {len(TRAILING_GERUND.findall(body))}")
        print(f"  era vocabulary        {hits(ERA_WORDS)}")
        print(f"  copula avoidance      {hits(COPULA_AVOIDANCE)}")
        print(f"  vague connection      {hits(VAGUE_CONNECTION)}")
        print(f"  chat residue          {hits(CHAT_RESIDUE)}")
        print(f"  hedging disclaimers   {hits(DISCLAIMERS)}")
        print(f"  em dashes             {text.count(chr(0x2014))}")
        print(f"  emoji in headings     {len(emoji_headings)}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
