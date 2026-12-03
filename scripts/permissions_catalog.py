#!/usr/bin/env python3
"""Assemble the admin permission directory from the compiler-executed route snapshot.

No database, network or inferred directory names. This command never grants permissions;
built-in role grants belong to IAM's catalog synchronization. It also writes the frontend's
permission constants (`frontend/admin/src/api/generated/permissions.ts`) from the same catalog.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DIRECTORY = ROOT / "contracts/admin"
FRONTEND = ROOT / "frontend/admin/src/api/generated/permissions.ts"
METHODS = {"GET", "HEAD", "OPTIONS", "POST", "PUT", "PATCH", "DELETE", "*"}
CODE = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9:_-]{0,199}\Z")


def builtin_role_rules():
    """The one product-owned policy for the persisted built-in staff roles.

    These selectors compile only through IAM's BuiltinRoles. The route snapshot is not a
    seed program and may not inject roles or implicit menu ancestry.
    """

    def exact(*codes):
        return [{"kind": "exact", "value": c} for c in codes]

    def tree(*roots):
        return [{"kind": "subtree", "value": c} for c in roots]

    def role(key, name, scope, allow, deny=()):
        return {"key": key, "name": name, "scope_type": scope,
                "restrict_to_pool": scope == "tenant", "allow": allow, "deny": list(deny)}

    read = [{"kind": "read"}]
    # Declared in display priority: a staff member is shown as the first one they hold.
    return [
        role("platform_admin", "平台管理员", "platform", tree("platform", "catalog", "admin")),
        role("security_officer", "平台安全官", "platform",
             [{"kind": "read_subtree", "value": "admin:rbac"}]
             + exact("admin:logs", "admin:rbac:employees:create", "admin:rbac:employees:update",
                     "admin:rbac:employees:delete", "admin:rbac:employees:password",
                     "admin:rbac:employees:assign_roles:manage", "catalog:tenants:read")),
        role("platform_auditor", "平台审计员", "platform", read),
        role("tenant_owner", "租户所有者", "tenant", [{"kind": "pool"}]),
        role("tenant_admin", "租户管理员", "tenant", [{"kind": "pool"}], tree("admin:rbac:owners")),
        role("viewer", "租户只读成员", "tenant", read),
    ]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def assemble(fragment, root=None):
    require(fragment.get("schema") == "flare.admin.routes/v1"
            and fragment.get("surface") == "platform", "invalid platform route schema")
    sources = fragment.get("source_files")
    require(isinstance(sources, dict) and sources, "route source provenance missing")
    for name, digest in sources.items():
        path = Path(name)
        require(not path.is_absolute() and ".." not in path.parts
                and re.fullmatch("[0-9a-f]{64}", digest), "invalid source pin")
        if root is not None:
            require(hashlib.sha256((root / path).read_bytes()).hexdigest() == digest,
                    f"route snapshot source drift: {name}; regenerate the Rust snapshot")
    permissions, references = {}, []
    forbidden = set()
    for row in fragment.get("routes") or []:
        require(row.get("method") in METHODS and isinstance(row.get("path"), str)
                and row["path"].startswith("/"), "invalid route identity")
        require(all(isinstance(row.get(k), bool) for k in ("write", "platform_only", "bypass", "public")),
                "route semantics must be explicit booleans")
        code = row.get("permission")
        if code is None:
            require(row["bypass"], "non-bypass route has no permission")
            continue
        require(isinstance(code, str) and CODE.fullmatch(code), "invalid permission code")
        if row["bypass"] or row["public"]:
            continue
        item = permissions.setdefault(code, {"code": code, "read_only": True,
                                             "platform_only": True, "surfaces": ["platform"]})
        item["read_only"] &= not row["write"]
        item["platform_only"] &= row["platform_only"]
        references.append({"surface": "platform", "method": row["method"], "path": row["path"],
                           "permission": code, "write": row["write"],
                           "platform_only": row["platform_only"]})
    require(permissions, "routes must not be empty")
    for key in ("platform_only_permission_roots", "iam_platform_only_roots"):
        extra = fragment.get(key, [])
        require(isinstance(extra, list) and all(isinstance(c, str) and CODE.fullmatch(c) for c in extra),
                "invalid platform-only roots")
        forbidden.update(c.lower() for c in extra)
    for item in permissions.values():
        code = item["code"].lower()
        item["platform_only"] |= any(code == p or code.startswith(p + ":") for p in forbidden)
    references.sort(key=lambda row: (row["path"], row["method"], row["permission"]))
    return {
        "schema": "flare.admin.permissions/v1", "version": 1,
        "permissions": [permissions[c] for c in sorted(permissions)],
        "routes": references, "platform_only_roots": sorted(forbidden),
        "retired_codes": [], "source_files": dict(sorted(sources.items())),
        "builtin_roles": builtin_role_rules(),
    }


def render(value):
    return (json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode()


def render_frontend(catalog):
    """TypeScript constants for every catalog code; names are the code upper-cased with `:`/`-` as `_`."""
    names = {}
    for item in catalog["permissions"]:
        name = re.sub(r"[^A-Z0-9]", "_", item["code"].upper())
        require(name not in names, f"permission constant collision: {name}")
        names[name] = item["code"]
    rows = "".join(f"  {name}: '{code}',\n" for name, code in names.items())
    return ("// @generated by scripts/permissions_catalog.py from contracts/admin/permissions.catalog.json."
            " Do not edit.\n"
            f"export const PERMISSIONS = {{\n{rows}}} as const;\n\n"
            "export type PermissionCode = (typeof PERMISSIONS)[keyof typeof PERMISSIONS];\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--write", action="store_true")
    action.add_argument("--check", action="store_true")
    args = parser.parse_args()
    fragment = json.loads((DIRECTORY / "fragments" / "platform-routes.json").read_bytes())
    value = assemble(fragment, ROOT)
    content = render(value)
    path = DIRECTORY / "permissions.catalog.json"
    constants = render_frontend(value)
    if args.write:
        path.write_bytes(content)
        FRONTEND.parent.mkdir(parents=True, exist_ok=True)
        FRONTEND.write_bytes(constants)
    else:
        require(path.is_file() and path.read_bytes() == content,
                "permission catalog drift; review route changes before --write")
        require(FRONTEND.is_file() and FRONTEND.read_bytes() == constants,
                "frontend permission constants drift; run `make contract`")
    print(f"PASS: admin permission catalog: {len(value['permissions'])} codes / {len(value['routes'])} guarded routes")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, TypeError) as error:
        raise SystemExit(str(error)) from None
