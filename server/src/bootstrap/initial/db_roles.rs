//! `flare-console db-roles`: the platform's cluster roles as SQL (v4 R4). The statements live in
//! `resources/db-roles.sql`, their only source; an administrator runs the output before the
//! platform initializer. The command never connects to a database and never carries a password.

/// Cluster-wide, idempotent definitions of the eight NOLOGIN context owners and the
/// `platform_api`, `platform_worker`, `platform_reader` and `platform_migrate` login roles.
pub const SQL: &str = include_str!("../../../resources/db-roles.sql");

/// The roles `SQL` defines. A login role joined to them must be none of them.
pub const ROLES: [&str; 12] = [
    "platform_kernel_owner",
    "platform_iam_owner",
    "platform_catalog_owner",
    "platform_audit_owner",
    "platform_notices_owner",
    "platform_dictionary_owner",
    "platform_files_owner",
    "platform_asset_owner",
    "platform_api",
    "platform_worker",
    "platform_reader",
    "platform_migrate",
];

/// An existing login role named on the command line: `^[a-z_][a-z0-9_]{0,62}$` and not one of
/// [`ROLES`], so it can be written as a quoted identifier without escaping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginRole(String);

impl LoginRole {
    /// `flag` names the option in the error.
    pub fn parse(flag: &str, value: &str) -> anyhow::Result<Self> {
        let bytes = value.as_bytes();
        let valid = matches!(bytes.first(), Some(b'a'..=b'z' | b'_'))
            && bytes.len() <= 63
            && bytes
                .iter()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'));
        anyhow::ensure!(
            valid,
            "{flag} must match ^[a-z_][a-z0-9_]{{0,62}}$ (an existing login role)"
        );
        anyhow::ensure!(
            !ROLES.contains(&value),
            "{flag} must name an existing login role, not the platform role {value}"
        );
        Ok(Self(value.to_owned()))
    }

    fn quoted(&self) -> String {
        format!("\"{}\"", self.0)
    }
}

/// The existing login roles that act as the platform roles. The API, the worker and the reader
/// are different logins (C16), so a compromised API process holds none of the worker's grants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logins {
    pub api: Option<LoginRole>,
    pub worker: Option<LoginRole>,
    pub reader: Option<LoginRole>,
    pub migrator: Option<LoginRole>,
}

impl Logins {
    /// No login stands for two platform roles.
    pub fn distinct(&self) -> bool {
        let named: Vec<_> = [&self.api, &self.worker, &self.reader, &self.migrator]
            .into_iter()
            .flatten()
            .collect();
        named
            .iter()
            .enumerate()
            .all(|(i, role)| !named[..i].contains(role))
    }
}

/// [`SQL`], then the memberships through which existing login roles act as the platform roles.
/// Each carries INHERIT (and the migrator SET) explicitly, independent of the login's own INHERIT
/// attribute, because the migrator must reach every owner and the runtimes their privileges.
pub fn render(logins: &Logins) -> String {
    let mut sql = SQL.to_owned();
    for (role, login) in [
        ("platform_api", &logins.api),
        ("platform_worker", &logins.worker),
        ("platform_reader", &logins.reader),
    ] {
        if let Some(login) = login {
            sql.push_str(&format!(
                "GRANT {role} TO {} WITH INHERIT TRUE;\n",
                login.quoted()
            ));
        }
    }
    if let Some(migrator) = &logins.migrator {
        sql.push_str(&format!(
            "GRANT platform_migrate TO {} WITH INHERIT TRUE, SET TRUE;\n",
            migrator.quoted()
        ));
    }
    sql
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The complete output for `db-roles --api a --worker w --reader q --migrator m`; a change to the role SQL
    /// is a reviewed change to this snapshot.
    const SNAPSHOT: &str = r#"-- Platform database roles (v4 R4), cluster-wide and idempotent. `flare-console db-roles` prints
-- this file, the only source of the role SQL, for an administrator to run before the platform
-- initializer (scripts/platform_db.py does so for test and development servers). The
-- initializer never creates roles; the initial schema references these.
--
-- platform_<context>_owner: NOLOGIN, owns its context schema and every object in it.
-- platform_api, platform_worker, platform_reader, platform_migrate: LOGIN without a password (no scram secret, so
-- no authentication) and without CONNECT. Existing login roles act as them through membership
-- until the installer gives them passwords and moves the connection strings to them (R6-2).
-- The API and the worker connect as different logins; platform_reader only SELECTs (query routes).
-- platform_migrate is a member of every owner (INHERIT and SET), so the migrator can create a
-- context schema and objects owned by that context.
--
-- A role that exists is kept and only a deviating attribute is reset; passwords are never
-- touched, so a second run changes nothing.
DO $roles$
DECLARE
    owners CONSTANT text[] := ARRAY[
        'platform_kernel_owner', 'platform_iam_owner', 'platform_catalog_owner',
        'platform_audit_owner', 'platform_notices_owner', 'platform_dictionary_owner',
        'platform_files_owner', 'platform_asset_owner'];
    logins CONSTANT text[] := ARRAY['platform_api', 'platform_worker', 'platform_reader', 'platform_migrate'];
    role_name text;
BEGIN
    IF current_setting('server_version_num')::int < 160000 THEN
        RAISE EXCEPTION 'platform database roles need PostgreSQL 16 or later (membership INHERIT and SET options)';
    END IF;
    FOREACH role_name IN ARRAY owners LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format('CREATE ROLE %I NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE '
                           'NOREPLICATION NOBYPASSRLS', role_name);
        END IF;
    END LOOP;
    FOREACH role_name IN ARRAY logins LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format('CREATE ROLE %I LOGIN PASSWORD NULL NOSUPERUSER NOCREATEDB '
                           'NOCREATEROLE NOREPLICATION NOBYPASSRLS', role_name);
        END IF;
    END LOOP;
    FOR role_name IN
        SELECT rolname FROM pg_roles
        WHERE rolname = ANY (owners || logins)
          AND (rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls
               OR (rolcanlogin AND rolname = ANY (owners)))
    LOOP
        EXECUTE format('ALTER ROLE %I NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION '
                       'NOBYPASSRLS', role_name)
            || CASE WHEN role_name = ANY (owners) THEN ' NOLOGIN' ELSE '' END;
    END LOOP;
    FOREACH role_name IN ARRAY owners LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_auth_members
            WHERE roleid = to_regrole(role_name) AND member = to_regrole('platform_migrate')
              AND inherit_option AND set_option)
        THEN
            EXECUTE format('GRANT %I TO platform_migrate WITH INHERIT TRUE, SET TRUE', role_name);
        END IF;
    END LOOP;
END
$roles$;
GRANT platform_api TO "a" WITH INHERIT TRUE;
GRANT platform_worker TO "w" WITH INHERIT TRUE;
GRANT platform_reader TO "q" WITH INHERIT TRUE;
GRANT platform_migrate TO "m" WITH INHERIT TRUE, SET TRUE;
"#;

    fn role(value: &str) -> LoginRole {
        LoginRole::parse("--api", value).unwrap()
    }

    #[test]
    fn db_roles_output_snapshot() {
        let all = Logins {
            api: Some(role("a")),
            worker: Some(role("w")),
            reader: Some(role("q")),
            migrator: Some(role("m")),
        };
        assert_eq!(render(&all), SNAPSHOT);
        assert_eq!(render(&Logins::default()), SQL);
        let api_only = Logins {
            api: Some(role("flare_control_api")),
            ..Logins::default()
        };
        assert_eq!(
            render(&api_only).strip_prefix(SQL),
            Some("GRANT platform_api TO \"flare_control_api\" WITH INHERIT TRUE;\n")
        );
        let migrator_only = Logins {
            migrator: Some(role("flare_control_migrator")),
            ..Logins::default()
        };
        assert_eq!(
            render(&migrator_only).strip_prefix(SQL),
            Some(
                "GRANT platform_migrate TO \"flare_control_migrator\" WITH INHERIT TRUE, SET TRUE;\n"
            )
        );
    }

    #[test]
    fn one_login_never_stands_for_two_platform_roles() {
        let shared = Logins {
            api: Some(role("r")),
            worker: Some(role("r")),
            ..Logins::default()
        };
        assert!(!shared.distinct());
        assert!(Logins::default().distinct());
    }

    #[test]
    fn db_roles_sql_defines_every_role_without_a_password() {
        for name in ROLES {
            assert!(SQL.contains(&format!("'{name}'")), "{name} is not defined");
        }
        assert!(
            !SQL.contains("PASSWORD '"),
            "the role SQL must never carry a password"
        );
        assert!(
            !SQL.contains("ON DATABASE"),
            "the role SQL grants no database access"
        );
    }

    #[test]
    fn db_roles_accept_login_role_identifiers() {
        let longest = format!("_{}", "a9".repeat(31));
        assert_eq!(longest.len(), 63);
        for value in ["r", "_", "flare_control_app", "role_2", longest.as_str()] {
            assert_eq!(role(value).quoted(), format!("\"{value}\""));
        }
    }

    #[test]
    fn db_roles_reject_invalid_identifiers() {
        let too_long = "a".repeat(64);
        for value in [
            "",
            "R",
            "Role",
            "1role",
            "9",
            "a-b",
            "a b",
            "a\"b",
            "a;b",
            "a'b",
            "a.b",
            "rôle",
            "\"r\"",
            too_long.as_str(),
        ] {
            let error = LoginRole::parse("--migrator", value).unwrap_err();
            assert!(
                error.to_string().contains("--migrator must match"),
                "{value:?}"
            );
        }
        for value in ROLES {
            let error = LoginRole::parse("--api", value).unwrap_err();
            assert!(
                error.to_string().contains("not the platform role"),
                "{value}"
            );
        }
    }
}
