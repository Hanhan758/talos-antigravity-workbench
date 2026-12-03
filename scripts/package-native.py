#!/usr/bin/env python3
"""Create a standalone installer ZIP from a built Rust executable."""
import argparse
import json
import os
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {
    "aarch64-apple-darwin": 0x0100000C,
    "x86_64-apple-darwin": 0x01000007,
    "aarch64-pc-windows-msvc": 0xAA64,
    "x86_64-pc-windows-msvc": 0x8664,
    "x86_64-pc-windows-gnu": 0x8664,
    "x86_64-pc-windows-gnullvm": 0x8664,
    "aarch64-pc-windows-gnullvm": 0xAA64,
}
LICENSES = ("src/LICENSE", "src/BRAND-ICONS-LICENSE")


def is_target_binary(binary, target, windows):
    with binary.open("rb") as stream:
        header = stream.read(64)
        if windows:
            if len(header) != 64 or header[:2] != b"MZ":
                return False
            stream.seek(struct.unpack_from("<I", header, 60)[0])
            pe = stream.read(6)
            return len(pe) == 6 and pe[:4] == b"PE\0\0" and int.from_bytes(pe[4:], "little") == TARGETS[target]
        return header[:4] == b"\xcf\xfa\xed\xfe" and int.from_bytes(header[4:8], "little") == TARGETS[target]


def dependency_notices(target):
    output = subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target,
        "--manifest-path", str(ROOT / "native/Cargo.toml"),
    ])
    packages = sorted(json.loads(output)["packages"], key=lambda row: (row["name"], row["version"]))
    blocks = []
    for crate in packages:
        if not crate["source"]:
            continue
        base = Path(crate["manifest_path"]).parent
        candidates = [p for p in base.iterdir() if p.is_file() and p.name.upper().startswith(("LICEN", "COPYING", "UNLICEN", "NOTICE"))]
        if crate.get("license_file"):
            candidates.append(base / crate["license_file"])
        sections = [f"{crate['name']} {crate['version']} — {crate['license'] or 'See license file'}"]
        for p in sorted(set(candidates)):
            sections.append(p.name + "\n" + p.read_text(encoding="utf-8", errors="replace"))
        if len(sections) == 1:
            raise ValueError(f"无法找到依赖的许可文件：{crate['name']} {crate['version']}")
        blocks.append("\n\n".join(sections))
    return "\n\n".join(blocks) + "\n"


def add_file(archive, name, contents, executable=False):
    info = zipfile.ZipInfo(name)
    info.create_system = 3
    info.external_attr = (0o100755 if executable else 0o100644) << 16
    archive.writestr(info, contents, compress_type=zipfile.ZIP_DEFLATED, compresslevel=8)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, choices=TARGETS)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    windows = "-windows-" in args.target
    if not is_target_binary(args.binary, args.target, windows):
        parser.error("二进制文件格式或 CPU 架构与 --target 不符。")
    binary_name = "talos-agw.exe" if windows else "talos-agw"
    if windows:
        files = ("Install-Windows.cmd", "scripts/windows.ps1", "src/windows-shortcut.cs")
        guide = (
            "完整解压 ZIP 并安装官方 Google Antigravity 桌面应用。\n"
            "双击 Install-Windows.cmd，然后正常退出 Antigravity，从开始菜单打开 TALOS Antigravity Workbench。\n"
            "如需指定位置，在解压目录的 PowerShell 中运行：\n"
            'powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\windows.ps1 Install -AppPath "C:\\路径\\Antigravity.exe"\n'
            "卸载：powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\windows.ps1 Uninstall\n"
        )
    else:
        files = ("scripts/install.sh", "scripts/uninstall.sh", "scripts/macos-paths.sh", "launcher/main.m", "src/quota-only.sb")
        guide = (
            "完整解压 ZIP 并安装官方 Google Antigravity 桌面应用。\n"
            "在解压目录的终端中执行 bash scripts/install.sh，正常退出 Antigravity，然后打开“~/Applications/Antigravity 中文.app”。\n"
            "卸载：bash scripts/uninstall.sh\n"
        )
    notices = dependency_notices(args.target)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as scratch:
        staging = Path(scratch) / "package.zip"
        with zipfile.ZipFile(staging, "w") as archive:
            add_file(archive, f"bin/{args.target}/{binary_name}", args.binary.read_bytes(), True)
            for name in (*LICENSES, *files):
                add_file(archive, name, (ROOT / name).read_bytes(), name.endswith(".sh"))
            add_file(archive, "THIRD-PARTY-NOTICES.txt", notices.encode())
            add_file(archive, "README.txt", ("TALOS Antigravity Workbench\n\n" + guide).encode("utf-8-sig"))
        os.replace(staging, args.output)
    print(args.output)


if __name__ == "__main__":
    main()
