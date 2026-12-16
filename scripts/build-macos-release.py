#!/usr/bin/env python3
"""Build the ad-hoc Universal DMG without provider credentials or paid services."""
import os
from pathlib import Path
import subprocess
import sys

if sys.platform != "darwin" or len(sys.argv) != 1:
    raise SystemExit("Usage on macOS: python3 scripts/build-macos-release.py")
env = {k:v for k,v in os.environ.items() if not k.startswith("SKILL_MANAGER_GOOGLE_")}
env["APPLE_SIGNING_IDENTITY"] = "-"
subprocess.run(
    ["pnpm", "tauri", "build", "--target", "universal-apple-darwin", "--bundles", "dmg", "--", "--locked"],
    cwd=Path(__file__).resolve().parents[1], env=env, check=True,
)
