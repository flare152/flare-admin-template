#!/bin/sh
# Runs once on an empty Postgres volume: the four purpose logins, the cluster roles and an
# empty database owned by the migrate login. Passwords come from the compose environment.
set -eu
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres <<SQL
CREATE ROLE flare_admin_api LOGIN PASSWORD '${FLARE_API_PASSWORD}';
CREATE ROLE flare_admin_worker LOGIN PASSWORD '${FLARE_WORKER_PASSWORD}';
CREATE ROLE flare_admin_reader LOGIN PASSWORD '${FLARE_READER_PASSWORD}';
CREATE ROLE flare_admin_migrate LOGIN PASSWORD '${FLARE_MIGRATE_PASSWORD}';
SQL
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres -f /flare/db-roles.sql
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname postgres <<SQL
GRANT platform_api TO flare_admin_api WITH INHERIT TRUE;
GRANT platform_worker TO flare_admin_worker WITH INHERIT TRUE;
GRANT platform_reader TO flare_admin_reader WITH INHERIT TRUE;
GRANT platform_migrate TO flare_admin_migrate WITH INHERIT TRUE, SET TRUE;
CREATE DATABASE flare_admin OWNER flare_admin_migrate;
SQL
