"""Collect upstream notices for registry packages in both desktop lockfiles.

Uses downloaded Cargo registry sources only; never downloads or executes packages.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import tomllib

ROOT = Path(__file__).resolve().parents[1]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--registry', type=Path, action='append', default=[])
    args = parser.parse_args()
    registries = args.registry or [Path(os.environ.get('CARGO_HOME', ROOT / '.toolchain/cargo')) / 'registry/src', Path.home() / '.cargo/registry/src']
    indexes = [index for registry in registries if registry.is_dir() for index in registry.iterdir() if index.is_dir()]
    packages = {}
    for lock in ['src-tauri/Cargo.lock', 'src-tauri/backend/Cargo.lock']:
        for package in tomllib.loads((ROOT / lock).read_text(encoding='utf-8'))['package']:
            if package.get('source', '').startswith('registry+'):
                packages[package['name'], package['version']] = package
    records, missing = [], []
    for name, version in sorted(packages):
        folder = f'{name}-{version}'
        source = next((index / folder for index in indexes if (index / folder / 'Cargo.toml').is_file()), None)
        if source is None:
            missing.append(folder)
            continue
        metadata = tomllib.loads((source / 'Cargo.toml').read_text(encoding='utf-8'))['package']
        notices = [p for p in source.iterdir() if p.is_file() and p.name.lower().startswith(('license', 'licence', 'copying', 'notice', 'unlicense'))]
        destination = ROOT / 'licenses/rust' / folder
        if notices:
            destination.mkdir(parents=True, exist_ok=True)
            for notice in notices:
                shutil.copy2(notice, destination / notice.name)
        records.append({'name': name, 'version': version, 'license': metadata.get('license', ''),
                        'repository': metadata.get('repository', ''),
                        'notices': [(destination / p.name).relative_to(ROOT).as_posix() for p in notices]})
    output = ROOT / 'licenses/native-backend'
    output.mkdir(parents=True, exist_ok=True)
    (output / 'DEPENDENCIES.json').write_text(json.dumps({
        'scope': 'Registry packages from desktop and native-backend lockfiles; platform-conditional dependencies included',
        'packages': records, 'not_downloaded_for_current_targets': missing,
    }, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    sqlite = next((index / 'libsqlite3-sys-0.36.0/sqlite3/sqlite3.c' for index in indexes if (index / 'libsqlite3-sys-0.36.0/sqlite3/sqlite3.c').exists()), None)
    if sqlite:
        (output / 'SQLite-source-header.txt').write_text('\n'.join(sqlite.read_text(encoding='utf-8', errors='replace').splitlines()[:45]) + '\n', encoding='utf-8')
    print(json.dumps({'indexed': len(records), 'platform_packages_not_downloaded': len(missing)}))

if __name__ == '__main__':
    main()
