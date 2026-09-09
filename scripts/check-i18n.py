#!/usr/bin/env python3
"""Validate the single catalog source before frontend/backend delivery."""
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / 'resources/i18n'

def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f'Duplicate JSON key: {key}')
        result[key] = value
    return result

def read(path):
    return json.loads(path.read_text(), object_pairs_hook=unique)

config = read(ROOT / 'config.json')
languages = config['languages']
assert config['fallbackLocale'] in languages, 'Fallback language is not registered'
assert len({tag.lower() for tag in languages}) == len(languages), 'Duplicate locale tags'
catalogs = {}
for tag, metadata in languages.items():
    assert re.fullmatch(r'[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*', tag), f'Invalid locale: {tag}'
    assert all(isinstance(metadata.get(key), str) and metadata[key].strip() for key in ('label', 'ui', 'date')), f'Invalid metadata: {tag}'
    catalogs[tag] = read(ROOT / 'locales' / f'{tag}.json')
base = catalogs[config['fallbackLocale']]
for suffix in ('unauthorized', 'forbidden', 'missing', 'conflict', 'large', 'rate', 'unavailable', 'invalid'):
    assert f'error.http.{suffix}' in base, f'Missing safe HTTP fallback: {suffix}'
params = lambda text: sorted(set(re.findall(r'\{([A-Za-z]\w*)\}', text)))
for tag, catalog in catalogs.items():
    assert catalog.keys() == base.keys(), f'{tag}: missing/extra keys: {catalog.keys() ^ base.keys()}'
    for key, value in catalog.items():
        assert isinstance(value, str) and value.strip(), f'{tag}: empty or invalid {key}'
        assert params(value) == params(base[key]), f'{tag}: parameter mismatch: {key}'
for key in read(ROOT / 'legacy-aliases.json').values():
    assert key.startswith('error.') and key in base, f'Unknown legacy key: {key}'
print(f'PASS: {len(catalogs)} configured languages, {len(base)} shared translation keys')
