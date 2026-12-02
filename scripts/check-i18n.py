#!/usr/bin/env python3
"""Check independent frontend/backend catalogs against the same naming contract."""
import html
import json
import re
from pathlib import Path

PROJECT = Path(__file__).resolve().parents[1]
KEY = re.compile(r'[a-z][A-Za-z0-9_-]*(?:\.[A-Za-z][A-Za-z0-9_-]*)+')
PARAM = re.compile(r'\{([A-Za-z]\w*)\}')

def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f'Duplicate JSON key: {key}')
        result[key] = value
    return result

def read(path):
    return json.loads(path.read_text(), object_pairs_hook=unique)

def check_catalog(root, frontend=False):
    config = read(root / 'config.json')
    languages = config['languages']
    assert config['fallbackLocale'] in languages, 'Fallback language is not registered'
    assert len({tag.lower() for tag in languages}) == len(languages), 'Duplicate locale tags'
    catalogs = {}
    for tag, metadata in languages.items():
        assert re.fullmatch(r'[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*', tag), f'Invalid locale: {tag}'
        fields = ('label', 'ui', 'date') if frontend else ('label',)
        assert all(isinstance(metadata.get(key), str) and metadata[key].strip() for key in fields), f'Invalid metadata: {tag}'
        catalogs[tag] = read(root / 'locales' / f'{tag}.json')
        if frontend:
            for module in sorted((root / 'modules').glob('*/')):
                path = module / f'{tag}.json'
                assert path.exists(), f'Missing module language catalog: {path}'
                extension = read(path)
                assert all(k.startswith(f'module.{module.name}.') for k in extension), f'Invalid module namespace: {module}'
                assert not catalogs[tag].keys() & extension.keys(), f'Duplicate module translation keys: {module}'
                catalogs[tag].update(extension)
    base = catalogs[config['fallbackLocale']]
    for tag, catalog in catalogs.items():
        assert catalog.keys() == base.keys(), f'{root}/{tag}: missing/extra keys: {catalog.keys() ^ base.keys()}'
        for key, value in catalog.items():
            assert KEY.fullmatch(key), f'Use an English semantic key: {key}'
            assert isinstance(value, str) and value.strip(), f'{tag}: empty or invalid {key}'
            assert set(PARAM.findall(value)) == set(PARAM.findall(base[key])), f'{tag}: parameter mismatch: {key}'
    if frontend:
        assert not any(k.startswith('error.') for k in base), 'Business error translations belong to the backend'
    else:
        assert all(k.startswith(('error.', 'field.')) for k in base), 'UI translations belong to the frontend'
        for suffix in ('unauthorized', 'forbidden', 'missing', 'conflict', 'large', 'rate', 'unavailable', 'invalid'):
            assert f'error.http.{suffix}' in base, f'Missing safe HTTP fallback: {suffix}'
        for key in read(root / 'legacy-aliases.json').values():
            assert key.startswith('error.') and key in base, f'Unknown legacy key: {key}'
    print(f'PASS: {root.relative_to(PROJECT)}, {len(catalogs)} languages, {len(base)} semantic keys')
    return base

frontend = check_catalog(PROJECT / 'frontend/admin/src/i18n', True)
backend = check_catalog(PROJECT / 'resources/i18n')
# Keep checks in the owning scope; never require frontend/backend catalogs to match.
paths = list((PROJECT / 'frontend/admin/src').rglob('*.vue')) + list((PROJECT / 'frontend/admin/src').rglob('*.ts'))
paths += list((PROJECT / 'tools/flare-codegen/templates').glob('*.tpl'))
paths += [PROJECT / 'tools/flare-codegen/src/templates.rs']
for path in paths:
    source = html.unescape(path.read_text())
    for match in re.finditer(r'''\bt\(\s*(['"])((?:\\.|(?!\1).)*?)\1''', source, re.S):
        key = html.unescape(match[2])
        if '@@' in key and path.suffix == '.tpl':
            continue
        assert KEY.fullmatch(key) and key in frontend, f'Unregistered frontend key {key} in {path}'
for directory in ('src', 'crates', 'tools'):
    for path in (PROJECT / directory).rglob('*'):
        if path.suffix not in ('.rs', '.tpl'):
            continue
        for key in re.findall(r'Fault::(?:validation\(\s*|new\(\s*FaultKind::\w+,\s*)"([^"]+)"', path.read_text()):
            assert key in backend, f'Unregistered backend error {key} in {path}'
