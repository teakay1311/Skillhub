#!/usr/bin/env python3
"""Build the official Universal DMG using a local Google Desktop client JSON."""
import json
import os
from pathlib import Path
import subprocess
import sys


def main():
    if sys.platform != "darwin" or len(sys.argv) != 2:
        raise SystemExit("Usage on macOS: python3 scripts/build-macos-release.py /path/to/client.json")
    root = Path(__file__).resolve().parents[1]
    try:
        client = json.loads(Path(sys.argv[1]).expanduser().read_text()).get("installed", {})
    except (OSError, ValueError):
        raise SystemExit("Cannot read the local Google Desktop client JSON.") from None
    expected_id = (root / "src-tauri/google-oauth-client-id.txt").read_text().strip()
    if (
        client.get("client_id") != expected_id
        or client.get("project_id") != "skillhub-desktop-1311"
        or not isinstance(client.get("client_secret"), str)
        or not client["client_secret"].strip()
    ):
        raise SystemExit("Use the official Skillhub Desktop client JSON with its client secret.")
    env = os.environ.copy()
    env["SKILL_MANAGER_GOOGLE_CLIENT_ID"] = expected_id
    env["SKILL_MANAGER_GOOGLE_CLIENT_SECRET"] = client["client_secret"].strip()
    env["APPLE_SIGNING_IDENTITY"] = "-"
    # Keep credentials out of shell arguments, source files and build output.
    subprocess.run(
        ["pnpm", "tauri", "build", "--target", "universal-apple-darwin", "--bundles", "dmg", "--", "--locked"],
        cwd=root, env=env, check=True,
    )


if __name__ == "__main__":
    main()
