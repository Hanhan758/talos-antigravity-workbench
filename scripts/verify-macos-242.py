#!/usr/bin/env python3
"""Run one packaged launcher against the signed 2.42.0 desktop in a fresh hosted Mac."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import subprocess
import tempfile
import time

VERSION = "2.42.0"
DMG = "https://storage.googleapis.com/antigravity-public/antigravity-hub/2.42.0-6194469217894400/darwin-arm/Antigravity.dmg"
RELEASE = "https://github.com/Hanhan758/talos-antigravity-workbench/releases/download/v1.0.0/TALOS-Antigravity-Workbench-macOS-Apple-Silicon.zip"
RELEASE_SHA256 = "7fb570f69564ce202397e998d5f4c69c6b6d6361e239628bb57a858f8fcf7577"
GOOGLE_APP = 'anchor apple generic and identifier "com.google.antigravity" and certificate leaf[subject.OU] = "EQHXZ8M8AV"'


def note(message):
    print(message, flush=True)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as out:
        print(message, file=out)


def download(url, path):
    subprocess.run(["curl", "--fail", "--location", "--retry", "3", "--silent",
                    "--show-error", "--output", path, url], check=True)


def copy_official_app(root):
    dmg = root / "Antigravity.dmg"
    mount = root / "mount"
    app = root / "official desktop" / "Antigravity.app"
    download(DMG, dmg)
    mount.mkdir()
    app.parent.mkdir()
    subprocess.run(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, dmg], check=True)
    try:
        subprocess.run(["ditto", mount / "Antigravity.app", app], check=True)
    finally:
        subprocess.run(["hdiutil", "detach", mount], check=True)
    subprocess.run(["codesign", "--verify", "--strict", "-R=" + GOOGLE_APP, app], check=True)
    with (app / "Contents/Info.plist").open("rb") as f:
        info = plistlib.load(f)
    if info["CFBundleShortVersionString"] != VERSION or info["CFBundleIdentifier"] != "com.google.antigravity":
        raise RuntimeError("Wrong official desktop identity/version")
    exe = app / "Contents/MacOS" / info["CFBundleExecutable"]
    archs = subprocess.check_output(["lipo", "-archs", exe], text=True).split()
    if "arm64" not in archs:
        raise RuntimeError("The official executable has no arm64 slice")
    return app, exe


def fresh_report(path, marker_ns, exe):
    try:
        if path.stat().st_mtime_ns < marker_ns:
            return None
        status = json.loads(path.read_text(encoding="utf-8"))
    except (FileNotFoundError, ValueError):
        return None
    pid = status.get("appPid")
    if type(pid) is not int or pid <= 1:
        return None
    proc = subprocess.run(["/bin/ps", "-p", str(pid), "-o", "comm="], capture_output=True, text=True)
    if proc.returncode or Path(proc.stdout.strip()).resolve() != exe.resolve():
        return None
    pages = status.get("pages")
    if type(pages) is not int or pages < 0:
        return None
    appearance = status.get("appearance") or {}
    panel = status.get("panel") or {}
    return {"pid": pid, "phase": status.get("phase"), "pages": pages,
            "style": appearance.get("styleMounted"), "settings": appearance.get("settingsInjected"),
            "panel": panel.get("mounted"), "labels": status.get("labelsFound")}


def observe(role, status, marker, exe):
    deadline = time.monotonic() + 160
    stable_since = None
    stable_pid = None
    last = None
    while time.monotonic() < deadline:
        sample = fresh_report(status, marker.stat().st_mtime_ns, exe)
        if sample is not None:
            if sample != last:
                note(f"{role} / {VERSION}: `{json.dumps(sample, sort_keys=True)}`")
            last = sample
            mounted = sample["pages"] > 0 and (sample["style"] is True or
                                                sample["settings"] is True or sample["panel"] is True)
            if role == "candidate" and mounted:
                return sample["pid"]
            if role == "baseline" and mounted:
                raise RuntimeError("v1.0.0 mounted the workbench; the reported regression was not reproduced")
        no_pages = (sample is not None and sample["phase"] == "checking" and
                    sample["pages"] == 0 and sample["panel"] is False)
        if role == "baseline" and no_pages:
            if stable_since is None or sample["pid"] != stable_pid:
                stable_since = time.monotonic()
                stable_pid = sample["pid"]
            elif time.monotonic() - stable_since >= 90:
                note("Reproduced on v1.0.0: the verified official process stayed alive with checking/pages=0 and panel.mounted=false for 90 seconds.")
                return stable_pid
        else:
            stable_since = None
        time.sleep(1)
    raise RuntimeError(f"{role}: no conclusive observation within 160s; last valid report={last}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("role", choices=["baseline", "candidate"])
    parser.add_argument("--package", type=Path)
    args = parser.parse_args()
    if bool(args.package) != (args.role == "candidate"):
        parser.error("--package must be supplied only for the candidate")
    if (platform.system() != "Darwin" or platform.machine() != "arm64" or
            os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"):
        parser.error("An isolated GitHub-hosted Apple Silicon runner is required")
    running = subprocess.run(["pgrep", "-x", "Antigravity"], stdout=subprocess.DEVNULL)
    if running.returncode != 1:
        raise RuntimeError("An existing official host or unknown process state prevents isolated launch")
    root = Path(tempfile.mkdtemp(prefix="agw-issue3-", dir=os.environ["RUNNER_TEMP"]))
    archive = args.package
    if not archive:
        archive = root / "v1.0.0.zip"
        download(RELEASE, archive)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != RELEASE_SHA256:
            raise RuntimeError("The v1.0.0 release archive does not match its recorded checksum")
    app, exe = copy_official_app(root)
    kit = root / "TALOS 工作台"
    wrapper = root / "installed" / "Antigravity 中文.app"
    runtime = root / "support" / "runtime"
    subprocess.run(["ditto", "-x", "-k", archive, kit], check=True)
    wrapper.parent.mkdir()
    env = {**os.environ, "PATH": "/usr/bin:/bin:/usr/sbin:/sbin"}
    install = ["/bin/bash", kit / "scripts/install.sh", "--app", app, "--dest", wrapper, "--runtime", runtime]
    subprocess.run([*install, "--dry-run"], check=True, env=env)
    subprocess.run(install, check=True, env=env)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", wrapper], check=True)
    version = subprocess.check_output([runtime / "talos-agw", "--version"], text=True).strip()
    chip = subprocess.check_output(["/usr/sbin/sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    note(f"Testing {args.role} ({version}) through installed .app with signed Antigravity {VERSION} on {chip} ({platform.machine()}).")
    marker = root / "desktop-start"
    marker.touch(exist_ok=False)
    status = Path.home() / "Library/Caches/antigravity-local-zh/status.json"
    subprocess.run(["/usr/bin/open", wrapper], check=True, env=env)
    pid = observe(args.role, status, marker, exe)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as outputs:
        print(f"status={status}\nmarker={marker}\napp_pid={pid}\napp={app}", file=outputs)
    if args.role == "candidate":
        note("Desktop mount observed. Language switching, theme changes and the bottom panel require separate interaction evidence.")


if __name__ == "__main__":
    main()
