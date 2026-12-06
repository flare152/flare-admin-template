#!/usr/bin/env python3
"""Assemble the reviewed Management wire contract; reject undocumented routes.

Fragments describe actual serializers, not inferred frontend models. --write is an explicit
contract-review checkpoint, not automatic DTO extraction. --check also detects changes to the
reviewed Rust sources; semantic verification is performed by HTTP response conformance tests.
Neither command builds Rust.
"""
import argparse
import copy
import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DIRECTORY = Path('contracts/management')
ARTIFACT = DIRECTORY / 'management-v1.openapi.json'
LOCK = DIRECTORY / 'management-v1.sources.json'
METHODS = {'get', 'post', 'put', 'patch', 'delete', 'head', 'options'}
VERSION = '1.0.0'

# The same declarations mount axum routes and produce the compiled permission snapshot: the IAM
# rows of flare-admin-http, the platform rows of flare-admin-web and each business module's rows
# (modules/<crate>/src/interface.rs), which the host's table concatenates.
ROUTE_TABLE = 'server/src/interface/http/routes.rs'
IAM_ROUTE_TABLE = 'crates/flare-admin-http/src/iam/mod.rs'
PLATFORM_ROUTE_TABLE = 'crates/flare-admin-web/src/routes.rs'


def route_tables(root=ROOT):
    modules = sorted(p.relative_to(root).as_posix()
                     for p in (root / 'modules').glob('*/src/interface.rs'))
    return (ROUTE_TABLE, IAM_ROUTE_TABLE, PLATFORM_ROUTE_TABLE, *modules)


# The only crate source that may call `.route(`: the router of the route table.
ROUTER = 'crates/flare-admin-http/src/route.rs'
TABLE_ROW = re.compile(
    r'^\s*(?P<method>GET|POST|PUT|PATCH|DELETE) "(?P<path>[^"]+)" => [\w:<>]+, '
    r'(?P<kind>Query|Command), (?P<access>Anonymous|Session|Permission)'
    r'(?:\("(?P<permission>[^"]+)"\))?, \[(?P<flags>[^\]]*)\];$', re.M)


def platform_inventory(source, policies):
    """Check live route declarations against the compiled export in both directions."""
    rows, guarded = [], {}
    for match in TABLE_ROW.finditer(source):
        method, path, kind, access, permission, flags = match.groups()
        if method == 'GET' and kind != 'Query':
            raise ValueError(f'GET must be a query: {path}')
        if (access == 'Permission') != (permission is not None):
            raise ValueError(f'invalid permission declaration: {method} {path}')
        flags = flags.split(', ')
        reason_required = 'AuditReasonRequired' in flags
        if reason_required and (kind != 'Command' or access == 'Anonymous'
                                or not path.startswith('/api/v1/admin/')):
            raise ValueError(f'audit reason requires an authenticated command: {method} {path}')
        if path.startswith('/api/v1/admin/') and access != 'Anonymous':
            suffix = re.sub(r'\{[^}]+\}', '*', path.removeprefix('/api/v1/admin'))
            key = (method, suffix)
            if key in guarded:
                raise ValueError(f'duplicate platform route: {key}')
            guarded[key] = (permission, kind == 'Command', kind == 'Query',
                            'Idempotent' in flags, reason_required)
        if not path.startswith('/api/v1/') or path.endswith('/auth/introspect'):
            continue  # Gateway-only IAM introspection and internal routes.
        auth = 'public-management' if access == 'Anonymous' else 'staff-session-and-route-policy'
        rows.append({
            'method': method, 'path': public_path(path), 'auth': auth,
            'surface': 'platform', 'permission': permission, 'kind': kind.lower(),
            'reason_required': reason_required,
        })
    compiled = {}
    for row in policies:
        key = (row['method'], row['path'])
        if key in compiled:
            raise ValueError(f'duplicate compiled platform route: {key}')
        compiled[key] = (row['permission'], row['write'], row['query'], row['idempotent'],
                         row['reason_required'])
    if guarded != compiled:
        missing = sorted(guarded.keys() - compiled.keys())
        extra = sorted(compiled.keys() - guarded.keys())
        changed = sorted(key for key in guarded.keys() & compiled.keys()
                         if guarded[key] != compiled[key])
        raise ValueError(f'compiled platform policy drift: missing={missing} extra={extra} changed={changed}')
    return rows


def shape(path):
    return re.sub(r'\{[^}]+\}', '{}', path)


def public_schemas(paths, schemas):
    """Retired prototype DTOs do not remain as an unused public SDK surface."""
    def references(node):
        if isinstance(node, dict):
            for key, value in node.items():
                if key == '$ref' and isinstance(value, str) and value.startswith('#/components/schemas/'):
                    yield value.rsplit('/', 1)[-1]
                else:
                    yield from references(value)
        elif isinstance(node, list):
            for child in node:
                yield from references(child)
    needed = set()
    pending = list(references(paths))
    while pending:
        name = pending.pop()
        if name in needed:
            continue
        needed.add(name)
        pending.extend(references(schemas[name]))
    return {name: schemas[name] for name in sorted(needed)}


def public_path(path):
    """The server is the public entry: the contract publishes its own paths."""
    if path.startswith('/api/v1/admin/') or path.startswith('/api/v1/public/'):
        return path
    raise ValueError(f'not an admin API: {path}')


def public_inventory(root=ROOT):
    policies = json.loads((root / 'contracts/admin/fragments/platform-routes.json').read_bytes())['routes']
    return platform_inventory(''.join((root / table).read_text() for table in route_tables(root)),
                              policies)


def target_fragments(paths, inventory):
    """Reviewed DTO fragments are inputs, not routes or runtime compatibility aliases."""
    targets = {}
    for row in inventory:
        key = (row['method'].lower(), shape(row['path']))
        if key in targets:
            raise ValueError(f'duplicate target admin route: {key}')
        targets[key] = row
    result = {}
    for path, operations in paths.items():
        candidate = public_path(path)
        for method, operation in operations.items():
            row = targets.get((method, shape(candidate)))
            if row is None:
                raise ValueError(f'undocumented/retired fragment: {method} {path}')
            op = copy.deepcopy(operation)
            parameters = op.get('parameters', [])
            documented_reason = any(p['in'] == 'header' and p['name'].lower() == 'x-audit-reason'
                                    and p.get('required') for p in parameters)
            if documented_reason != row['reason_required']:
                raise ValueError(f'audit reason contract drift: {method} {candidate}')
            op['x-audit-reason-required'] = row['reason_required']
            op['x-surface'] = row['surface']
            op['x-operation-kind'] = row['kind']
            op['x-permission'] = row['permission']
            op['operationId'] = ('admin.' + method + '.' + re.sub(r'[^a-zA-Z0-9]+', '.', candidate).strip('.'))
            result.setdefault(candidate, {})[method] = op
    return result


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + '\n').encode()


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def merge(fragments):
    paths, schemas = {}, {}
    for name, fragment in fragments:
        for path, operations in fragment['paths'].items():
            for method, operation in operations.items():
                if method not in METHODS or method in paths.get(path, {}):
                    raise ValueError(f'duplicate/unsupported operation: {name}: {method} {path}')
                paths.setdefault(path, {})[method] = copy.deepcopy(operation)
        for key, schema in fragment.get('components', {}).get('schemas', {}).items():
            if key in schemas:
                raise ValueError(f'duplicate schema: {key}')
            schemas[key] = copy.deepcopy(schema)
    return paths, schemas


def validate(document, inventory):
    expected = {(r['method'].lower(), shape(r['path'])) for r in inventory}
    actual = {(method, shape(path)) for path, ops in document['paths'].items() for method in ops}
    if actual != expected:
        raise ValueError(f'route coverage drift: missing={sorted(expected-actual)} extra={sorted(actual-expected)}')
    ids = set()
    for path, ops in document['paths'].items():
        if not path.startswith('/api/v1/'):
            raise ValueError(f'non-public admin path: {path}')
        for method, op in ops.items():
            if op['operationId'] in ids:
                raise ValueError(f'duplicate operationId: {op["operationId"]}')
            ids.add(op['operationId'])
            params = op.get('parameters', [])
            names = [p['name'] for p in params if p['in'] == 'path' and p.get('required') is True]
            if sorted(names) != sorted(re.findall(r'\{([^}]+)\}', path)):
                raise ValueError(f'path parameter mismatch: {method} {path}')
            if not op.get('x-source-files'):
                raise ValueError(f'missing serializer provenance: {method} {path}')
            if '200' not in op.get('responses', {}) and not op.get('x-refused'):
                redirect = op.get('responses', {}).get('302', {})
                location = redirect.get('headers', {}).get('Location', {}).get('schema', {})
                if not (method == 'get' and location.get('type') == 'string' and location.get('format') == 'uri'):
                    raise ValueError(f'missing response schema: {method} {path}')

    def visit(node):
        if isinstance(node, dict):
            if '$ref' in node:
                ref = node['$ref']
                if not ref.startswith('#/'):
                    raise ValueError(f'external reference is not a pinned contract: {ref}')
                current = document
                for part in ref[2:].split('/'):
                    current = current[part.replace('~1', '/').replace('~0', '~')]
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for value in node:
                visit(value)
    visit(document)


def build(root=ROOT):
    # Only the declaration tables' router and the probe mount may register routes.
    for source in [*(root / 'server/src').rglob('*.rs'),
                   *(root / 'crates/flare-admin-http/src').rglob('*.rs'),
                   *(root / 'crates/flare-admin-web/src').rglob('*.rs'),
                   *(root / 'modules').glob('*/src/**/*.rs')]:
        relative = source.relative_to(root).as_posix()
        code = source.read_text().split('#[cfg(test)]')[0]
        if relative not in (ROUTER, 'server/src/lib.rs') and re.search(r'\.route\s*\(', code):
            raise ValueError(f'uninventoried router: {relative}')
    probes = (root / 'server/src/lib.rs').read_text()
    if (len(re.findall(r'\.route\s*\(', probes)) != 2 or
            re.findall(r'\.route\s*\(\s*"([^"]+)"', probes) != ['/health', '/ready']):
        raise ValueError('only health and readiness probes may be mounted outside the route table')
    fragment_paths = sorted((root / DIRECTORY / 'fragments').glob('*.json'))
    paths, schemas = merge([(p.name, json.loads(p.read_bytes())) for p in fragment_paths])
    inventory = public_inventory(root)
    paths = target_fragments(paths, inventory)
    for row in inventory:
        method, path = row['method'].lower(), row['path']
        path = next((key for key in paths if shape(key) == shape(path)), path)
        if path not in paths or method not in paths[path]:
            continue  # validate below reports the complete difference
        op = paths[path][method]
        # Refresh is mounted outside the route guard but authenticates the session
        # inside auth::refresh. Do not advertise it as an anonymous operation.
        refresh = path.endswith('/auth/session/refresh')
        authenticated = row['auth'] != 'public-management' or refresh
        if refresh:
            op['security'] = [{'staffRefreshCookie': []}]
        elif path.endswith('/auth/introspect'):
            op['security'] = [{'staffBearer': []}]
        elif path.endswith('/auth/logout') or path.endswith('/invitation') or (path.endswith('/me/tokens') and method == 'post') or path == '/admin/v1/rbac/employees/{id}/mfa/reset' or any(part in path for part in ('/me/mfa','/me/jit','/rbac/jit')):
            op['security'] = [{'staffCookie': []}]
        else:
            op['security'] = [{'staffCookie': []}, {'staffBearer': []}] if authenticated else []
        op['x-cookie-csrf-required'] = method not in {'get', 'head', 'options'} and any(
            'staffCookie' in choice or 'staffRefreshCookie' in choice for choice in op['security'])
        op['x-auth-policy'] = 'staff-session' if refresh else row['auth']
        if '/me/mfa' in path or '/auth/password/' in path or path.endswith('/auth/session/mfa') or (method=='post' and path.endswith('/me/tokens')):
            op['x-idempotency-policy'] = 'forbidden-one-time-credential'
            op['parameters']=[p for p in op.get('parameters',[]) if p['name'].lower()!='idempotency-key']
        op['responses']['default'] = {
            'description': 'Localized Control error (including framework extraction rejection).',
            'content': {'application/json': {'schema': {'$ref': '#/components/schemas/ErrorEnvelope'}}},
        }
    document = {
        'openapi': '3.1.0',
        'info': {'title': 'Flare Admin Management API', 'version': VERSION,
                 'description': 'Staff API under /api/v1/admin: cookie session with CSRF or a personal access token, real role bindings, code=200 envelopes and reason-coded errors.'},
        'servers': [{'url': '/', 'description': 'Same-origin unified entry'}],
        'paths': paths,
        'components': {'schemas': public_schemas(paths, schemas), 'securitySchemes': {
            'staffCookie': {'type': 'apiKey', 'in': 'cookie', 'name': '__Host-flare_staff',
                            'description': 'HttpOnly Secure staff access cookie. Browser mutations additionally require same-origin and the bound X-CSRF-Token.'},
            'staffRefreshCookie': {'type': 'apiKey', 'in': 'cookie', 'name': '__Host-flare_staff_refresh',
                            'description': 'Secure refresh family cookie plus same-origin and bound CSRF; expired access cookies are allowed.'},
            'staffBearer': {'type': 'http', 'scheme': 'bearer', 'bearerFormat': 'flare_pat_',
                            'description': 'A personal access token.'}}},
    }
    validate(document, inventory)
    sources = {*route_tables(root), ROUTER, 'server/src/lib.rs',
               'contracts/admin/fragments/platform-routes.json',
               'crates/flare-admin-http/src/guard/localization.rs',
               'server/src/interface/http/localization.rs', 'crates/flare-admin-http/src/iam/auth.rs',
               'crates/flare-admin-http/src/guard/access.rs',
               'crates/flare-admin-http/src/guard/audit_reason.rs',
               'server/src/bootstrap/initial/provisioning.rs'}
    for operations in paths.values():
        for op in operations.values():
            sources.update(op['x-source-files'])
    source_hashes = {}
    for name in sorted(sources):
        path = root / name
        if path.is_symlink() or not path.resolve().is_relative_to(root.resolve()):
            raise ValueError(f'invalid contract source: {name}')
        source_hashes[name] = digest(path.read_bytes())
    raw = encoded(document)
    lock = {'version': VERSION, 'sha256': digest(raw), 'operations': sum(map(len, paths.values())),
            'sources': source_hashes,
            'fragments': {p.name: digest(p.read_bytes()) for p in fragment_paths}}
    return raw, encoded(lock)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument('--write', action='store_true')
    action.add_argument('--check', action='store_true')
    args = parser.parse_args()
    raw, lock = build()
    for path, content in ((ROOT / ARTIFACT, raw), (ROOT / LOCK, lock)):
        if args.write:
            path.write_bytes(content)
        elif not path.is_file() or path.read_bytes() != content:
            raise SystemExit(f'contract/source drift: {path.relative_to(ROOT)}; review wire changes before --write')
    print(f'PASS Management {VERSION}: {json.loads(lock)["operations"]} operations / source provenance / SHA-256')


if __name__ == '__main__':
    main()
