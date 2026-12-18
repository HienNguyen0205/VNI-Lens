"""Entry point for PyInstaller (keeps package-relative imports working in the frozen app)."""

from app.main import main

if __name__ == "__main__":
    raise SystemExit(main())
