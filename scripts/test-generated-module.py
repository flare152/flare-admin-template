#!/usr/bin/env python3
"""Build and exercise generated output in a disposable checkout and database."""
import json
import pathlib
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]


def run(args, cwd, env=None):
    print('+ ' + ' '.join(args), flush=True)
    subprocess.run(args, cwd=cwd, env=env, check=True)


def main():
    with tempfile.TemporaryDirectory(prefix='flare-codegen-check-') as tmp:
        project = pathlib.Path(tmp) / 'generated-admin'
        run(['python3', 'scripts/create-project.py', str(project), '--title', '生成器验收'], ROOT)
        # Reuse installed dependencies/cache, but all generated source stays in the disposable checkout.
        dependencies = ROOT / 'frontend/admin/node_modules'
        if not dependencies.is_dir():
            raise SystemExit('Run npm ci in frontend/admin before the generated-module check')
        (project / 'frontend/admin/node_modules').symlink_to(dependencies, target_is_directory=True)
        (project / 'target').symlink_to(ROOT / 'target', target_is_directory=True)
        probe = json.loads((project / 'examples/modules/asset.json').read_text())
        probe.update(name='codegen-probe', resource='codegen-probes', title='生成验收')
        (project / 'probe-module.json').write_text(json.dumps(probe))
        run(['cargo', 'run', '--offline', '-p', 'flare-codegen', '--', '--spec', 'probe-module.json', '--write', '--grant-admin'], project)
        # Also exercise a module without custom widgets and with default-deny grants.
        (project / 'empty-module.json').write_text('{"name":"category","resource":"categories","title":"分类","fields":[]}')
        run(['cargo', 'run', '--offline', '-p', 'flare-codegen', '--', '--spec', 'empty-module.json', '--write'], project)
        run(['python3', 'scripts/check-architecture.py'], project)
        run(['cargo', 'fmt', '--all', '--check'], project)
        # Generated crate dependencies are already present in the template lock; no new library is required.
        run(['cargo', 'clippy', '--offline', '--workspace', '--all-targets', '--', '-D', 'warnings'], project)
        run(['cargo', 'test', '--offline', '--workspace'], project)
        run(['cargo', 'build', '--offline', '--bin', 'admin-api'], project)
        run(['npm', 'run', 'format:check'], project / 'frontend/admin')
        run(['npm', 'run', 'build'], project / 'frontend/admin')
        run(['python3', 'scripts/smoke.py'], project)
    print('PASS: generated crate, UI, migrations, tenant isolation, permissions and optimistic concurrency')


if __name__ == '__main__':
    main()
