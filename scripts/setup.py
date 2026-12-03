#!/usr/bin/env python3
"""Prepare a local development database and .env without overwriting existing configuration.

Runs against a local PostgreSQL 16+ (PGHOST / PGPORT, default localhost:5432) where the current
OS user (or PGUSER) may create roles and databases. It creates four purpose logins, the cluster roles, an empty database owned by the
migrate login, initializes the schema (`flare-admin initialize` runs every context crate's
`api::SCHEMA` and `api::SEEDS` in one transaction; there is no SQL file to apply by hand) and
creates the platform administrator. Existing .env values are kept; an existing database is
only validated, never reset.
"""
import base64
import getpass
import os
import pathlib
import re
import secrets
import subprocess
import urllib.parse

ROOT = pathlib.Path(__file__).resolve().parents[1]
ENV_FILE = ROOT / ".env"
# Database name and login prefix; scripts/create-project.py rewrites this line.
DATABASE = "flare_admin"
LOGINS = {"api": f"{DATABASE}_api", "worker": f"{DATABASE}_worker",
          "reader": f"{DATABASE}_reader", "migrator": f"{DATABASE}_migrate"}


def signing_key():
    der = subprocess.check_output(["openssl", "genpkey", "-algorithm", "ed25519", "-outform", "DER"])
    return base64.b64encode(der).decode()


HOST = os.getenv("PGHOST", "localhost")
PORT = os.getenv("PGPORT", "5432")


def url(login, password):
    return f"postgresql://{login}:{urllib.parse.quote(password)}@{HOST}:{PORT}/{DATABASE}"


def create_env():
    passwords = {purpose: secrets.token_urlsafe(24) for purpose in LOGINS}
    values = {
        "DATABASE_URL": url(LOGINS["api"], passwords["api"]),
        "FLARE_PLATFORM_WORKER_DATABASE_URL": url(LOGINS["worker"], passwords["worker"]),
        "FLARE_PLATFORM_READER_DATABASE_URL": url(LOGINS["reader"], passwords["reader"]),
        "FLARE_PLATFORM_MIGRATE_DATABASE_URL": url(LOGINS["migrator"], passwords["migrator"]),
        "FLARE_IAM_SIGNING_KEY": signing_key(),
        "FLARE_IAM_KEY_ID": "iam-1",
        "BOOTSTRAP_PASSWORD": secrets.token_urlsafe(18),
        "BIND_ADDRESS": "127.0.0.1:8088",
        "RUST_LOG": "info",
        "APP_MODE": "multi",
        "APP_DEFAULT_TENANT": "default",
        "APP_ENTRY_HOSTS": "localhost,127.0.0.1",
    }
    with ENV_FILE.open("x") as output:
        os.chmod(ENV_FILE, 0o600)
        output.write("\n".join(f"{k}={v}" for k, v in values.items()) + "\n")
    print("Created .env with random secrets (mode 0600). The platform_admin password is BOOTSTRAP_PASSWORD.")


def read_env():
    return dict(line.split("=", 1) for line in ENV_FILE.read_text().splitlines()
                if "=" in line and not line.startswith("#"))


def psql(sql, database="postgres", env=None):
    return subprocess.check_output(["psql", "-v", "ON_ERROR_STOP=1", "-d", database, "-tAc", sql],
                                   env=env, text=True).strip()


def main():
    if ENV_FILE.exists():
        print("Using existing .env; credentials will not be changed.")
    else:
        create_env()
    values = read_env()
    admin_env = {**os.environ, "PGHOST": HOST, "PGPORT": PORT,
                 "PGUSER": os.getenv("PGUSER", getpass.getuser())}
    for purpose, login in LOGINS.items():
        key = {"api": "DATABASE_URL", "worker": "FLARE_PLATFORM_WORKER_DATABASE_URL",
               "reader": "FLARE_PLATFORM_READER_DATABASE_URL",
               "migrator": "FLARE_PLATFORM_MIGRATE_DATABASE_URL"}[purpose]
        password = urllib.parse.unquote(urllib.parse.urlparse(values[key]).password or "")
        if not re.fullmatch(r"[A-Za-z0-9_-]+", password):
            raise SystemExit(f"{key} must carry a URL-safe password")
        if psql(f"SELECT 1 FROM pg_roles WHERE rolname='{login}'", env=admin_env) != "1":
            psql(f"CREATE ROLE {login} LOGIN PASSWORD '{password}'", env=admin_env)
    roles = subprocess.check_output(
        ["cargo", "run", "--quiet", "-p", "flare-admin", "--", "db-roles",
         "--api", LOGINS["api"], "--worker", LOGINS["worker"],
         "--reader", LOGINS["reader"], "--migrator", LOGINS["migrator"]], cwd=ROOT, text=True)
    subprocess.run(["psql", "-v", "ON_ERROR_STOP=1", "-d", "postgres", "-q"], input=roles,
                   text=True, env=admin_env, check=True)
    if psql(f"SELECT 1 FROM pg_database WHERE datname='{DATABASE}'", env=admin_env) != "1":
        subprocess.run(["createdb", "-O", LOGINS["migrator"], DATABASE], env=admin_env, check=True)
        print("Created database:", DATABASE)
    run_env = {**os.environ, "DATABASE_URL": values["FLARE_PLATFORM_MIGRATE_DATABASE_URL"]}
    subprocess.run(["cargo", "run", "--quiet", "-p", "flare-admin", "--", "initialize"],
                   cwd=ROOT, env=run_env, check=True)
    subprocess.run(["cargo", "run", "--quiet", "-p", "flare-admin", "--", "bootstrap"],
                   cwd=ROOT, check=True)
    subprocess.run(["npm", "ci"], cwd=ROOT / "frontend/admin", check=True)
    print("Ready. Run make dev and make web in two terminals, then open http://localhost:5188")


if __name__ == "__main__":
    main()
