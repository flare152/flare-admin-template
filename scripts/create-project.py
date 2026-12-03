#!/usr/bin/env python3
"""Copy this template into a clean, independently initialized Git repository.

Every project-specific value lives in one host-owned spot, and this script rewrites exactly those
spots (SPOTS below); a spot that is missing or ambiguous aborts the run instead of being skipped.
Crates, the server binary and table namespaces stay flare-admin / flare_*.
"""
import argparse
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

EXCLUDED = {".git", ".idea", "target", "node_modules", "dist", ".local", ".env", ".DS_Store", "__pycache__"}


def title(value):
    if not value.strip() or len(value) > 64 or not value.isprintable():
        raise argparse.ArgumentTypeError("must contain 1–64 visible characters")
    return value


def rust_string(value):
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def ts_string(value):
    return "'" + value.replace("\\", "\\\\").replace("'", "\\'") + "'"


def spots(name, title_zh, title_en):
    """(file, line pattern, replacement line) for every project-specific value."""
    prefix = name.replace("-", "_")
    return [
        ("server/src/bootstrap/project.rs", r'pub const SITE_NAME: &str = ".*";',
         f"pub const SITE_NAME: &str = {rust_string(title_zh)};"),
        ("server/src/bootstrap/project.rs", r"pub const SITE_NAME_EN: Option<&str> = .*;",
         "pub const SITE_NAME_EN: Option<&str> = "
         + (f"Some({rust_string(title_en)})" if title_en is not None else "None") + ";"),
        # Any quoting: prettier swaps to double quotes when that needs fewer escapes.
        ("frontend/admin/src/config.ts", r"  name: .*,", f"  name: {ts_string(title_zh)},"),
        ("frontend/admin/src/config.ts", r"  subtitle: .*,", f"  subtitle: {ts_string(name.upper())},"),
        ("frontend/admin/src/config.ts", r"  storagePrefix: .*,", f"  storagePrefix: '{prefix}',"),
        ("compose.yaml", r"name: .*", f"name: {name}"),
        ("scripts/setup.py", r'DATABASE = ".*"', f'DATABASE = "{prefix}"'),
    ]


def rewrite(target, relative, pattern, replacement):
    path = target / relative
    text = path.read_text()
    found = re.findall(rf"^{pattern}$", text, flags=re.M)
    if len(found) != 1:
        raise SystemExit(f"{relative}: expected one line matching {pattern!r}, found {len(found)}")
    path.write_text(re.sub(rf"^{pattern}$", lambda _: replacement, text, flags=re.M))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("destination", type=pathlib.Path)
    parser.add_argument("--title", type=title, required=True, help="User-facing application title")
    parser.add_argument("--title-en", type=title, default=None, help="Optional English application title")
    args = parser.parse_args(argv)
    source = pathlib.Path(__file__).resolve().parents[1]
    target = args.destination.expanduser().resolve()
    name = target.name
    if target.exists():
        raise SystemExit("Destination already exists; refusing to overwrite.")
    if target == source or source in target.parents:
        raise SystemExit("Destination must be outside the template.")
    # ≤55 keeps the longest login (<name>_migrate) within PostgreSQL's 63-byte identifiers.
    if not (3 <= len(name) <= 55 and re.fullmatch(r"[a-z][a-z0-9]*(-[a-z0-9]+)*", name)):
        raise SystemExit("Use a lowercase kebab-case project directory name of 3–55 characters.")
    template_database = re.search(r'^DATABASE = "(.*)"$', (source / "scripts/setup.py").read_text(), re.M)
    if template_database is None:
        raise SystemExit("scripts/setup.py: DATABASE line not found")

    # Build beside the destination and rename only on full success, so a failure leaves nothing behind.
    target.parent.mkdir(parents=True, exist_ok=True)
    staging = pathlib.Path(tempfile.mkdtemp(prefix=f".{name}-", dir=target.parent))
    try:
        build(source, staging, name, args, template_database.group(1))
        staging.rename(target)
    except BaseException:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    print("Created", target)
    print("Next: cd", target, "&& make setup")


def build(source, target, name, args, old):
    shutil.copytree(source, target, dirs_exist_ok=True, ignore=lambda _, names: [
        n for n in names if n in EXCLUDED or (n.startswith(".env.") and n != ".env.example")])
    for spot in spots(name, args.title, args.title_en):
        rewrite(target, *spot)
    # .env.example mirrors what setup writes: four login URLs on the project database.
    env_example = target / ".env.example"
    text = env_example.read_text()
    if len(re.findall(rf"\b{old}\b", text)) != 4 or len(re.findall(rf"\b{old}_", text)) != 4:
        raise SystemExit(f".env.example: expected four {old} URLs")
    env_example.write_text(re.sub(rf"\b{old}(?=\b|_)", name.replace("-", "_"), text))

    formatter = source / "frontend/admin/node_modules/.bin/prettier"
    if formatter.exists():
        subprocess.run([str(formatter), "--config", str(source / "frontend/admin/.prettierrc.json"), "--write",
                        str(target / "frontend/admin/src/config.ts")], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["git", "init", "-b", "main", str(target)], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    sys.exit(main())
