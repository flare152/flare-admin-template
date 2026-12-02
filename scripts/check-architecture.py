#!/usr/bin/env python3
"""Fail on layout and dependency-direction regressions; runs in `make check`.

- A context crate's `src/` top level holds only lib.rs, error.rs, api.rs, domain, application
  and infrastructure (file or directory). The kernel is a shared library, not a context.
- Domain and application code use neither SQL nor HTTP frameworks.
- A crate reaches another context only through its `api` module.
- The server's HTTP interface executes no SQL; SQL lives in context infrastructure and in
  `server/src/bootstrap`.
"""
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[1]
LIBRARY = "flare-admin-kernel"
TOP = {"lib.rs", "error.rs", "api.rs", "domain", "domain.rs", "application", "infrastructure",
       "infrastructure.rs"}
violations = []
contexts = sorted(p for p in (ROOT / "crates").glob("flare-admin-*") if p.is_dir() and p.name != LIBRARY)
names = {p.name.replace("-", "_") for p in contexts} | {LIBRARY.replace("-", "_")}


def rust(path):
    return sorted(path.rglob("*.rs")) if path.is_dir() else ([path] if path.is_file() else [])


for crate in contexts:
    src = crate / "src"
    for entry in src.iterdir():
        if entry.name not in TOP:
            violations.append(f"{entry.relative_to(ROOT)}: not a context layer (layout §3 C1)")
    if not (src / "api.rs").is_file():
        violations.append(f"{crate.name}: missing api.rs (C13)")
    for layer in ("domain", "application"):
        for path in rust(src / layer) + rust(src / (layer + ".rs")):
            if re.search(r"\b(sqlx|axum)::", path.read_text()):
                violations.append(f"{path.relative_to(ROOT)}: {layer} depends on sqlx/axum")

for path in rust(ROOT / "crates") + rust(ROOT / "server/src") + rust(ROOT / "server/tests"):
    code = path.read_text()
    own = next((p.name.replace("-", "_") for p in contexts if p in path.parents), None)
    for crate, rest in re.findall(r"\b(flare_admin_[a-z_]+)::([a-z_]+)", code):
        if crate in names and crate != own and crate != LIBRARY.replace("-", "_") and rest != "api":
            if "/tests/" in path.as_posix():
                continue
            violations.append(f"{path.relative_to(ROOT)}: uses {crate}::{rest}, only ::api is public (C13)")

for path in rust(ROOT / "server/src/interface"):
    if re.search(r"sqlx::query", path.read_text()):
        violations.append(f"{path.relative_to(ROOT)}: HTTP interface executes SQL")

if violations:
    raise SystemExit("\n".join(sorted(set(violations))))
print(f"PASS: {len(contexts)} context crates keep their layers, api-only dependencies and SQL-free HTTP")
