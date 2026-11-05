"""Exercise the native desktop HTTP backend with isolated synthetic data.

No UAC, TUN or host system proxy changes. Optional real Mihomo smoke test.
"""
from __future__ import annotations
import argparse
from contextlib import closing, contextmanager
import http.server
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'vendor'))
from app.engine import compile_config, empty_edits, parse_config
from app.store import Store

SOURCE = '''proxies:
 - {name: A, type: socks5, server: 127.0.0.1, port: 9}
proxy-groups:
 - {name: Work, type: select, proxies: [A, REJECT]}
rules: ['MATCH,Work']
'''

def free_port():
    with socket.socket() as tcp, socket.socket(type=socket.SOCK_DGRAM) as udp:
        tcp.bind(('127.0.0.1', 0))
        port = tcp.getsockname()[1]
        udp.bind(('127.0.0.1', port))
        return port


@contextmanager
def upstream():
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            assert self.headers['User-Agent'] == 'clash-verge/v2.5.8'
            self.send_response(200)
            self.send_header('subscription-userinfo', 'upload=10; download=20; total=100')
            self.end_headers()
            self.wfile.write(SOURCE.encode())
        def log_message(self, *_):
            pass
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f'http://127.0.0.1:{server.server_port}/subscription'
    finally:
        server.shutdown()
        server.server_close()


def main():
    global SOURCE
    parser = argparse.ArgumentParser(description=__doc__)
    suffix = '.exe' if os.name == 'nt' else ''
    parser.add_argument('--binary', type=Path, default=ROOT / f'src-tauri/backend/target/debug/clash-studio-service{suffix}')
    parser.add_argument('--real-core', action='store_true')
    parser.add_argument('--geodata', action='store_true', help='Include a real GEOIP rule and bundled Country.mmdb')
    parser.add_argument('--scheduler', action='store_true', help='Also wait for a scheduled subscription refresh')
    args = parser.parse_args()
    if args.geodata:
        if not args.real_core:
            parser.error('--geodata requires --real-core')
        SOURCE = SOURCE.replace("rules: ['MATCH,Work']", "rules: ['GEOIP,CN,DIRECT', 'MATCH,Work']")
    count = 0
    with tempfile.TemporaryDirectory(prefix='clashstudio-native-') as temporary, upstream() as url:
        root = Path(temporary)
        data = root / 'data'
        (root / 'vendor/examples').mkdir(parents=True)
        (root / 'vendor/examples/demo.yaml').write_text(SOURCE, encoding='utf-8')
        # Prove the Rust store reads an existing Python-created database.
        store = Store(data)
        legacy = store.create('Legacy', 'file', '', SOURCE, empty_edits(), compile_config(SOURCE, {})['yaml'], {})
        if args.real_core:
            binary_name = 'mihomo-windows-amd64-compatible.exe' if os.name == 'nt' else 'mihomo-linux-amd64'
            (root / 'bin').mkdir()
            try:
                os.link(ROOT / 'bin' / binary_name, root / 'bin' / binary_name)
            except OSError:
                shutil.copy2(ROOT / 'bin' / binary_name, root / 'bin' / binary_name)
        if args.geodata:
            import hashlib
            bundled = root / 'bin/geodata'
            bundled.mkdir()
            shutil.copy2(ROOT / 'bin/geodata/Country.mmdb', bundled / 'Country.mmdb')
            expected = json.loads((ROOT / 'bin/geodata/source.json').read_text(encoding='utf-8-sig'))
            entry = next(row for row in expected['files'] if row['name'] == 'Country.mmdb')
            assert hashlib.sha256((bundled / 'Country.mmdb').read_bytes()).hexdigest() == entry['sha256']
            (bundled / 'source.json').write_text(json.dumps({'files': [entry]}), encoding='utf-8')
        port = free_port()
        token = 'native-integration-test-token'
        env = dict(os.environ, CLASH_STUDIO_DESKTOP_TOKEN=token)
        log_path = root / 'backend.log'
        log = log_path.open('wb')
        process = subprocess.Popen([str(args.binary.resolve()), '--native-backend', '--root', str(root),
                                    '--data-dir', str(data), '--port', str(port), '--parent', str(os.getpid())],
                                   env=env, stdout=log, stderr=subprocess.STDOUT)
        client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        def api(path, method='GET', body=None, status=200, auth=True, extra=None):
            nonlocal count
            headers = {'X-Clash-Studio': '1', 'Content-Type': 'application/json'}
            if auth:
                headers['X-Clash-Desktop-Token'] = token
            headers.update(extra or {})
            request = urllib.request.Request(f'http://127.0.0.1:{port}{path}',
                data=None if body is None else json.dumps(body).encode(), method=method, headers=headers)
            try:
                response = client.open(request, timeout=30)
            except urllib.error.HTTPError as error:
                response = error
            payload = response.read()
            assert response.status == status, (method, path, response.status, payload.decode(errors='replace'))
            count += 1
            if not payload:
                return None
            if response.headers.get_content_type() == 'application/json':
                return json.loads(payload)
            return payload.decode('utf-8')
        try:
            for _ in range(100):
                if process.poll() is not None:
                    raise AssertionError(log_path.read_text(encoding='utf-8', errors='replace'))
                try:
                    info = api('/api/client/info')
                    assert info['backend'] == 'rust'
                    assert Path(info['paths']['data']) == data.resolve()
                    break
                except (OSError, urllib.error.URLError):
                    time.sleep(.1)
            else:
                raise AssertionError('Native service startup timed out')
            api('/api/health', status=403, auth=False)
            api('/%61pi/health', status=403, auth=False)
            api('/api/subscriptions', 'POST', {}, status=403, extra={'Origin': 'https://evil.invalid'})
            api('/api/subscriptions', 'POST', {}, status=403, extra={'X-Clash-Studio': ''})
            old = api(f'/api/subscriptions/{legacy}')
            assert old['title'] == 'Legacy' and old['preview']['errors'] == []
            assert parse_config(old['source_yaml']) == parse_config(SOURCE)
            profile = api('/api/subscriptions', 'POST', {'title': 'Native', 'source_type': 'file', 'yaml': SOURCE}, status=201)
            key = profile['id']
            assert (data / 'subscriptions' / f'{key}.yaml').is_file()
            api('/api/subscriptions', 'POST', {'title': 'bad', 'source_type': 'file', 'yaml': 'proxies: [secret'}, status=400)
            api('/api/subscriptions', 'POST', {'title': 'bad', 'source_type': 'demo', 'extra': True}, status=422)
            api('/api/subscriptions', 'POST', {'title': 'Demo', 'source_type': 'demo'}, status=201)
            remote = api('/api/subscriptions', 'POST', {'title': 'Remote', 'source_type': 'url', 'source_url': url}, status=201)
            assert remote['usage']['used'] == 30 and remote['usage']['percent'] == 30
            remote = api(f'/api/subscriptions/{remote["id"]}/refresh', 'POST', {'revision': remote['revision']})
            assert remote['revision'] == 2
            api('/api/subscriptions', 'POST', {'title': 'bad', 'source_type': 'url', 'source_url': 'https://user:secret@example.invalid'}, status=400)
            edits = empty_edits()
            edits['proxy_renames'] = {'A': '节点甲'}
            preview = api(f'/api/subscriptions/{key}/preview', 'POST', {'revision': 1, 'edits': edits})
            assert preview['errors'] == [] and preview['config']['proxy-groups'][0]['proxies'][0] == '节点甲'
            profile = api(f'/api/subscriptions/{key}/edits', 'PUT', {'revision': 1, 'edits': edits})
            assert profile['revision'] == 2
            api(f'/api/subscriptions/{key}/edits', 'PUT', {'revision': 1, 'edits': edits}, status=409)
            # A database rejection must not replace the published YAML.
            before = (data / 'subscriptions' / f'{key}.yaml').read_bytes()
            with closing(sqlite3.connect(data / 'studio.sqlite3')) as db:
                db.execute("CREATE TRIGGER reject_update BEFORE UPDATE ON subscriptions BEGIN SELECT RAISE(FAIL, 'test'); END")
                db.commit()
            api(f'/api/subscriptions/{key}/edits', 'PUT', {'revision': 2, 'edits': {}}, status=503)
            assert (data / 'subscriptions' / f'{key}.yaml').read_bytes() == before
            with closing(sqlite3.connect(data / 'studio.sqlite3')) as db:
                db.execute('DROP TRIGGER reject_update')
                db.commit()
            profile = api(f'/api/subscriptions/{key}', 'PATCH', {'revision': 2, 'title': 'Renamed', 'enabled': True, 'interval_minutes': 0})
            assert profile['revision'] == 3
            history = api(f'/api/subscriptions/{key}/history')
            historical = api(f'/api/subscriptions/{key}/history/{history[-1]["id"]}')
            assert historical['label'] == '首次导入'
            profile = api(f'/api/subscriptions/{key}/history/{history[-1]["id"]}/restore', 'POST', {'revision': 3})
            assert profile['revision'] == 4 and profile['preview']['config']['proxies'][0]['name'] == 'A'
            draft = api(f'/api/subscriptions/{key}/ai-preset', 'POST', {'revision': 4, 'edits': {}, 'outlet': 'Work'})
            assert draft['preview']['errors'] == [] and draft['edits']['ai_routing']['enabled']
            old_token_path = profile['subscription_path']
            profile = api(f'/api/subscriptions/{key}/rotate-token', 'POST', {'revision': 4})
            api(old_token_path, status=404)
            assert parse_config(api(profile['subscription_path']))['proxies'][0]['name'] == 'A'
            workspace = api('/api/client/workspace')
            workspace['modules'] = [{'id': 'test', 'name': 'Test', 'target': 'Work', 'matches': [{'kind': 'DOMAIN', 'value': 'example.org'}]}]
            workspace['plans'] = {key: {'module_ids': ['test']}}
            workspace = api('/api/client/workspace', 'PUT', workspace)
            assert workspace['revision'] == 2
            api('/api/client/workspace', 'PUT', dict(workspace, revision=1), status=409)
            composed = api(f'/api/client/preview/{key}')
            assert composed['errors'] == [] and composed['module_rules'][0]['rule'] == 'DOMAIN,example.org,Work'
            catalog = api(f'/api/client/proxy-catalog?profile_id={key}')
            assert catalog['live'] is False
            api('/api/client/proxy-selection', 'PUT', {'profile_id': key, 'profile_revision': 5, 'workspace_revision': 2, 'group': 'Work', 'name': 'REJECT'})
            catalog = api(f'/api/client/proxy-catalog?profile_id={key}')
            assert catalog['proxies']['Work']['now'] == 'REJECT'
            api('/api/client/proxy-selection', 'PUT', {'profile_id': key, 'profile_revision': 4, 'workspace_revision': 2, 'group': 'Work', 'name': 'A'}, status=409)
            settings = api('/api/client/settings')['settings']
            settings['dns_leak_prevention'] = True
            saved = api('/api/client/settings', 'PUT', settings)
            assert saved['settings']['dns_leak_prevention']
            summary = api(f'/api/client/network/dns-summary?profile_id={key}')
            assert summary['source'] == 'selected' and summary['nameservers'] == ['https://1.1.1.1', 'https://8.8.8.8']
            api('/api/client/network/ip?route=proxy', status=409)
            api('/api/client/runtime/routing-mode', 'PUT', {'mode': 'direct'})
            assert api('/api/client/runtime')['routing_mode'] == 'direct'
            api('/api/client/runtime/routing-mode', 'PUT', {'mode': 'rule'})
            api('/api/client/tray/context', 'PUT', {'profile_id': key, 'proxy_mode': 'system'})
            assert api('/api/client/tray')['can_start']
            api('/api/client/tray/action', 'POST', {'action': 'global'})
            assert api('/api/client/tray')['routing_mode'] == 'global'
            api('/api/client/tray/action', 'POST', {'action': 'rule'})
            api('/api/client/resources/memory')
            api('/api/client/geodata')
            api('/api/client/geodata/cancel', 'POST', {})
            lan_port = free_port()
            lan = api('/api/network', 'PUT', {'enabled': True, 'port': lan_port})
            assert lan['running']
            with client.open(f'http://127.0.0.1:{lan_port}{profile["subscription_path"]}', timeout=5) as response:
                assert parse_config(response.read().decode())['proxies'][0]['name'] == 'A'
            try:
                client.open(f'http://127.0.0.1:{lan_port}/api/subscriptions', timeout=5)
                raise AssertionError('LAN management API exposed')
            except urllib.error.HTTPError as e:
                assert e.code == 404
            api('/api/network', 'PUT', {'enabled': False, 'port': lan_port})
            if args.real_core:
                mixed = free_port()
                body = {'profile_id': key, 'profile_revision': 5, 'workspace_revision': 2, 'mixed_port': mixed, 'proxy_mode': 'manual'}
                job = api('/api/client/runtime/apply?background=true', 'POST', body, status=202)
                for _ in range(200):
                    job = api(f'/api/client/operations/{job["operation_id"]}')
                    if job['phase'] not in ('queued', 'running'):
                        break
                    time.sleep(.05)
                assert job['phase'] == 'succeeded', job
                runtime = api('/api/client/runtime')
                assert runtime['running'] and runtime['active']['profile_id'] == key and not runtime['tun']['enabled']
                assert api(f'/api/client/proxy-catalog?profile_id={key}')['live']
                assert api('/api/client/runtime/proxies')['proxies']['Work']['now'] == 'REJECT'
                api('/api/client/runtime/connections')
                api('/api/client/network/traffic')
                assert api(f'/api/client/network/dns-summary?profile_id={legacy}')['profile_id'] == key
                api('/api/client/runtime/routing-mode', 'PUT', {'mode': 'global'})
                assert api('/api/client/runtime')['routing_mode'] == 'global'
                api('/api/client/runtime/routing-mode', 'PUT', {'mode': 'rule'})
                # Hot reload and a stale request must preserve the running session.
                runtime = api('/api/client/runtime/apply', 'POST', body)
                api('/api/client/runtime/apply', 'POST', dict(body, profile_revision=1), status=409)
                assert api('/api/client/runtime')['running']
                api('/api/client/runtime/stop', 'POST', {})
                assert not api('/api/client/runtime')['running']
                api('/api/client/probe/prepare', 'POST', {'profile_id': key})
                api('/api/client/probe/stop', 'POST', {})
            else:
                job = api('/api/client/runtime/apply?background=true', 'POST', {'profile_id': key, 'profile_revision': 5, 'workspace_revision': 2}, status=202)
                for _ in range(100):
                    job = api(f'/api/client/operations/{job["operation_id"]}')
                    if job['phase'] not in ('queued', 'running'):
                        break
                    time.sleep(.02)
                assert job['phase'] == 'failed' and job['error']['code']
            api('/api/client/diagnostics')
            if args.scheduler:
                with closing(sqlite3.connect(data / 'studio.sqlite3')) as db:
                    db.execute("UPDATE subscriptions SET interval_minutes=1,refreshed_at='2000-01-01T00:00:00+00:00' WHERE id=?", (remote['id'],))
                    db.commit()
                deadline = time.monotonic() + 35
                while time.monotonic() < deadline:
                    refreshed = api(f'/api/subscriptions/{remote["id"]}')
                    if refreshed['revision'] > remote['revision']:
                        assert refreshed['last_error'] == ''
                        break
                    time.sleep(.5)
                else:
                    raise AssertionError('Scheduled native subscription refresh did not run')
            api(f'/api/subscriptions/{key}?revision=4', 'DELETE', status=409)
            api(f'/api/subscriptions/{key}?revision=5', 'DELETE')
            assert not (data / 'subscriptions' / f'{key}.yaml').exists()
            api('/api/shutdown', 'POST', {})
            process.wait(10)
            assert process.returncode == 0
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(5)
            log.close()
            if process.returncode:
                print(log_path.read_text(encoding='utf-8', errors='replace'), file=sys.stderr)
    print(json.dumps({'http_checks': count, 'real_core': args.real_core, 'geoip_database': args.geodata, 'scheduled_refresh': args.scheduler, 'tun': 'not enabled', 'system_proxy': 'not modified', 'result': 'passed'}))


if __name__ == '__main__':
    main()
