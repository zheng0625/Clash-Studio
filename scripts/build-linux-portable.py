"""Assemble the Linux desktop with its native Rust backend."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--source-archive', type=Path, help='Verified complete corresponding source ZIP')
parser.add_argument('--label', default='', help='Optional isolated test build label')
parser.add_argument('--output-dir', type=Path)
parser.add_argument('--binary', type=Path, help='Already built native Tauri binary')
args = parser.parse_args()
if args.source_archive and not args.source_archive.is_file():
    raise SystemExit('Corresponding source archive does not exist')
ROOT=Path(__file__).resolve().parents[1]
NAME='ClashStudio-1.4-linux-x64'
if args.label:
    if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]*',args.label):raise SystemExit('Invalid build label')
    NAME=f'ClashStudio-1.4-{args.label}-linux-x64'
OUT=(args.output_dir or ROOT/'artifacts/releases')/NAME
archive=OUT.parent/(NAME+'.tar.gz')
if sys.platform!='linux' or OUT.exists() or archive.exists():
    raise SystemExit('Build on Linux with a new output path')
OUT.mkdir(parents=True)
shutil.copy2(args.binary or ROOT/'src-tauri/target/release/clash-studio',OUT/'ClashStudio')
(OUT/'ClashStudio').chmod(0o755)
for folder in ['vendor/examples','frontend/dist','licenses','docs']:
    shutil.copytree(ROOT/folder,OUT/folder,ignore=shutil.ignore_patterns('__pycache__','*.pyc'))
for name in ['LICENSE','THIRD_PARTY_NOTICES.md','CHANGELOG.md']:
    shutil.copy2(ROOT/name,OUT/name)
shutil.copytree(ROOT/'src-tauri/icons',OUT/'icons')
(OUT/'bin').mkdir()
for name in ['mihomo-linux-amd64','linux-core-source.json']:
    shutil.copy2(ROOT/'bin'/name,OUT/'bin'/name)
(OUT/'bin/mihomo-linux-amd64').chmod(0o755)
shutil.copytree(ROOT/'bin/geodata',OUT/'bin/geodata')
(OUT/'portable.json').write_text(json.dumps({'version':'1.4.0','architecture':'linux-x64','backend':'rust','data':'data','build_channel':'test' if args.label else 'release','build_label':args.label},indent=2)+'\n')
for name,body in [('Start.sh','exec "$root/ClashStudio" "$@"'),('Stop.sh','exec "$root/ClashStudio" --quit "$@"')]:
    (OUT/name).write_text('#!/bin/sh\nset -eu\nroot=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)\n'+body+'\n');(OUT/name).chmod(0o755)
shutil.copy2(ROOT/'docs/linux-preview.md',OUT/'Linux测试说明.md')
source=OUT/'source/ClashStudio-source.zip';source.parent.mkdir()
with zipfile.ZipFile(source,'w',zipfile.ZIP_DEFLATED,strict_timestamps=False) as source_zip:
    for folder in ['server','vendor/app','vendor/examples','frontend/src','frontend/public','frontend/tests','src-tauri/src','src-tauri/backend','src-tauri/capabilities','src-tauri/icons','scripts','tests','docs','licenses']:
        for path in (ROOT/folder).rglob('*'):
            if path.is_file() and not {'__pycache__','target'}.intersection(path.relative_to(ROOT).parts) and path.suffix!='.pyc':source_zip.write(path,path.relative_to(ROOT))
    for name in ['run.py','requirements.txt','src-tauri/Cargo.toml','src-tauri/Cargo.lock','src-tauri/tauri.conf.json','src-tauri/tauri.ui-test.conf.json','src-tauri/tauri.tun-recovery.conf.json','src-tauri/build.rs','frontend/package.json','frontend/pnpm-lock.yaml','frontend/index.html','frontend/tsconfig.json','frontend/vite.config.ts','frontend/ui-components.html','frontend/ui-component-frame.html','frontend/ui-preview.html','frontend/ui-editor.html','frontend/ui-android.html','frontend/ui-proposal.html','frontend/ui-window-preview.html','dev-env.ps1','build-tauri.ps1','LICENSE','README.md','README.en.md','BUILDING.md','THIRD_PARTY_NOTICES.md','CHANGELOG.md','AGENTS.md']:
        source_zip.write(ROOT/name,name)
if args.source_archive:
    shutil.copy2(args.source_archive, source)
entries=[{'path':str(p.relative_to(OUT)),'bytes':p.stat().st_size,'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for p in sorted(OUT.rglob('*')) if p.is_file()]
(OUT/'manifest.json').write_text(json.dumps({'version':'1.4.0','files':entries,'platform':'linux-x64','baseline':'Ubuntu 22.04'},indent=2)+'\n')
with tarfile.open(archive,'w:gz') as tar:tar.add(OUT,arcname=NAME)
digest=hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_name(archive.name+'.sha256').write_text(digest+'  '+archive.name+'\n')
print(json.dumps({'archive':str(archive),'bytes':archive.stat().st_size,'sha256':digest}))
