#!/usr/bin/env python3
"""Fail on boundary regressions; run in CI alongside behavior tests."""
import pathlib,re
root=pathlib.Path(__file__).resolve().parents[1]
violations=[]
modules=sorted(p.name.removeprefix("flare-") for p in (root/"crates").glob("flare-*") if p.is_dir() and p.name not in {"flare-kernel","flare-persistence"})
for name in modules:
    base=root/"crates"/("flare-"+name)/"src"
    for required in ["domain.rs","application/mod.rs","infrastructure.rs"]:
        if not (base/required).is_file():violations.append(f"{name}: missing {required}")
    for directory in ["domain.rs","application"]:
        path=base/directory
        for p in ([path] if path.is_file() else path.rglob("*.rs")):
            code=p.read_text()
            for forbidden in [r"sqlx::",r"axum::",r"crate::infrastructure",r"flare_persistence::"]:
                if re.search(forbidden,code):violations.append(f"{p.relative_to(root)}: forbidden dependency {forbidden}")
    for side in ["commands","queries"]:
        if not (base/"application"/(side+".rs")).exists():violations.append(f"{name}: missing {side} handler")
    query=(base/"application/queries.rs").read_text()
    if re.search(r"R\s*:\s*\w*Repository",query):violations.append(f"{name}: query handler depends on write repository")
for p in [root/"src/auth.rs",* (root/"src/modules").glob("*.rs")]:
    if "sqlx::" in p.read_text():violations.append(f"{p.relative_to(root)}: HTTP adapter executes SQL")
for p in (root/"crates/iam-rbac-core/src/application").glob("*.rs"):
    if re.search(r"sqlx::|axum::",p.read_text()):violations.append(f"{p.relative_to(root)}: application depends on framework")
for p in (root/"crates/iam-core/src").rglob("*.rs"):
    if re.search(r"axum::|sqlx::",p.read_text()):violations.append(f"{p.relative_to(root)}: core depends on framework")
# Generated modules must keep all registered artifacts present and in this workspace.
import json,tomllib
cargo=tomllib.loads((root/"Cargo.toml").read_text())
for manifest in (root/".flare/modules").glob("*.json"):
    data=json.loads(manifest.read_text());name=data["definition"]["name"]
    if f"crates/flare-{name}" not in cargo["workspace"]["members"] or f"flare-{name}" not in cargo["dependencies"]:
        violations.append(f"{name}: missing workspace/application registration")
    for relative in data["files"]:
        target=root/relative
        if root not in target.resolve().parents or not target.is_file():violations.append(f"{name}: missing/unsafe artifact {relative}")
versions=[]
for path in (root/"migrations").glob("*.sql"):
    match=re.fullmatch(r"(\d+)_.+\.sql",path.name)
    if not match:violations.append(f"Invalid migration filename: {path.name}")
    else:versions.append(int(match[1]))
if len(versions)!=len(set(versions)):violations.append("Duplicate migration versions")
if violations:raise SystemExit("\n".join(violations))
print(f"PASS: {len(modules)} domain/application boundaries, read/write handlers, thin HTTP adapters and generated registrations")
