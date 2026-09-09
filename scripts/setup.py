#!/usr/bin/env python3
"""Initialize local development without overwriting existing configuration."""
import getpass, os, pathlib, re, secrets, subprocess, urllib.parse
root=pathlib.Path(__file__).resolve().parents[1]
env_file=root/".env"
if not env_file.exists():
    user=os.getenv("PGUSER",getpass.getuser())
    values={
        "DATABASE_URL":f"postgresql://{urllib.parse.quote(user)}@localhost/flare_admin",
        "JWT_SECRET":secrets.token_hex(32),
        "BOOTSTRAP_PASSWORD":secrets.token_urlsafe(24),
        "BIND_ADDRESS":"127.0.0.1:8088",
        "RUST_LOG":"info",
        "APP_MODE":"multi",
        "APP_DEFAULT_TENANT":"default",
        "APP_ENTRY_HOSTS":"localhost,127.0.0.1",
        "POSTGRES_PASSWORD":secrets.token_hex(24),
    }
    with env_file.open("x") as output:
        os.chmod(env_file,0o600)
        output.write("\n".join(k+"="+v for k,v in values.items())+"\n")
    print("Created .env with random secrets (mode 0600). Initial password is BOOTSTRAP_PASSWORD in that file.")
else:
    print("Using existing .env; credentials will not be changed.")
values=dict(line.split("=",1) for line in env_file.read_text().splitlines() if "=" in line and not line.startswith("#"))
url=urllib.parse.urlparse(values["DATABASE_URL"])
database=url.path.lstrip("/")
if not re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_]{0,62}",database):
    raise SystemExit("Database name must be a simple PostgreSQL identifier.")
pg={**os.environ,"PGHOST":url.hostname or "localhost","PGPORT":str(url.port or 5432),"PGUSER":urllib.parse.unquote(url.username or getpass.getuser())}
if url.password:pg["PGPASSWORD"]=urllib.parse.unquote(url.password)
exists=subprocess.check_output(["psql","-d","postgres","-tAc",f"SELECT 1 FROM pg_database WHERE datname='{database}'"],env=pg,text=True).strip()
if exists!="1":
    subprocess.run(["createdb",database],env=pg,check=True)
    print("Created database:",database)
subprocess.run(["npm","ci"],cwd=root/"frontend/admin",check=True)
print("Ready. Run make dev and make web in two terminals. Open http://127.0.0.1:5188")
