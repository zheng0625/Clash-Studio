"""Verify a native Windows runtime package and its corresponding source ZIP."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import zipfile

ROOT = Path(__file__).resolve().parents[1]

def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('package', type=Path)
    parser.add_argument('--report', type=Path)
    args = parser.parse_args()
    package = args.package.resolve()
    archive = package.parent / (package.name + '.zip')
    files = [p for p in package.rglob('*') if p.is_file()]
    for file in files:
        relative = file.relative_to(package)
        assert relative.as_posix() not in ['run.py', 'requirements.lock.txt'], relative
        assert relative.parts[0] not in ['server', 'runtime'], relative
        assert file.suffix not in ['.py', '.pyc', '.pyd'], relative
        assert not file.name.lower().startswith(('python.exe', 'pythonw.exe', 'python3')), relative
    assert (package / 'CHANGELOG.md').read_bytes() == (ROOT / 'CHANGELOG.md').read_bytes()
    assert digest(package / 'ClashStudio.exe') == digest(ROOT / 'src-tauri/target/release/clash-studio.exe')
    source_count = 0
    with zipfile.ZipFile(package / 'source/ClashStudio-source.zip') as source:
        names = source.namelist()
        for required in ['CHANGELOG.md', 'src-tauri/backend/Cargo.toml', 'src-tauri/backend/Cargo.lock',
                         'src-tauri/backend/src/service.rs', 'src-tauri/backend/src/runtime.rs',
                         'src-tauri/backend/tests/native_runtime.rs', 'scripts/verify-native-package.py']:
            assert required in names, required
        for name in names:
            if name.endswith('/'):
                continue
            relative = PurePosixPath(name)
            assert not relative.is_absolute() and '..' not in relative.parts and 'target' not in relative.parts, name
            actual = ROOT.joinpath(*relative.parts)
            assert actual.is_file() and source.read(name) == actual.read_bytes(), name
            source_count += 1
    with zipfile.ZipFile(archive) as zipped:
        assert zipped.testzip() is None
    manifest = json.loads((package / 'manifest.json').read_text(encoding='utf-8'))
    for item in manifest['files']:
        relative = PurePosixPath(item['path'])
        assert not relative.is_absolute() and '..' not in relative.parts
        file = package.joinpath(*relative.parts)
        assert file.stat().st_size == item['bytes'] and digest(file) == item['sha256'], item['path']
    checksum = digest(archive)
    assert archive.with_suffix('.zip.sha256').read_text(encoding='ascii').split()[0] == checksum
    report = {'archive': str(archive), 'bytes': archive.stat().st_size, 'sha256': checksum,
              'file_count': len(files), 'matching_source_files': source_count, 'python_runtime_absent': True,
              'source_matches_workspace': True, 'changelog_in_runtime_and_source': True,
              'zip_integrity': 'passed', 'file_manifest_hashes': 'passed'}
    if args.report:
        args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(report, ensure_ascii=False))

if __name__ == '__main__':
    main()
