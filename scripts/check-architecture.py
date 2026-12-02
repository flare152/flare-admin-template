#!/usr/bin/env python3
"""Fail on boundary regressions; run in CI alongside behavior tests."""
import pathlib,re
root=pathlib.Path(__file__).resolve().parents[1]
violations=[]
# Libraries shared by every context; everything else under crates/flare-admin-* is a bounded context.
LIBRARIES={"flare-admin-kernel","flare-admin-http"}
modules=sorted(p.name.removeprefix("flare-admin-") for p in (root/"crates").glob("flare-admin-*") if p.is_dir() and p.name not in LIBRARIES)
def sources(base,layer):
    """A layer is `layer.rs`, optionally with a `layer/` directory of submodules."""
    files=[base/(layer+".rs")] if (base/(layer+".rs")).is_file() else []
    return files+sorted((base/layer).rglob("*.rs"))
for name in modules:
    base=root/"crates"/("flare-admin-"+name)/"src"
    for required in ["domain.rs","application/mod.rs","infrastructure.rs"]:
        if not (base/required).is_file():violations.append(f"{name}: missing {required}")
    for p in sources(base,"domain")+sorted((base/"application").rglob("*.rs")):
        code=p.read_text()
        for forbidden in [r"sqlx::",r"axum::",r"crate::infrastructure",r"flare_admin_kernel::infrastructure"]:
            if re.search(forbidden,code):violations.append(f"{p.relative_to(root)}: forbidden dependency {forbidden}")
    for side in ["commands","queries"]:
        if not (base/"application"/(side+".rs")).exists():violations.append(f"{name}: missing {side} handler")
    for p in sources(base/"application","queries"):
        if re.search(r"R\s*:\s*\w*(?<!Read)Repository\b",p.read_text()):violations.append(f"{p.relative_to(root)}: query handler depends on write repository")
# The kernel stays framework-free outside its feature-gated infrastructure module.
for p in (root/"crates/flare-admin-kernel/src").rglob("*.rs"):
    if p.name!="infrastructure.rs" and re.search(r"axum::|sqlx::",p.read_text()):violations.append(f"{p.relative_to(root)}: kernel depends on framework")
for p in [root/"src/auth.rs",* (root/"src/modules").rglob("*.rs")]:
    if "sqlx::" in p.read_text():violations.append(f"{p.relative_to(root)}: HTTP adapter executes SQL")
# Generated modules must keep all registered artifacts present and in this workspace.
import json,tomllib
cargo=tomllib.loads((root/"Cargo.toml").read_text())
for manifest in (root/".flare/modules").glob("*.json"):
    data=json.loads(manifest.read_text());name=data["definition"]["name"]
    if f"crates/flare-admin-{name}" not in cargo["workspace"]["members"] or f"flare-admin-{name}" not in cargo["dependencies"]:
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
