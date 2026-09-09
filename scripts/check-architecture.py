#!/usr/bin/env python3
"""Fail on boundary regressions; run in CI alongside behavior tests."""
import pathlib,re
root=pathlib.Path(__file__).resolve().parents[1]
violations=[]
modules=["dictionary","scheduler","audit","files","identity", "settings"]
for name in modules:
    base=root/"crates"/("flare-"+name)/"src"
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
if violations:raise SystemExit("\n".join(violations))
print("PASS: domain/application boundaries, read/write handlers, thin HTTP adapters")
