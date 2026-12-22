"""Run against a packaged pair on Windows with the tray app closed."""

import json
from pathlib import Path
import subprocess
import sys


def resident():
    return "overtone-desktop.exe" in subprocess.check_output(
        ["tasklist", "/fi", "imagename eq overtone-desktop.exe", "/fo", "csv"]
    ).decode(errors="replace").lower()


if resident():
    sys.exit("Quit Overtone before testing a cold start.")
cli = Path(sys.argv[1]).resolve(strict=True)
# check_output waits for EOF. A leaked inheritable pipe blocks while the tray lives.
response = subprocess.check_output([cli, "--json", "status"], timeout=12)
if json.loads(response)["mode"] != "idle" or not resident():
    sys.exit("Expected an idle resident after cold start.")
print("CLI returned and closed stdout while the desktop remained active.")
