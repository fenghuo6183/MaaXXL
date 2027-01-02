"""Validate the shared agent development journal.

The journal is Markdown for people and uses a fixed table schema so this checker
can catch missing fields and unmatched BEGIN/END records before delivery.
"""

from __future__ import annotations

import argparse
from datetime import datetime
from pathlib import Path
import re
import sys

AGENTS = {"Codex", "DeepSeek"}
EVENTS = {"BEGIN", "END"}
STATUSES = {"started", "done", "blocked", "skipped"}
TIMESTAMP_FORMAT = "%Y-%m-%dT%H:%M:%SZ"
TABLE_COLUMNS = 8
STEP_PATTERN = re.compile(r"S\d+$")


def parse_row(line: str) -> list[str] | None:
    stripped = line.strip()
    if not (stripped.startswith("|") and stripped.endswith("|")):
        return None
    cells = [cell.strip() for cell in stripped[1:-1].split("|")]
    if len(cells) != TABLE_COLUMNS:
        return []
    return cells


def validate(path: Path, strict: bool) -> list[str]:
    errors: list[str] = []
    lines = path.read_text(encoding="utf-8").splitlines()
    current_agent: str | None = None
    seen_agents: set[str] = set()
    open_steps: dict[tuple[str, str, str], int] = {}
    last_time: dict[str, datetime] = {}

    for number, line in enumerate(lines, 1):
        heading = line.strip()
        if heading in {"## Codex", "## DeepSeek"}:
            current_agent = heading[3:]
            seen_agents.add(current_agent)
            continue
        row = parse_row(line)
        if row is None or not row or row[0] in {"Time (UTC)", "---"}:
            continue
        if current_agent is None:
            continue
        if len(row) != TABLE_COLUMNS:
            errors.append(f"line {number}: expected {TABLE_COLUMNS} table cells")
            continue

        timestamp, agent, session, event, step, action, status, evidence = row
        if agent != current_agent:
            errors.append(f"line {number}: agent {agent!r} is outside its matching section")
        if agent not in AGENTS:
            errors.append(f"line {number}: unsupported agent {agent!r}")
        try:
            parsed_time = datetime.strptime(timestamp, TIMESTAMP_FORMAT)
        except ValueError:
            errors.append(f"line {number}: timestamp is not UTC RFC 3339 seconds format")
            parsed_time = None
        if parsed_time is not None:
            previous = last_time.get(agent)
            if previous is not None and parsed_time < previous:
                errors.append(f"line {number}: timestamp goes backwards for {agent}")
            last_time[agent] = parsed_time
        if not session:
            errors.append(f"line {number}: session is empty")
        if not STEP_PATTERN.fullmatch(step):
            errors.append(f"line {number}: step must look like S01")
        if not action:
            errors.append(f"line {number}: action is empty")
        if not evidence:
            errors.append(f"line {number}: files/evidence is empty")
        if event not in EVENTS:
            errors.append(f"line {number}: unsupported event {event!r}")
            continue
        if status not in STATUSES:
            errors.append(f"line {number}: unsupported status {status!r}")
        key = (agent, session, step)
        if event == "BEGIN":
            if status != "started":
                errors.append(f"line {number}: BEGIN must use status started")
            if key in open_steps:
                errors.append(f"line {number}: duplicate open BEGIN for {agent}/{session}/{step}")
            else:
                open_steps[key] = number
        else:
            if status == "started":
                errors.append(f"line {number}: END cannot use status started")
            if key not in open_steps:
                errors.append(f"line {number}: END has no matching BEGIN for {agent}/{session}/{step}")
            else:
                del open_steps[key]

    if not {"Codex", "DeepSeek"}.issubset(seen_agents):
        errors.append("missing Codex or DeepSeek section")
    if strict and open_steps:
        for agent, session, step in sorted(open_steps):
            errors.append(f"open BEGIN remains for {agent}/{session}/{step}")
    elif open_steps:
        print(f"OPEN BEGIN records allowed without --strict: {len(open_steps)}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--path", type=Path, default=Path("docs/AGENT_DEVELOPMENT_LOG.md"))
    parser.add_argument("--strict", action="store_true", help="fail when any BEGIN lacks an END")
    args = parser.parse_args()
    if not args.path.is_file():
        print(f"ERROR: log not found: {args.path}", file=sys.stderr)
        return 2
    errors = validate(args.path, args.strict)
    if errors:
        for error in errors:
            print(f"ERROR: {error}", file=sys.stderr)
        return 1
    print(f"OK: {args.path} has valid agent log records")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
