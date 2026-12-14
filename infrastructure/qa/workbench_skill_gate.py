#!/usr/bin/env python3
"""workbench_skill_gate.py — Read-only pstack skill & entrypoint integrity gate
for `talos-antigravity-workbench`.

Standard library only (Python 3.10+). Zero mutations to product source or app bundles.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from typing import Any

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]

LOCAL_ABS_PATH_RE = re.compile(
    r"/(?:Users|home)/[A-Za-z0-9._-]+/"
    + r"|"
    + r"\b[A-Za-z]:\\"
    + r"Users\\[^\\\s]+\\"
)
FENCED_CODE_RE = re.compile(r"```.*?```|~~~.*?~~~", re.S)
MD_LINK_RE = re.compile(r"(?<!!)\[[^\]]+\]\(([^)\s]+)\)")

REQUIRED_REPO_ENTRYPOINTS = (
    "SKILL.md",
    "README.md",
    "package.json",
    "Install-Windows.cmd",
    "agents/openai.yaml",
    "scripts/install.sh",
    "scripts/uninstall.sh",
    "scripts/macos-paths.sh",
    "scripts/windows.ps1",
    "launcher/main.m",
    "src/launch.cjs",
    "src/i18n.json",
    "src/appearance.js",
    "native/Cargo.toml",
    "tests/smoke.mjs",
)

TEXT_SCAN_SUFFIXES = {".md", ".py", ".mjs", ".cjs", ".js", ".sh", ".ps1", ".cmd", ".json", ".yaml", ".yml", ".toml"}
SKIP_DIRS = {".git", "node_modules", "target", "__pycache__", "dist"}


def check_skill_markdown(skill_md_path: pathlib.Path, root_dir: pathlib.Path | None = None) -> dict[str, Any]:
    """Validate SKILL.md frontmatter invariants, explicit-invocation guard, links, and zero user paths."""
    errors: list[str] = []
    if not skill_md_path.is_file():
        return {"passed": False, "errors": [f"Missing SKILL.md at {skill_md_path}"]}

    text = skill_md_path.read_text(encoding="utf-8")
    lines = text.splitlines()
    if len(lines) > 500:
        errors.append(f"SKILL.md exceeds 500 lines ({len(lines)})")

    m_fm = re.match(r"^---\r?\n(.*?)\r?\n---(?:\r?\n|$)", text, re.S)
    if not m_fm:
        errors.append("SKILL.md missing valid YAML frontmatter block (--- ... ---)")
        fm_block = ""
    else:
        fm_block = m_fm.group(1)

    required_tokens = (
        "name: talos-antigravity-workbench",
        "disable-model-invocation: true",
        'version: "1.1.0"',
        'spec: "agentskills.io/v1"',
        'architecture: "ddd-pstack"',
        'layer: "recipe"',
        'recipe_role: "workbench-launcher-lifecycle"',
        "consumes:",
        "produces:",
        "collaborates_with:",
    )
    for tok in required_tokens:
        if tok not in fm_block:
            errors.append(f"SKILL.md frontmatter missing required contract token: {tok}")

    hit = LOCAL_ABS_PATH_RE.search(text)
    if hit:
        errors.append(f"Local user home path leak in SKILL.md: {hit.group(0)}")

    base = (root_dir or skill_md_path.parent).resolve()
    clean = FENCED_CODE_RE.sub("", text)
    for m in MD_LINK_RE.finditer(clean):
        raw_target = m.group(1).strip()
        if raw_target.startswith(("#", "http://", "https://", "mailto:", "file://")):
            continue
        link_path, _, _ = raw_target.partition("#")
        if not link_path:
            continue
        resolved = (skill_md_path.parent / link_path).resolve()
        if not resolved.exists():
            errors.append(f"Broken relative link in SKILL.md -> {link_path}")
        else:
            try:
                resolved.relative_to(base)
            except ValueError:
                errors.append(f"Link escapes repository root: {link_path}")

    return {
        "passed": len(errors) == 0,
        "skill_md_lines": len(lines),
        "errors": errors,
    }


def audit_workbench_repo(repo_root: pathlib.Path = REPO_ROOT) -> dict[str, Any]:
    """Read-only audit of launcher entrypoints, non-invasive signature guards, and zero user path leaks."""
    root = repo_root.resolve()
    errors: list[str] = []
    warnings: list[str] = []

    # 1. Verify required macOS, Windows, Rust, and JS entrypoints exist and are non-empty
    missing_entrypoints: list[str] = []
    for rel in REQUIRED_REPO_ENTRYPOINTS:
        fp = root / rel
        if not fp.is_file() or fp.stat().st_size == 0:
            missing_entrypoints.append(rel)
    if missing_entrypoints:
        errors.append(f"Missing or empty required workbench entrypoints: {missing_entrypoints}")

    # 2. Verify SKILL.md contract
    skill_rep = check_skill_markdown(root / "SKILL.md", root)
    errors.extend(skill_rep["errors"])

    # 3. Verify explicit-invocation policy in agents/openai.yaml
    openai_yaml = root / "agents" / "openai.yaml"
    if openai_yaml.is_file():
        oy_text = openai_yaml.read_text(encoding="utf-8")
        if "allow_implicit_invocation: false" not in oy_text:
            errors.append("agents/openai.yaml must preserve `allow_implicit_invocation: false`")

    # 4. Verify non-invasive dry-run & original Antigravity.app signature verification invariants
    install_sh = root / "scripts" / "install.sh"
    if install_sh.is_file():
        sh_text = install_sh.read_text(encoding="utf-8")
        if "--dry-run" not in sh_text:
            errors.append("scripts/install.sh missing `--dry-run` preflight support")
        if "codesign --verify --strict" not in sh_text:
            errors.append("scripts/install.sh missing strict codesign verification of original Antigravity.app")

    win_ps1 = root / "scripts" / "windows.ps1"
    if win_ps1.is_file():
        ps_text = win_ps1.read_text(encoding="utf-8", errors="ignore")
        if "DryRun" not in ps_text or "Uninstall" not in ps_text:
            errors.append("scripts/windows.ps1 missing `DryRun` or `Uninstall` lifecycle support")

    # 5. Markdown reachability from SKILL.md across repository
    md_files = sorted(
        p for p in root.rglob("*.md") if not any(part in SKIP_DIRS for part in p.parts)
    )
    adj: dict[str, set[str]] = {str(p.relative_to(root)): set() for p in md_files}
    for md in md_files:
        rel_md = str(md.relative_to(root))
        clean_md = FENCED_CODE_RE.sub("", md.read_text(encoding="utf-8", errors="ignore"))
        for m in MD_LINK_RE.finditer(clean_md):
            raw_target = m.group(1).strip()
            if raw_target.startswith(("#", "http://", "https://", "mailto:", "file://")):
                continue
            lpath, _, _ = raw_target.partition("#")
            if not lpath:
                continue
            resolved = (md.parent / lpath).resolve()
            if not resolved.exists():
                errors.append(f"Broken Markdown link: {rel_md} -> {lpath}")
                continue
            try:
                rel_t = str(resolved.relative_to(root))
                if resolved.is_file() and resolved.suffix == ".md":
                    adj[rel_md].add(rel_t)
            except ValueError:
                pass

    visited = {"SKILL.md"}
    queue = ["SKILL.md"]
    while queue:
        cur = queue.pop(0)
        for nxt in sorted(adj.get(cur, set())):
            if nxt not in visited:
                visited.add(nxt)
                queue.append(nxt)
    unreachable = [str(p.relative_to(root)) for p in md_files if str(p.relative_to(root)) not in visited]
    for u in unreachable:
        errors.append(f"Unreachable Markdown file from SKILL.md: {u}")

    # 6. Zero local user absolute path leaks across repo text files
    leaked: list[str] = []
    for fp in sorted(root.rglob("*")):
        if not fp.is_file() or any(part in SKIP_DIRS for part in fp.parts):
            continue
        if fp.suffix not in TEXT_SCAN_SUFFIXES:
            continue
        hit = LOCAL_ABS_PATH_RE.search(fp.read_text(encoding="utf-8", errors="ignore"))
        if hit:
            leaked.append(f"{fp.relative_to(root)}: {hit.group(0)}")
    for lk in leaked:
        errors.append(f"Local user home path leak detected: {lk}")

    return {
        "passed": len(errors) == 0,
        "verdict": "PASS" if len(errors) == 0 else "BLOCK",
        "checked_entrypoints": len(REQUIRED_REPO_ENTRYPOINTS),
        "markdown_files": len(md_files),
        "path_leaks": len(leaked),
        "errors": errors,
        "warnings": warnings,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="workbench_skill_gate — Read-only skill & launcher entrypoint integrity checker."
    )
    parser.add_argument(
        "--repo-root",
        type=pathlib.Path,
        default=REPO_ROOT,
        help="Target workbench repository root to audit (default: parent repo).",
    )
    parser.add_argument(
        "--check-skill-md",
        type=pathlib.Path,
        default=None,
        help="Validate a standalone SKILL.md file (used for isolated gate unit tests).",
    )
    parser.add_argument("--json", action="store_true", help="Emit JSON output.")
    args = parser.parse_args(argv)

    if args.check_skill_md is not None:
        rep = check_skill_markdown(args.check_skill_md)
        if args.json:
            print(json.dumps(rep, ensure_ascii=False, indent=2))
        else:
            print(f"[{'PASS' if rep['passed'] else 'BLOCK'}] SKILL.md check ({args.check_skill_md})")
            for err in rep["errors"]:
                print(f"  [ERROR] {err}")
        return 0 if rep["passed"] else 1

    rep = audit_workbench_repo(args.repo_root)
    if args.json:
        print(json.dumps(rep, ensure_ascii=False, indent=2))
    else:
        print(
            f"[{rep['verdict']}] Workbench Skill Gate — "
            f"entrypoints={rep['checked_entrypoints']}, md_files={rep['markdown_files']}, path_leaks={rep['path_leaks']}"
        )
        for err in rep["errors"]:
            print(f"  [ERROR] {err}")
    return 0 if rep["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
