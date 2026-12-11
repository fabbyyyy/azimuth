#!/usr/bin/env python3
"""Bump Azimuth version consistently across Cargo.toml, package.json and tauri.conf.json.

Usage:
    python3 scripts/bump-version.py 0.2.0
    python3 scripts/bump-version.py 0.2.0-rc.1
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$")


def update_cargo_toml(version: str) -> None:
    path = ROOT / "Cargo.toml"
    text = path.read_text(encoding="utf-8")

    # Update [workspace.package] version
    text, n1 = re.subn(
        r'(?ms)(^\[workspace\.package\].*?^version\s*=\s*")([^"]+)(")',
        rf"\g<1>{version}\g<3>",
        text,
        count=1,
    )
    if n1 != 1:
        raise RuntimeError("Could not find [workspace.package] version in Cargo.toml")

    # Update internal workspace crate versions
    for crate in ("azimuth-parsers", "azimuth-engine"):
        text, n = re.subn(
            rf'(?m)^({re.escape(crate)}\s*=\s*\{{[^}}]*version\s*=\s*")([^"]+)(")',
            rf"\g<1>{version}\g<3>",
            text,
            count=1,
        )
        if n != 1:
            raise RuntimeError(f"Could not update {crate} version in Cargo.toml")

    path.write_text(text, encoding="utf-8")


def update_json_version(rel_path: str, version: str) -> None:
    path = ROOT / rel_path
    data = json.loads(path.read_text(encoding="utf-8"))
    data["version"] = version
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: python3 scripts/bump-version.py <version>", file=sys.stderr)
        return 2

    version = sys.argv[1].lstrip("v")
    if not SEMVER_RE.match(version):
        print(f"Invalid semver version: {version}", file=sys.stderr)
        return 2

    update_cargo_toml(version)
    update_json_version("apps/desktop/package.json", version)
    update_json_version("apps/desktop/src-tauri/tauri.conf.json", version)

    print(f"Updated version to {version} in:")
    print("  - Cargo.toml")
    print("  - apps/desktop/package.json")
    print("  - apps/desktop/src-tauri/tauri.conf.json")
    print()
    print("Next steps:")
    print("  1. cargo check --workspace  # refresh Cargo.lock")
    print(f'  2. git commit -am "chore(release): bump version to {version}"')
    print(f"  3. git tag v{version} && git push origin main --tags")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
