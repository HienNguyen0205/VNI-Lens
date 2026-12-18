"""Build the FastAPI sidecar into a single executable with PyInstaller.

Usage (from the repo root, in the same Python env as the sidecar):
    python scripts/build_sidecar.py

Output: sidecar/dist/vn-copilot-sidecar(.exe). Copy it next to the app executable
(or into the bundle resource dir), or set VN_COPILOT_SIDECAR_BIN to its path.
Install real-mode deps (vnstock) before building if the packaged sidecar should
serve live data; demo mode works without vnstock.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SIDECAR = ROOT / "sidecar"
NAME = "vn-copilot-sidecar"

# uvicorn imports these dynamically, so PyInstaller's static analysis misses them.
HIDDEN_IMPORTS = [
    "uvicorn.logging",
    "uvicorn.loops.auto",
    "uvicorn.loops.asyncio",
    "uvicorn.protocols.http.auto",
    "uvicorn.protocols.http.h11_impl",
    "uvicorn.protocols.websockets.auto",
    "uvicorn.lifespan.on",
    "uvicorn.lifespan.off",
]


def main() -> int:
    if shutil.which(sys.executable) is None:
        print("Python interpreter not found", file=sys.stderr)
        return 1
    build_dir = SIDECAR / "build"
    build_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        sys.executable,
        "-m",
        "PyInstaller",
        "--noconfirm",
        "--clean",
        "--onefile",
        "--name",
        NAME,
        "--paths",
        str(SIDECAR),
        "--distpath",
        str(SIDECAR / "dist"),
        "--workpath",
        str(build_dir),
        "--specpath",
        str(build_dir),
    ]
    for name in HIDDEN_IMPORTS:
        cmd += ["--hidden-import", name]
    cmd.append(str(SIDECAR / "launcher.py"))
    print(" ".join(cmd))
    return subprocess.call(cmd)


if __name__ == "__main__":
    raise SystemExit(main())
