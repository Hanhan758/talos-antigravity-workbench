#!/usr/bin/env python3
"""Observe a fresh, sanitized workbench status after a packaged desktop launch."""
import argparse
import json
import os
import time
from pathlib import Path


def report(message):
    print(message, flush=True)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write(message + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("status", type=Path)
    parser.add_argument("--after", required=True, type=Path, help="File timestamp immediately before desktop launch")
    args = parser.parse_args()
    start = args.after.stat().st_mtime
    deadline = time.monotonic() + 120
    connected = False
    last = "no fresh status"
    while time.monotonic() < deadline:
        time.sleep(1)
        try:
            if args.status.stat().st_mtime < start:
                continue
            status = json.loads(args.status.read_text(encoding="utf-8-sig"))
        except (OSError, ValueError):
            continue
        pages = status.get("pages") or 0
        appearance = status.get("appearance") or {}
        panel = status.get("panel") or {}
        style = appearance.get("styleMounted") is True
        settings = appearance.get("settingsInjected") is True
        composer = panel.get("mounted") is True
        last = (f"phase={status.get('phase')}, local pages={pages}, workbench stylesheet={style}, "
                f"settings controls={settings}, composer controls={composer}, labels={status.get('labelsFound', 0)}")
        if pages > 0:
            connected = True
            if style or settings or composer:
                report("Verified workbench UI in the official desktop renderer. " + last)
                return 0
        if status.get("phase") in ("closed", "app-failed", "launch-failed"):
            break
    report(("Connected to the desktop renderer, but no workbench UI mount was observed. " if connected else
            "No local desktop renderer connection was observed. ") + last)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
