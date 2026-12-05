#!/usr/bin/env python3
"""Run every ignored PostgreSQL test against private, throwaway clusters.

Creates two host-native PostgreSQL clusters with initdb in a fresh temporary directory, both
listening only on 127.0.0.1 with trust authentication:

- 19886: the platform cluster. It carries the platform roles (`flare-admin db-roles`) and one
  owned database per test binary. Its socket directory is the temporary directory itself,
  named /private/tmp/flare-id-lease.* as the ID lease test requires.
- 19887: a bare cluster without platform roles, for the runtime pool test that creates them.

Each test binary runs on its own, one test thread at a time. Both clusters and the temporary
directory are removed on exit, also on failure or Ctrl-C. The script never connects to another
cluster, never uses port 5432 or 5433 and never starts containers: the podman VM clock drifts,
which breaks ID leases. It refuses to start when 19886 or 19887 is already taken.

PostgreSQL 16+ binaries come from PG_BIN, else /opt/homebrew/opt/postgresql@18/bin, else PATH.
Usage: python3 scripts/test-pg.py [name-filter]   (or make test-pg)
"""
import os
import pathlib
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
ADMIN_BINARY = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "debug/flare-admin"
PLATFORM_PORT = 19886  # fixed by kernel_scheduler_pg and settings_domain_parent_pg
BARE_PORT = 19887
HOST = "127.0.0.1"
SOCKET_PARENT = "/private/tmp"  # the ID lease test accepts only /private/tmp/flare-id-lease.*


def pg_bin():
    for candidate in (os.getenv("PG_BIN"), "/opt/homebrew/opt/postgresql@18/bin"):
        if candidate and (pathlib.Path(candidate) / "initdb").exists():
            return pathlib.Path(candidate)
    found = shutil.which("initdb")
    if not found:
        raise SystemExit("initdb not found; set PG_BIN to a PostgreSQL 16+ bin directory")
    return pathlib.Path(found).parent


BIN = pg_bin()
# Without a valid LC_ALL the macOS postmaster aborts with "became multithreaded during startup".
PG_ENV = {**os.environ, "LC_ALL": "C"}


def port_taken(port):
    with socket.socket() as probe:
        return probe.connect_ex((HOST, port)) == 0


class Cluster:
    def __init__(self, root, name, port, sockets):
        self.data = root / name
        self.port = port
        self.sockets = sockets
        self.started = False

    def start(self):
        subprocess.run([BIN / "initdb", "-D", self.data, "-U", "postgres", "-A", "trust",
                        "-E", "UTF8", "--locale=C", "--no-sync"],
                       check=True, stdout=subprocess.DEVNULL, env=PG_ENV)
        options = (f"-c listen_addresses={HOST} -p {self.port} "
                   f"-c unix_socket_directories={self.sockets} -c fsync=off "
                   "-c max_connections=200 -c timezone=UTC")
        log = self.data / "server.log"
        started = subprocess.run([BIN / "pg_ctl", "-D", self.data, "-o", options, "-w",
                                  "-l", log, "start"], stdout=subprocess.DEVNULL, env=PG_ENV)
        if started.returncode:
            raise SystemExit(f"cluster on {self.port} did not start:\n{log.read_text()}")
        self.started = True

    def stop(self):
        if self.started:
            subprocess.run([BIN / "pg_ctl", "-D", self.data, "-m", "immediate", "stop"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=PG_ENV)
            self.started = False

    def url(self, user="postgres", database="postgres"):
        return f"postgres://{user}@{HOST}:{self.port}/{database}"

    def psql(self, sql, database="postgres"):
        subprocess.run([BIN / "psql", "-h", HOST, "-p", str(self.port), "-U", "postgres",
                        "-d", database, "-q", "-v", "ON_ERROR_STOP=1"],
                       input=sql, text=True, check=True, stdout=subprocess.DEVNULL)


def owned_database(cluster, database, comment, owner="postgres"):
    cluster.psql(f"CREATE DATABASE {database} OWNER {owner};\n"
                 f"COMMENT ON DATABASE {database} IS '{comment}';\n")


def context_database(cluster, database, comment, migrator, runtime, scratch):
    """Roles, a database owned by the migrate login, and the initialized model."""
    cluster.psql(f"CREATE ROLE {migrator} LOGIN; GRANT platform_migrate TO {migrator};\n"
                 f"CREATE ROLE {runtime} LOGIN; GRANT platform_api TO {runtime};"
                 f" GRANT platform_worker TO {runtime};\n")
    owned_database(cluster, database, comment, migrator)
    # Run outside the repository so the binary does not load the developer's .env.
    subprocess.run([ADMIN_BINARY, "initialize"], cwd=scratch, check=True,
                   env={**os.environ, "DATABASE_URL": cluster.url(migrator, database)},
                   stdout=subprocess.DEVNULL)


SAD_FIXTURE = """
CREATE SCHEMA codex_sad_fixture;
CREATE TABLE codex_sad_fixture.epoch(singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
  owner text NOT NULL, epoch text NOT NULL);
INSERT INTO codex_sad_fixture.epoch(owner,epoch) VALUES('{owner}','{epoch}');
-- Signals that an insert runs after the replacement's delete, then faults on the fault host.
CREATE FUNCTION codex_sad_fixture.fault() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  IF current_setting('codex.sad_observe',true)='on'
     AND NOT EXISTS(SELECT 1 FROM platform_iam.flare_login_domains d
                    WHERE d.xmin<>xid(pg_current_xact_id())) THEN
    PERFORM pg_advisory_lock(-4830310001);
    IF NEW.hostname LIKE 'fault-%' THEN
      PERFORM pg_advisory_lock(-4830310003);
      RAISE EXCEPTION 'owned SAD fault';
    END IF;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER codex_sad_fault BEFORE INSERT ON platform_iam.flare_login_domains
  FOR EACH ROW EXECUTE FUNCTION codex_sad_fixture.fault();
GRANT USAGE ON SCHEMA codex_sad_fixture TO platform_api;
GRANT SELECT ON codex_sad_fixture.epoch TO platform_api;
"""


def cargo_test(args, env):
    """Exit code of one test binary; a binary that runs no ignored test counts as a failure."""
    command = ["cargo", "test", "--locked", *args, "--", "--ignored", "--test-threads=1"]
    run = subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           text=True, env={**os.environ, "RUSTC_WRAPPER": "", **env})
    ran = False
    for line in run.stdout:
        sys.stdout.write(line)
        ran |= line.startswith("test result: ok.") and not line.startswith("test result: ok. 0 ")
    return run.wait() or (0 if ran else 1)


def suites(platform, bare, scratch):
    """(name, fixture, cargo arguments, environment) for every ignored PG test binary."""
    admin = platform.url()

    def nonce():
        return secrets.token_hex(8)

    def context(lane):
        n = nonce()
        database, owner = f"codex_context_{lane}_{n}", f"codex-r4-context:{n}:{lane}"
        migrator, runtime = f"ctx_{lane}_mig_{n}", f"ctx_{lane}_rt_{n}"
        context_database(platform, database, owner, migrator, runtime, scratch)
        return database, owner, migrator, runtime

    def id_lease():
        owned_database(platform, "id_lease_test", "flare-owned-id-lease-functional")
        return {"FLARE_CORE_ID_LEASE_TEST_PG_URL":
                f"postgres://postgres@localhost/id_lease_test?host={platform.sockets}"
                f"&port={platform.port}"}

    def pools():
        owned_database(bare, "flare_pool_test_1", "flare-runtime-pool-owned/v1")
        return {"FLARE_POOL_TEST_URL": bare.url(database="flare_pool_test_1")}

    def initial():
        owned_database(platform, "flare_initial_test_1", "flare-initial-owned/v1",
                       "platform_migrate")
        return {"FLARE_INITIAL_TEST_URL": platform.url(database="flare_initial_test_1")}

    def audit():
        database, owner, migrator, runtime = context("c7")
        return {"PLATFORM_CONTEXT_TEST_DATABASE_URL": platform.url(runtime, database),
                "PLATFORM_CONTEXT_TEST_OWNER": owner,
                "PLATFORM_CONTEXT_TEST_DATABASE_OWNER": migrator,
                "FLARE_FUNCTIONAL_PG_ADMIN_URL": admin}

    def scheduler():
        database, owner, migrator, runtime = context("kj")
        # The template registers no tenant job handler; the scheduler test needs one.
        platform.psql("INSERT INTO platform_kernel.job_handlers(handler,platform)"
                      " VALUES('dictionary.statistics',false);", database)
        return {"PLATFORM_CONTEXT_TEST_DATABASE_URL": platform.url(runtime, database),
                "PLATFORM_CONTEXT_TEST_OWNER": owner,
                "PLATFORM_CONTEXT_TEST_DATABASE_OWNER": migrator}

    def runtime_context(lane):
        def fixture():
            database, owner, migrator, runtime = context(lane)
            return {"PLATFORM_CONTEXT_TEST_DATABASE_URL": platform.url(runtime, database),
                    "PLATFORM_CONTEXT_TEST_OWNER": owner,
                    "PLATFORM_CONTEXT_TEST_DATABASE_OWNER": migrator}
        return fixture

    def settings(lane, epoch):
        def fixture():
            database, owner, _, runtime = context(lane)
            platform.psql(SAD_FIXTURE.format(owner=owner, epoch=epoch), database)
            return {"PLATFORM_CONTEXT_TEST_DATABASE_URL": platform.url(runtime, database),
                    "PLATFORM_CONTEXT_TEST_DATABASE_OWNER": owner,
                    "PLATFORM_CONTEXT_TEST_EPOCH": epoch}
        return fixture

    def catalog():
        n = nonce()
        database = f"flare_catalog_test_{n}"
        migrator, runtime = f"cat_mig_{n}", f"cat_rt_{n}"
        owner = f"codex-r4-permission-catalog:{database}"
        context_database(platform, database, owner, migrator, runtime, scratch)
        # The catalog tests watch the other backends of their database in pg_stat_activity.
        platform.psql(f"GRANT pg_read_all_stats TO {migrator};")
        return {"PERMISSION_CATALOG_ADMIN_URL": platform.url(migrator, database),
                "PERMISSION_CATALOG_RUNTIME_URL": platform.url(runtime, database),
                "PERMISSION_CATALOG_OWNER": owner}

    server = ["-p", "flare-admin", "--test"]
    yield "id_lease", id_lease, ["-p", "flare-admin-kernel", "--lib", "persistence::id_lease"]
    yield "pools", pools, ["-p", "flare-admin", "--lib", "bootstrap::wire::pools"]
    yield "initial_schema", initial, ["-p", "flare-admin", "--lib", "bootstrap::initial::schema"]
    yield "audit_postgres", audit, ["-p", "flare-admin-audit", "--test", "audit_postgres"]
    yield "kernel_scheduler_pg", scheduler, [*server, "kernel_scheduler_pg"]
    yield "tenancy_pg", runtime_context("tn"), [*server, "tenancy_pg"]
    for lane, epoch, case in (("sad_basic", "initial", "basic"),
                              ("sad_basic", "fk_removed_fixture", "basic"),
                              ("sad_cancel", "initial", "cancel")):
        yield (f"settings_domain_parent_pg[{lane}/{epoch}]", settings(lane, epoch),
               [*server, "settings_domain_parent_pg", f"settings_domain_parent_{case}_postgres"])
    yield ("staff_expiry_business_pg", lambda: {"FLARE_FUNCTIONAL_PG_ADMIN_URL": admin},
           [*server, "staff_expiry_business_pg"])
    yield ("staff_mfa_business_pg",
           lambda: {"MFA_TEST_OWNED_CLUSTER": "scan-platform-staff-reauth-v1",
                    "MFA_TEST_ADMIN_URL": admin},
           [*server, "staff_mfa_business_pg"])
    for name in ("permission_catalog_pg", "role_bundle_borrowed_pg", "role_bindings_target_pg"):
        yield name, catalog, [*server, name]
    # Context CRUD suites: the asset example and every module flare-codegen generates.
    yield "asset_pg", runtime_context("cr"), ["-p", "flare-admin-asset", "--test", "asset_pg"]
    # flare-codegen registers each generated context's CRUD suite above this line.


def main():
    selected = sys.argv[1] if len(sys.argv) > 1 else ""
    for port in (PLATFORM_PORT, BARE_PORT):
        if port_taken(port):
            raise SystemExit(f"port {port} is in use; this script only runs its own clusters")
    subprocess.run(["cargo", "build", "--locked", "-p", "flare-admin"], cwd=ROOT, check=True,
                   env={**os.environ, "RUSTC_WRAPPER": ""})
    root = pathlib.Path(tempfile.mkdtemp(prefix="flare-id-lease.", dir=SOCKET_PARENT))
    platform = Cluster(root, "platform", PLATFORM_PORT, root)
    bare = Cluster(root, "bare", BARE_PORT, root)
    scratch = root / "scratch"
    scratch.mkdir()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    results = []
    try:
        platform.start()
        bare.start()
        roles = subprocess.check_output([ADMIN_BINARY, "db-roles"],
                                        cwd=scratch, text=True)
        platform.psql(roles)
        for name, fixture, args in suites(platform, bare, scratch):
            if selected not in name:
                continue
            print(f"== {name}", flush=True)
            code = cargo_test(args, fixture())
            results.append((name, code))
    finally:
        bare.stop()
        platform.stop()
        shutil.rmtree(root, ignore_errors=True)
    print()
    for name, code in results:
        print(f"{'PASS' if code == 0 else 'FAIL'}  {name}")
    if not results:
        raise SystemExit(f"no PG test binary matches {selected!r}")
    if any(code for _, code in results):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
