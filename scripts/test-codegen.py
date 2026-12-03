#!/usr/bin/env python3
"""Generate examples/modules/article.json into a throwaway copy of this template and run its gates.

The copy holds the working tree's tracked and unignored files, so uncommitted changes are tested.
In the copy it runs the user's post-generate steps (`cargo check --workspace` to record the crate
in Cargo.lock, `make contract`) and then the gates: cargo check / clippy -D warnings / fmt, the
generated crate's and the server's tests, the architecture, i18n, permission catalog and
Management contract checks, and the frontend format check, i18n test, `npm test` and
`npm run build`. `--pg` also runs the initial-schema, runtime-pool and the generated context's
CRUD PostgreSQL suites through scripts/test-pg.py (private clusters on 19886/19887, never
5432/5433, no containers).

The frontend reuses this template's node_modules through a symlink; Cargo builds into a
temporary CARGO_TARGET_DIR. The copy and its target are deleted on exit, also on failure.
Usage: python3 scripts/test-codegen.py [--pg]   (or make test-codegen)
"""
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
SPEC = "examples/modules/article.json"


def run(command, cwd, env):
    print(f"$ {' '.join(command)}", flush=True)
    code = subprocess.run(command, cwd=cwd, env=env).returncode
    if code:
        raise SystemExit(f"FAIL ({code}): {' '.join(command)}")


def copy_tree(target):
    listed = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
                            cwd=ROOT, check=True, capture_output=True).stdout
    for name in filter(None, listed.decode().split("\0")):
        source = ROOT / name
        if not source.is_file():
            continue  # deleted in the working tree
        destination = target / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, destination)


def main():
    pg = sys.argv[1:] == ["--pg"]
    if sys.argv[1:] not in ([], ["--pg"]):
        raise SystemExit(__doc__)
    modules = ROOT / "frontend/admin/node_modules"
    if not modules.is_dir():
        raise SystemExit("frontend/admin/node_modules missing; run npm ci in frontend/admin first")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # still runs the cleanup below
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="flare-codegen-e2e."))
    project, target = scratch / "project", scratch / "target"
    try:
        copy_tree(project)
        (project / "frontend/admin/node_modules").symlink_to(modules)
        target.mkdir()
        (project / "target").symlink_to(target)  # scripts/test-pg.py runs target/debug/flare-admin
        env = {**os.environ, "RUSTC_WRAPPER": "", "CARGO_TARGET_DIR": str(target)}
        web = project / "frontend/admin"
        steps = [
            (["cargo", "run", "--locked", "-q", "-p", "flare-codegen", "--", "--spec", SPEC,
              "--write"], project),
            # The user's post-generate steps.
            (["cargo", "check", "--workspace"], project),
            (["make", "contract"], project),
            # Gates.
            (["cargo", "check", "--locked", "--workspace", "--all-targets"], project),
            (["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D",
              "warnings"], project),
            (["cargo", "fmt", "--all", "--check"], project),
            (["cargo", "test", "--locked", "-p", "flare-admin-article", "-p", "flare-admin"],
             project),
            (["python3", "scripts/check-architecture.py"], project),
            (["python3", "scripts/check-i18n.py"], project),
            (["python3", "scripts/permissions_catalog.py", "--check"], project),
            (["python3", "scripts/management_contract.py", "--check"], project),
            (["npm", "run", "format:check"], web),
            (["npm", "run", "test:i18n"], web),
            (["npm", "test"], web),
            (["npm", "run", "build"], web),
        ]
        if pg:
            steps += [(["python3", "scripts/test-pg.py", "initial_schema"], project),
                      (["python3", "scripts/test-pg.py", "pools"], project),
                      (["python3", "scripts/test-pg.py", "article_pg"], project)]
        for command, cwd in steps:
            run(command, cwd, env)
        print(f"PASS: {SPEC} generated into a template copy and passed {len(steps) - 3} gates")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    main()
