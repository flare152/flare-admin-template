#!/usr/bin/env python3
"""Fail on layout and dependency-direction regressions; runs in `make check`.

- A context crate's `src/` top level holds only lib.rs, error.rs, api.rs, domain, application
  and infrastructure (file or directory); a business module in `modules/` may add `interface`,
  its HTTP adapter. The kernel, the HTTP crate and the web crate are shared libraries, not
  contexts.
- The HTTP crate (`flare-admin-http`) depends on no context but IAM and audit, reaches the
  kernel, IAM and audit only through their `api`, and executes no SQL (no `sqlx::query`, no SQL
  text). No platform context depends on it.
- The web crate (`flare-admin-web`) holds the platform contexts' HTTP adapters: it reaches
  contexts only through their `api` and executes no SQL. No context crate depends on it.
- A business module's `interface` is its only layer that uses axum or `flare-admin-http`, and
  it executes no SQL.
- Domain and application code use neither SQL nor HTTP frameworks.
- A crate reaches another context only through its `api` module.
- `crates/` holds the template's platform: the kernel, the HTTP crate and the platform contexts.
  Project business contexts live in `modules/`, one crate each, under the same context rules.
  Nothing in `crates/` depends on a `modules/` crate, in Cargo.toml or in code.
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
HTTP = "flare-admin-http"
WEB = "flare-admin-web"
HTTP_DEPENDENCIES = {"flare-admin-kernel", "flare-admin-iam", "flare-admin-audit"}
TOP = {"lib.rs", "error.rs", "api.rs", "domain", "domain.rs", "application", "infrastructure",
       "infrastructure.rs"}
MODULE_TOP = TOP | {"interface", "interface.rs"}
violations = []
platform = sorted(p for p in (ROOT / "crates").glob("flare-admin-*") if p.is_dir())
modules = sorted(p for p in (ROOT / "modules").glob("*") if (p / "Cargo.toml").is_file())
contexts = sorted([p for p in platform if p.name not in (LIBRARY, HTTP, WEB)] + modules)
names = {p.name.replace("-", "_") for p in contexts} | {LIBRARY.replace("-", "_")}


def rust(path):
    return sorted(path.rglob("*.rs")) if path.is_dir() else ([path] if path.is_file() else [])


for crate in contexts:
    src = crate / "src"
    for entry in src.iterdir():
        if entry.name not in (MODULE_TOP if crate in modules else TOP):
            violations.append(f"{entry.relative_to(ROOT)}: not a context layer (layout §3 C1)")
    if not (src / "api.rs").is_file():
        violations.append(f"{crate.name}: missing api.rs (C13)")
    for layer in ("domain", "application"):
        for path in rust(src / layer) + rust(src / (layer + ".rs")):
            if re.search(r"\b(sqlx|axum|flare_admin_http)::", path.read_text()):
                violations.append(f"{path.relative_to(ROOT)}: {layer} depends on sqlx/axum/http")
    if crate in modules:
        for path in rust(src / "infrastructure") + rust(src / "infrastructure.rs"):
            if re.search(r"\b(axum|flare_admin_http)::", path.read_text()):
                violations.append(f"{path.relative_to(ROOT)}: infrastructure depends on axum/http")
    manifest = (crate / "Cargo.toml").read_text().split("[dev-dependencies]")[0]
    if re.search(rf"^{WEB}\s*(?:=|\.)", manifest, re.M):
        violations.append(f"{crate.name}/Cargo.toml: a context depends on {WEB}")

for path in (rust(ROOT / "crates") + rust(ROOT / "modules") + rust(ROOT / "server/src")
             + rust(ROOT / "server/tests")):
    code = path.read_text()
    own = next((p.name.replace("-", "_") for p in contexts if p in path.parents), None)
    for crate, rest in re.findall(r"\b(flare_admin_[a-z_]+)::([a-z_]+)", code):
        if crate in names and crate != own and crate != LIBRARY.replace("-", "_") and rest != "api":
            if "/tests/" in path.as_posix():
                continue
            violations.append(f"{path.relative_to(ROOT)}: uses {crate}::{rest}, only ::api is public (C13)")

module_names = {p.name for p in modules}
for crate in platform:
    manifest = (crate / "Cargo.toml").read_text()
    for name in sorted(module_names):
        if re.search(rf"^{re.escape(name)}\s*(?:=|\.)", manifest, re.M):
            violations.append(f"{crate.name}/Cargo.toml: platform crate depends on module {name}")
    for path in rust(crate):
        for name in sorted(module_names):
            if re.search(rf"\b{name.replace('-', '_')}::", path.read_text()):
                violations.append(f"{path.relative_to(ROOT)}: platform crate uses module {name}")

for path in rust(ROOT / "server/src/interface"):
    if re.search(r"sqlx::query", path.read_text()):
        violations.append(f"{path.relative_to(ROOT)}: HTTP interface executes SQL")


def http_dependencies(manifest):
    """flare-admin-* crates a Cargo.toml lists outside the HTTP crate's allowed set."""
    listed = re.findall(r"^(flare-admin-[a-z-]+)\s*(?:=|\.)", manifest, re.M)
    return sorted(set(listed) - HTTP_DEPENDENCIES)


def http_uses(code):
    """Paths the HTTP crate may not use: a context other than IAM and audit, anything but `api`."""
    allowed = {name.replace("-", "_") for name in HTTP_DEPENDENCIES}
    return sorted({f"{crate}::{rest}" for crate, rest in re.findall(r"\b(flare_admin_[a-z_]+)::(\w+)", code)
                   if crate != "flare_admin_http" and (crate not in allowed or rest != "api")})


def http_sql(code):
    """SQL execution in HTTP crate source: `sqlx::query*` or a string literal that reads as SQL."""
    found = ["sqlx::query"] if re.search(r"\bsqlx::query", code) else []
    for match in LITERAL.finditer(code):
        text = match.group(2) if match.group(2) is not None else match.group(3)
        if LOOKS_LIKE_SQL.search(text):
            found.append(text[:40])
    return found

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
    assert http_dependencies('flare-admin-iam.workspace = true\nflare-admin-kernel = { path = "x" }') == []
    assert http_dependencies('flare-admin-tenancy = { path = "x" }') == ["flare-admin-tenancy"]
    assert http_uses("flare_admin_iam::api::Actor; flare_admin_kernel::api::TenantId") == []
    assert http_uses("flare_admin_http::route::Route") == []
    assert http_uses("flare_admin_iam::IamCoreError") == ["flare_admin_iam::IamCoreError"]
    assert http_uses("flare_admin_settings::api::Effective") == ["flare_admin_settings::api"]
    assert http_sql('sqlx::query("SELECT 1")') == ["sqlx::query", "SELECT 1"]
    assert http_sql('let x = "SELECT id FROM platform_iam.t";') == ["SELECT id FROM platform_iam.t"]
    assert http_sql('let pool: sqlx::PgPool; "selected"') == []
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
    for path in rust(ROOT / "crates") + rust(ROOT / "modules") + rust(ROOT / "server"):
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
http = ROOT / "crates" / HTTP
if http.is_dir():
    for name in http_dependencies((http / "Cargo.toml").read_text().split("[dev-dependencies]")[0]):
        violations.append(f"{HTTP}/Cargo.toml: depends on {name} (only kernel, iam and audit)")
    for path in rust(http / "src"):
        code = path.read_text()
        for used in http_uses(code):
            violations.append(f"{path.relative_to(ROOT)}: uses {used}, only kernel/iam/audit ::api")
        for sql in http_sql(code):
            violations.append(f"{path.relative_to(ROOT)}: HTTP crate executes SQL ({sql})")
    for crate in [c for c in contexts if c not in modules] + [ROOT / "crates" / LIBRARY]:
        if re.search(rf"^{HTTP}\s*(?:=|\.)", (crate / "Cargo.toml").read_text(), re.M):
            violations.append(f"{crate.name}/Cargo.toml: a platform context depends on {HTTP}")
web = ROOT / "crates" / WEB
for path in [*rust(web / "src"), *(q for m in modules
                                  for q in rust(m / "src/interface") + rust(m / "src/interface.rs"))]:
    for sql in http_sql(path.read_text()):
        violations.append(f"{path.relative_to(ROOT)}: HTTP adapter executes SQL ({sql})")
for path, texts in sql_texts():
    # A query assembled from several literals (format!) names its CTEs in another literal.
    ctes = {name for text in texts for name in CTE.findall(text)}
    for text in texts:
        for target in unqualified(text, ctes):
            violations.append(f"{path.relative_to(ROOT)}: unqualified SQL target {target}")

if violations:
    raise SystemExit("\n".join(sorted(set(violations))))
print(f"PASS: {len(contexts)} context crates ({len(modules)} in modules/) keep their layers, api-only dependencies, SQL-free HTTP"
      f" ({HTTP}: kernel/iam/audit api only; {WEB} and module interfaces SQL-free), platform crates"
      f" independent of modules/"
      f" and schema-qualified SQL")
