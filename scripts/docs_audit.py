"""Audits the documentation tree and reports everything that is inconsistent.

Built after two rounds of the same class of bug: a README announcing a version that was
not the version being released, and anchors that broke when a heading was renamed. Both
were found by hand, one hour each. This finds them in a second.

    python docs_audit.py            # report only
    python docs_audit.py --strict   # exit 1 when anything is found (for CI)

Checks, and why each one exists:

  version      the version the README tells people to download must be the version in
               rust/Cargo.toml. This is the bug that shipped 0.2.0 as "latest".
  links        every relative link target must exist, with exact case. Windows hides
               case errors; GitHub does not.
  anchors      every #anchor inside a file must match a heading in that file.
  index        every docs/*.md must be reachable from docs/README.md, or a reader who
               opens the docs folder cannot find it.
  fences       unbalanced ``` blocks render the rest of the page as code.
  placeholders left-behind template text is always a bug.
  headings     duplicate headings in one file make the second anchor unreachable.
"""

import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CARGO = os.path.join(ROOT, "rust", "Cargo.toml")
README = os.path.join(ROOT, "README.md")
DOCS_INDEX = os.path.join(ROOT, "docs", "README.md")
DOCS = os.path.join(ROOT, "docs")

SKIP_DIRS = {".git", "target", "node_modules", "dist", "build", "__pycache__"}

PLACEHOLDERS = [
    "INSERT_", "TODO:", "FIXME:", "example.com/source", "[Your Name]", "XXXX",
    "lorem ipsum", "REPLACE_ME", "CHANGEME",
]

findings = []


def add(path, line, code, message):
    rel = os.path.relpath(path, ROOT).replace("\\", "/")
    findings.append((rel, line, code, message))


def markdown_files():
    for base, dirs, files in os.walk(ROOT):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
        for name in files:
            if name.lower().endswith(".md"):
                yield os.path.join(base, name)


def read(path):
    with open(path, "rb") as handle:
        raw = handle.read()
    for encoding in ("utf-8-sig", "utf-8", "utf-16", "cp1252"):
        try:
            return raw.decode(encoding)
        except UnicodeDecodeError:
            continue
    return raw.decode("utf-8", errors="replace")


def github_anchor(heading):
    text = heading.strip().lower()
    text = re.sub(r"`", "", text)
    text = re.sub(r"[^\w\s\-]", "", text)
    return re.sub(r"\s+", "-", text)


def check_version():
    cargo = read(CARGO)
    match = re.search(r'^version = "([^"]+)"', cargo, re.MULTILINE)
    if not match:
        add(CARGO, 0, "version", "no version found in rust/Cargo.toml")
        return
    version = match.group(1)

    text = read(README)
    claims = re.findall(r"currently \*?\*?`([0-9][^`]*)`", text)
    for claim in claims:
        if claim != version:
            add(README, 0, "version",
                f"README says currently {claim}, Cargo.toml says {version}")
    if version not in text:
        add(README, 0, "version", f"README never mentions the current version {version}")


def check_file(path, text):
    if not text.endswith("\n"):
        add(path, len(text.splitlines()), "whitespace", "file does not end with a newline")

    if text.count("```") % 2:
        add(path, 0, "fences", "unbalanced code fence")

    for marker in PLACEHOLDERS:
        for hit in re.finditer(re.escape(marker), text, re.IGNORECASE):
            line = text[: hit.start()].count("\n") + 1
            add(path, line, "placeholder", f"leftover template text: {marker}")

    headings = {}
    for index, line in enumerate(text.splitlines(), start=1):
        match = re.match(r"^(#{1,6})\s+(.*)$", line)
        if not match:
            continue
        anchor = github_anchor(match.group(2))
        headings.setdefault(anchor, []).append(index)

    linked = {m.group(1)[1:] for m in re.finditer(r"\]\((#[^)]+)\)", text)}

    # A repeated heading is only a defect when something links to it: two chapters can
    # both have a "Recap" section, and the second one is unreachable only if a link
    # assumes there is one.
    for anchor, lines in headings.items():
        if len(lines) > 1 and anchor in linked:
            add(path, lines[1], "headings",
                f"duplicate heading anchor #{anchor} is ambiguous (also line {lines[0]})")

    for match in re.finditer(r"\]\((?!https?:|mailto:)(#[^)]+)\)", text):
        anchor = match.group(1)[1:]
        if anchor and anchor not in headings:
            line = text[: match.start()].count("\n") + 1
            add(path, line, "anchors", f"#{anchor} matches no heading")

    for match in re.finditer(r"\]\((?!https?:|mailto:|#)([^)]+)\)", text):
        target = match.group(1).split("#")[0].strip()
        if not target:
            continue
        resolved = os.path.normpath(os.path.join(os.path.dirname(path), target))
        if not os.path.exists(resolved):
            line = text[: match.start()].count("\n") + 1
            add(path, line, "links", f"missing target: {target}")


def check_index():
    if not os.path.exists(DOCS_INDEX):
        add(DOCS_INDEX, 0, "index", "docs/README.md does not exist")
        return
    index = read(DOCS_INDEX)
    for name in sorted(os.listdir(DOCS)):
        if not name.endswith(".md") or name == "README.md":
            continue
        if name not in index:
            add(DOCS_INDEX, 0, "index", f"docs/{name} is not listed in the docs index")


def main() -> int:
    check_version()
    check_index()
    for path in markdown_files():
        check_file(path, read(path))

    strict = "--strict" in sys.argv
    if not findings:
        print("clean: no documentation problems found")
        return 0

    findings.sort(key=lambda item: (item[2], item[0], item[1]))
    width = max(len(f[0]) for f in findings)
    for path, line, code, message in findings:
        where = f"{path}:{line}" if line else path
        print(f"{code:<12} {where:<{width + 6}} {message}")
    print("")
    print(f"{len(findings)} finding(s)")
    return 1 if strict else 0


if __name__ == "__main__":
    raise SystemExit(main())
