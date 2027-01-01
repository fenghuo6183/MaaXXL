"""Check MaaXXL's startup paths, Markdown index and local inline links."""

import posixpath
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
HUB = "docs/agents/"
INDEX = HUB + "README.md"
GUIDE = "docs/AGENT_DEVELOPMENT_GUIDELINES.md"
IMPORTS = {"CLAUDE.md", "GEMINI.md"}
ENTRIES = IMPORTS | {
    "AGENTS.md",
    "README.md",
    ".clinerules/00-maaxxl.md",
    ".github/copilot-instructions.md",
}


def local_links(source, text):
    # Examples can contain PowerShell casts such as [int](Read-Host ...).
    prose = re.sub(r"(?ms)^```[^\n]*\n.*?^```[ \t]*$", "", text)
    for href in re.findall(r"\[[^\]\n]*\]\(([^)\n]+)\)", prose):
        url = urlsplit(href)
        if url.scheme or url.netloc or not url.path:
            continue
        yield posixpath.normpath(posixpath.join(posixpath.dirname(source), unquote(url.path)))


def main():
    raw = subprocess.check_output(["git", "ls-files", "-z", "--cached"], cwd=ROOT)
    files = set(raw.decode("utf-8").rstrip("\0").split("\0"))
    docs = {name for name in files if name.lower().endswith((".md", ".markdown", ".mdx"))}
    required = ENTRIES | {GUIDE, INDEX, HUB + "CHECKLIST.md", HUB + "TEAM.md"}
    errors = [f"Missing required file: {name}" for name in sorted(required - docs)]
    indexed = set()
    count = 0
    for name in sorted(docs):
        if not name.startswith(HUB) and name not in ENTRIES and name != GUIDE:
            errors.append(f"Move project documentation into {HUB}: {name}")
        path = ROOT / name
        if not path.is_file() or not (text := path.read_text(encoding="utf-8-sig").strip()):
            errors.append(f"Missing or empty document: {name}")
            continue
        links = list(local_links(name, text))
        if name in IMPORTS:
            if "@" + INDEX not in text.splitlines():
                errors.append(f"{name}: missing import of {INDEX}")
        elif name in ENTRIES and INDEX not in links:
            errors.append(f"{name}: missing link to {INDEX}")
        if name == INDEX:
            indexed.update(links)
        for target in links:
            count += 1
            if target not in files or not (ROOT / target).is_file():
                errors.append(f"{name}: broken local link to {target}")

    for missing in sorted(docs - indexed - {INDEX}):
        errors.append(f"{INDEX}: add a link to {missing}")
    if errors:
        sys.exit("\n".join(errors))
    print(f"OK: {len(ENTRIES)} entries, {len(docs)} tracked documents, {count} local links.")


if __name__ == "__main__":
    main()
