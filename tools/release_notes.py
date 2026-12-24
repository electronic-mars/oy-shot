"""Write the text of a release page: the version's CHANGELOG section, how to install, the checksum.

    python tools/release_notes.py <version> <installer> <out.md>
"""
import hashlib
import re
import sys
from pathlib import Path

version, installer, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
log = (Path(__file__).resolve().parents[1] / "CHANGELOG.md").read_text(encoding="utf-8")
found = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)", log, re.S | re.M)
if not found or not found.group(1).strip():
    raise SystemExit(f"CHANGELOG.md has no section for {version}")
out.write_text(f"""{found.group(1).strip()}

### Install
Download `{installer.name}` below and run it. It installs for the current user without administrator rights; Windows 10 1809 or later. A copy that is already installed updates itself: from its settings or from the menu of the tray icon.

The installer is not code-signed, so Windows SmartScreen will warn on first start: choose «More info», then «Run anyway».

SHA-256 of `{installer.name}`: `{hashlib.sha256(installer.read_bytes()).hexdigest()}`
""", encoding="utf-8")
