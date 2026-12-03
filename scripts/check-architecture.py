#!/usr/bin/env python3
"""Fail on layout and dependency-direction regressions; runs in `make check`.

- A context crate's `src/` top level holds only lib.rs, error.rs, api.rs, domain, application
  and infrastructure (file or directory). The kernel is a shared library, not a context.
- Domain and application code use neither SQL nor HTTP frameworks.
- A crate reaches another context only through its `api` module.
- The server's HTTP interface executes no SQL; SQL lives in context infrastructure and in
  `server/src/bootstrap`.
- Connections run with `search_path=pg_catalog,public`, so every FROM / JOIN / INSERT INTO /
  UPDATE / DELETE FROM target in SQL (Rust string literals and `.sql` files) is `schema.table`,
  a CTE name or a `pg_*` catalog. The rule reads upper-case SQL keywords, the house style; it
  checks itself on fixed samples before scanning.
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

LITERAL = re.compile(r'r(#*)"(.*?)"\1|"((?:[^"\\]|\\.)*)"', re.S)
LOOKS_LIKE_SQL = re.compile(r"\bSELECT\b|\bINSERT\s+INTO\b|\bUPDATE\s+\S+\s+SET\b|\bDELETE\s+FROM\b")
TARGET = re.compile(r"(?<![\w.])(FROM|JOIN|INTO|UPDATE)\s+([A-Za-z_][\w.]*)(\s*\()?")
CTE = re.compile(r"(?:\bWITH(?:\s+RECURSIVE)?|,)\s*([A-Za-z_]\w*)\s+AS\s+(?:NOT\s+)?(?:MATERIALIZED\s*)?\(")
PRIVILEGES = re.compile(r"\b(?:GRANT|REVOKE)\b[^;]*")
NOT_A_TARGET = {"SET", "OF", "SKIP", "NOWAIT", "LATERAL", "ONLY", "ON"}
NOT_A_RELATION = {"DISTINCT", "BOTH", "LEADING", "TRAILING"}


def unqualified(sql, ctes=frozenset()):
    """FROM/JOIN/INTO/UPDATE targets that are neither schema-qualified, a CTE nor pg_*."""
    sql = PRIVILEGES.sub("", sql)
    ctes = set(ctes) | set(CTE.findall(sql))
    found = []
    for match in TARGET.finditer(sql):
        keyword, name, call = match.groups()
        before = re.findall(r"\w+", sql[max(0, match.start() - 40):match.start()])
        previous = before[-1].upper() if before else ""
        if ((call and keyword in ("FROM", "JOIN")) or name in NOT_A_TARGET or previous in NOT_A_RELATION
                or (keyword == "INTO" and previous not in ("INSERT", "MERGE"))
                or "." in name or name in ctes or name.startswith("pg_")):
            continue
        found.append(f"{keyword} {name}")
    return found


def self_test():
    assert unqualified("SELECT 1 FROM platform_iam.roles r JOIN platform_iam.bindings b ON true") == []
    assert unqualified("WITH clock AS MATERIALIZED(SELECT 1), x AS (SELECT 2) SELECT * FROM clock JOIN x ON true") == []
    assert unqualified("SELECT 1 FROM pg_stat_activity, unnest($1::text[]) code") == []
    assert unqualified("UPDATE roles SET x=1") == ["UPDATE roles"]
    assert unqualified("INSERT INTO roles VALUES(1)") == ["INTO roles"]
    assert unqualified("INSERT INTO roles(id) VALUES(1)") == ["INTO roles"]
    assert unqualified("DELETE FROM roles") == ["FROM roles"]
    assert unqualified("SELECT 1 FROM roles r JOIN platform_iam.b ON true") == ["FROM roles"]
    assert unqualified("SELECT a INTO v FROM platform_iam.t FOR UPDATE OF t SKIP LOCKED") == []
    assert unqualified("INSERT INTO platform_iam.t VALUES(1) ON CONFLICT DO UPDATE SET x=1") == []
    assert unqualified("SELECT x IS DISTINCT FROM y, TRIM(BOTH FROM z) FROM platform_iam.t") == []
    assert unqualified("GRANT SELECT, UPDATE ON platform_iam.t TO a; REVOKE ALL ON t FROM PUBLIC") == []
    assert unqualified("SELECT count(*) FROM r", ctes={"r"}) == []


def sql_texts():
    """(path, list of SQL texts) for Rust literals and .sql files."""
    for path in rust(ROOT / "crates") + rust(ROOT / "server"):
        if "target" in path.parts:
            continue
        texts = []
        for match in LITERAL.finditer(path.read_text()):
            text = match.group(2) if match.group(2) is not None else match.group(3)
            if LOOKS_LIKE_SQL.search(text):
                texts.append(text)
        yield path, texts
    for path in sorted(ROOT.glob("**/*.sql")):
        if not {"target", "node_modules"} & set(path.parts):
            yield path, [re.sub(r"--[^\n]*", "", path.read_text())]


self_test()
for path, texts in sql_texts():
    # A query assembled from several literals (format!) names its CTEs in another literal.
    ctes = {name for text in texts for name in CTE.findall(text)}
    for text in texts:
        for target in unqualified(text, ctes):
            violations.append(f"{path.relative_to(ROOT)}: unqualified SQL target {target}")

if violations:
    raise SystemExit("\n".join(sorted(set(violations))))
print(f"PASS: {len(contexts)} context crates keep their layers, api-only dependencies, SQL-free HTTP"
      " and schema-qualified SQL")
