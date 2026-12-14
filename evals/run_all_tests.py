#!/usr/bin/env python3
"""pstack Prove-It-Works full regression suite for `talos-antigravity-workbench` skill layer."""
from __future__ import annotations

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
GATE = ROOT / "infrastructure" / "qa" / "workbench_skill_gate.py"
TRIGGERS = ROOT / "evals" / "trigger-cases.json"


def _run(cmd: list[str], cwd: pathlib.Path = ROOT) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=str(cwd), capture_output=True, text=True, check=False)


def test_workbench_skill_gate_audit() -> tuple[bool, str]:
    p = _run([sys.executable, str(GATE), "--json"])
    if p.returncode != 0:
        return False, f"workbench_skill_gate failed: {p.stdout} {p.stderr}"
    rep = json.loads(p.stdout)
    if not rep.get("passed"):
        return False, f"Gate errors: {rep.get('errors')}"
    return (
        True,
        f"entrypoints={rep['checked_entrypoints']}, md_files={rep['markdown_files']}, path_leaks={rep['path_leaks']}",
    )


def test_trigger_cases_balance() -> tuple[bool, str]:
    if not TRIGGERS.is_file():
        return False, "Missing evals/trigger-cases.json"
    payload = json.loads(TRIGGERS.read_text(encoding="utf-8"))
    cases = payload.get("cases", [])
    pos = sum(1 for c in cases if c.get("expected_trigger") is True)
    neg = sum(1 for c in cases if c.get("expected_trigger") is False)
    if pos < 5 or neg < 5:
        return False, f"Unbalanced trigger cases: pos={pos}, neg={neg}"
    return True, f"balanced trigger suite ({pos} positive / {neg} negative)"


def test_negative_gate_interceptions() -> tuple[bool, str]:
    base_skill = (ROOT / "SKILL.md").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="agw_skill_gate_") as tmp:
        tdir = pathlib.Path(tmp)
        # Symlink README.md and domain/ so relative links resolve during negative synthetic checks
        (tdir / "README.md").write_text("# Stub\n", encoding="utf-8")
        (tdir / "domain" / "01-install-verify-lifecycle").mkdir(parents=True)
        (tdir / "domain" / "01-install-verify-lifecycle" / "README.md").write_text("# Stub\n", encoding="utf-8")

        # 1. Negative: removing disable-model-invocation: true must BLOCK
        no_guard = tdir / "SKILL_no_guard.md"
        no_guard.write_text(base_skill.replace("disable-model-invocation: true\n", ""), encoding="utf-8")
        if _run([sys.executable, str(GATE), "--check-skill-md", str(no_guard)]).returncode == 0:
            return False, "Gate failed to block removal of `disable-model-invocation: true`"

        # 2. Negative: injecting a local user home absolute path must BLOCK
        leaked_path = "/".join(["", "Users", "demo_owner", "Applications", "Antigravity.app"])
        with_leak = tdir / "SKILL_leak.md"
        with_leak.write_text(base_skill + f"\nBad path: `{leaked_path}`\n", encoding="utf-8")
        if _run([sys.executable, str(GATE), "--check-skill-md", str(with_leak)]).returncode == 0:
            return False, "Gate failed to block local user home absolute path leak"

        # 3. Negative: broken relative Markdown link must BLOCK
        broken_md = tdir / "SKILL_broken.md"
        broken_md.write_text(base_skill + "\nSee [missing](domain/MISSING.md).\n", encoding="utf-8")
        if _run([sys.executable, str(GATE), "--check-skill-md", str(broken_md)]).returncode == 0:
            return False, "Gate failed to block broken relative Markdown link"

    return True, "3/3 negative gates (missing invocation guard, home path leak, broken link) blocked"


def test_existing_product_npm_test() -> tuple[bool, str]:
    npm_bin = shutil.which("npm")
    if not npm_bin:
        return False, "npm binary not found in PATH"
    p = _run([npm_bin, "test"])
    if p.returncode != 0:
        return False, f"`npm test` failed (rc={p.returncode}):\n{p.stdout}\n{p.stderr}"
    return True, "product `npm test` (smoke + enhancements + windows + native-ui) 100% green"


def main() -> int:
    if not os.access(GATE, os.X_OK):
        os.chmod(GATE, 0o755)

    t0 = time.monotonic()
    suites = [
        ("workbench_skill_gate read-only repo & SKILL.md audit", test_workbench_skill_gate_audit),
        ("trigger-cases.json positive/negative balance", test_trigger_cases_balance),
        ("workbench_skill_gate negative synthetic interceptions", test_negative_gate_interceptions),
        ("product suite `npm test` regression check", test_existing_product_npm_test),
    ]
    passed = 0
    for title, fn in suites:
        st = time.monotonic()
        ok, detail = fn()
        dt = time.monotonic() - st
        print(f"[{'PASS' if ok else 'FAIL'}] {title} ({dt:.2f}s) — {detail}")
        if ok:
            passed += 1
    print(f"\nSummary: {passed}/{len(suites)} suites passed in {time.monotonic() - t0:.2f}s")
    return 0 if passed == len(suites) else 1


if __name__ == "__main__":
    sys.exit(main())
