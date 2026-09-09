#!/usr/bin/env python3
"""The backend error catalog is the source of truth for shared error translations."""
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
entries = json.loads((root / "resources/i18n/errors.json").read_text())
keys = [entry["key"] for entry in entries]
if len(keys) != len(set(keys)):
    raise SystemExit("Duplicate error keys")
for path in sorted((root / "frontend/admin/src/i18n/locales").glob("*.json")):
    language = path.stem
    translations = {entry["key"]: entry[language] for entry in entries}
    if any(not isinstance(value, str) or not value.strip() for value in translations.values()):
        raise SystemExit(f"Missing translations: {language}")
    catalog = json.loads(path.read_text())
    catalog.update(translations)
    path.write_text(json.dumps(catalog, ensure_ascii=False, indent=2) + "\n")
    print(f"Updated {language}: {len(translations)} error messages")
