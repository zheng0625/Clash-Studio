"""Compare the native configuration core with the existing Python implementation.

Build first: cargo build --manifest-path src-tauri/backend/Cargo.toml
This harness uses synthetic configurations only and never starts Mihomo.
"""
from __future__ import annotations

import argparse
import itertools
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / 'vendor'))

from app.ai_rules import catalogue
from app.engine import compile_config, dump_config, parse_config
from server.contracts import envelope
from server.modules import Workspace, compose
from server.runtime import Runtime
from server.settings import ClientSettings
from types import SimpleNamespace


def requests():
    fixture = json.loads((ROOT / 'tests/fixtures/backend-contract.json').read_text(encoding='utf-8'))
    yield {'op': 'catalogue'}
    for row in fixture['valid']:
        yield {'op': 'parse', 'source': row['yaml']}
    for source in fixture['invalid'] + [
        'proxies: []\nx: &x [*x]', 'proxies: []\nx: {1: value}',
        'proxies: []\nrules: [1]', 'proxies: []\nproxy-providers: {p: []}',
        'proxies: []\nproxy-groups: [{name: A, type: select, proxies: [1]}]',
        'proxies: []\nx: !unknown secret',
        'proxies: []\nx: ' + '[' * 65 + 'null' + ']' * 65,
        'proxies: []\n---\nproxies: []',
        'proxies: []\nx: {a: 1, a: 2}',
    ]:
        yield {'op': 'parse', 'source': source}
    for status in [400, 401, 403, 404, 409, 413, 422, 428, 429, 500, 501, 502, 503, 504]:
        for detail in ['test', [{'loc': ['body'], 'msg': 'invalid'}], {'message': 'failed', 'code': 'CUSTOM', 'retryable': False, 'rollback': {'ok': True}}]:
            yield {'op': 'envelope', 'status': status, 'detail': detail, 'operation_id': 'test-id'}
    config = {
        'proxies': [{'name': 'A', 'type': 'socks5', 'server': 'example.invalid', 'port': 9},
                    {'name': 'B', 'type': 'ss', 'server': 'example.invalid', 'port': 9, 'password': 'synthetic'}],
        'proxy-groups': [{'name': 'Work', 'type': 'select', 'proxies': ['A', 'B']},
                         {'name': 'Open', 'type': 'select', 'proxies': ['Work', 'DIRECT']}],
        'rules': ['DOMAIN,example.org,A', 'DOMAIN-SUFFIX,chatgpt.com,Work', 'MATCH,Open'],
    }
    source = dump_config(config)
    edits = [
        {}, {'proxy_renames': {'A': '节点甲'}}, {'proxy_renames': {'A': 'B'}},
        {'proxy_renames': {'A': 'DIRECT'}}, {'proxy_renames': {'missing': 'X'}},
        {'excluded_proxies': ['A']}, {'excluded_proxies': ['A', 'B']},
        {'deleted_groups': ['Work']}, {'group_overrides': {'Work': {'name': '办公'}}},
        {'group_overrides': {'missing': {'name': 'X'}}},
        {'group_overrides': {'Work': {'proxies': ['Open']}}},
        {'new_groups': [{'name': 'Other', 'type': 'url-test', 'proxies': ['A'], 'url': 'https://example.invalid', 'interval': 30}]},
        {'new_groups': [{'name': 'Other', 'type': 'url-test', 'proxies': ['A'], 'interval': True}]},
        {'new_groups': [{'name': 'Other', 'type': 'unknown', 'proxies': []}]},
        {'removed_rules': ['DOMAIN,example.org,A'], 'added_rules': ['DOMAIN,test.invalid,Work'], 'rule_order': ['MATCH,Open']},
        {'added_rules': ['AND,((DOMAIN,a),(NETWORK,TCP)),A', 'IP-CIDR,10.0.0.0/8,A,no-resolve']},
        {'added_rules': ['INVALID', 'DOMAIN', 'DOMAIN,,A', 'AND,(broken,A', 'MATCH,missing']},
        {'ai_routing': {'group': 'Work', 'enabled': True}},
        {'ai_routing': {'group': 'missing', 'enabled': True}},
        {'ai_routing': {'group': 'Work', 'enabled': False}},
    ]
    for edit in edits:
        yield {'op': 'compile', 'source': source, 'edits': edit}
    # Exercise combinations rather than just independently successful edits.
    for rename, excluded, group_name, ordered in itertools.product([False, True], repeat=4):
        yield {'op': 'compile', 'source': source, 'edits': {
            'proxy_renames': {'A': '甲'} if rename else {},
            'excluded_proxies': ['B'] if excluded else [],
            'group_overrides': {'Work': {'name': '办公'}} if group_name else {},
            'rule_order': ['MATCH,Open'] if ordered else [],
        }}
    variants = [
        {'proxy-providers': {'remote': {'type': 'http', 'proxy': 'A'}}, 'proxy-groups': [{'name': 'Work', 'type': 'select', 'use': ['remote']}]},
        {'rule-providers': {'r': {'type': 'http'}}, 'rules': ['RULE-SET,r,A', 'RULE-SET,missing,A', 'MATCH,DIRECT']},
        {'sub-rules': {'child': ['DOMAIN,a,A', 'MATCH,missing']}, 'rules': ['SUB-RULE,(NETWORK,TCP),child', 'MATCH,DIRECT']},
        {'sub-rules': {'child': 'invalid'}, 'rules': ['SUB-RULE,(NETWORK,TCP),missing', 'MATCH,DIRECT']},
        {'proxies': [{'name': 'A', 'type': 'socks5', 'dialer-proxy': 'B'}, {'name': 'B', 'type': 'socks5', 'dialer-proxy': 'missing'}]},
    ]
    for extra in variants:
        for edit in [{}, {'proxy_renames': {'A': '甲'}}]:
            yield {'op': 'compile', 'source': dump_config(config | extra), 'edits': edit}
    for target, strict in itertools.product(['A', 'Work', 'Open', 'DIRECT', 'REJECT', 'missing'], [True, False]):
        for default in ['', 'REJECT', 'missing']:
            yield {'op': 'compose', 'source': source, 'profile_id': 'profile', 'workspace': {
                'revision': 3,
                'modules': [{'id': 'm', 'name': '工作', 'target': target, 'strict': strict,
                             'matches': [{'kind': 'DOMAIN-SUFFIX', 'value': ' example.org '},
                                         {'kind': 'IP-CIDR', 'value': '10.0.0.1/8'}]}],
                'plans': {'profile': {'module_ids': ['m'], 'default_target': default}},
            }}
    for target, extra in [
        ('Work', {'proxies': [{'name': 'A', 'type': 'direct'}, {'name': 'B', 'type': 'dns'}]}),
        ('Work', {'proxies': [{'name': 'A', 'type': 'socks5', 'dialer-proxy': 'Open'}, {'name': 'B', 'type': 'socks5'}]}),
        ('Work', {'proxy-groups': [{'name': 'Work', 'type': 'select', 'include-all': True}]}),
        ('Work', {'proxy-groups': [{'name': 'Work', 'type': 'select', 'proxies': []}]}),
    ]:
        yield {'op': 'compose', 'source': dump_config(config | extra), 'profile_id': 'profile', 'workspace': {
            'modules': [{'id': 'm', 'name': '工作', 'target': target, 'matches': [{'kind': 'IP-CIDR6', 'value': 'invalid'}]}],
            'plans': {'profile': {'module_ids': ['m']}},
        }}
    demo = (ROOT / 'vendor/examples/demo.yaml').read_text(encoding='utf-8')
    yield {'op': 'compile', 'source': demo, 'edits': {}}
    unsafe = {
        'proxies': [{'name': 'A', 'type': 'socks5'}],
        'proxy-groups': [{'name': 'ClashStudio-DNS', 'type': 'select', 'proxies': ['DIRECT']}],
        'listeners': [{'name': 'untrusted'}], 'external-ui': 'untrusted', 'port': 80,
        'dns': {'enable': True, 'listen': ':53', 'nameserver': ['udp://127.0.0.1:5353'],
                'fallback': ['system'], 'fallback-filter': {'geoip': True},
                'nameserver-policy': {'+.example.org': ['system']},
                'proxy-server-nameserver-policy': {'+.example.org': ['system']}, 'prefer-h3': True},
    }
    for override, protection, tun, ipv6, linux in itertools.product([False, True], repeat=5):
        yield {'op': 'prepare', 'config': unsafe, 'settings': {
            'dns_override': {'enabled': override}, 'dns_leak_prevention': protection, 'ipv6': ipv6,
        }, 'tun': tun, 'linux': linux}
    for auth, linux in itertools.product([False, True], repeat=2):
        yield {'op': 'prepare', 'config': unsafe, 'settings': {
            'allow_lan': True, 'lan_auth': auth, 'lan_password': 'synthetic-password',
        }, 'tun': False, 'linux': linux}


def expected(request):
    op = request['op']
    if op == 'parse':
        return parse_config(request['source'])
    if op == 'compile':
        return compile_config(request['source'], request['edits'])
    if op == 'compose':
        return compose(request['source'], request['profile_id'], Workspace.model_validate(request['workspace']))
    if op == 'catalogue':
        return catalogue()
    if op == 'envelope':
        return envelope(request['status'], request['detail'], request.get('operation_id'))
    if op == 'prepare':
        preferences = ClientSettings(**request['settings'])
        runtime = SimpleNamespace(settings=SimpleNamespace(load=lambda: preferences),
            controller_port=18890, secret='synthetic-secret', routing_mode='rule',
            platform=SimpleNamespace(info={'os': 'linux' if request['linux'] else 'windows'}))
        return parse_config(Runtime.prepare(runtime, {'config': request['config']}, 17890, request['tun'], 'mixed'))
    raise AssertionError(op)


def normalize(value):
    if not isinstance(value, dict):
        return value
    value = dict(value)
    if 'yaml' in value:
        # Formatting/comments are intentionally excluded; YAML semantics must match.
        assert parse_config(value.pop('yaml')) == value['config']
    for field in ['warnings', 'errors']:
        if field in value:
            value[field] = sorted(value[field])
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'src-tauri/backend/target/debug/backend-contract.exe')
    args = parser.parse_args()
    cases = list(requests())
    result = subprocess.run([str(args.binary.resolve())], input=''.join(json.dumps(r, ensure_ascii=False) + '\n' for r in cases),
                            encoding='utf-8', capture_output=True, timeout=60, check=True)
    lines = result.stdout.splitlines()
    assert len(lines) == len(cases), 'Native harness did not respond to every request'
    failures = []
    for index, (request, line) in enumerate(zip(cases, lines)):
        actual = json.loads(line)
        try:
            reference = expected(request)
        except Exception:
            if actual['ok']:
                failures.append(f'{index}: {request["op"]}: Rust accepted Python-rejected input')
            continue
        if not actual['ok']:
            failures.append(f'{index}: {request["op"]}: Rust rejected valid input: {actual["error"]}')
        elif normalize(actual['data']) != normalize(reference):
            # Only synthetic fixtures are passed to this script.
            failures.append(f'{index}: {request["op"]}: semantic mismatch\nRust: {normalize(actual["data"])}\nPython: {normalize(reference)}')
    if failures:
        raise SystemExit('\n'.join(failures))
    print(json.dumps({'cases': len(cases), 'passed': len(cases), 'scope': 'configuration core; no core process or system proxy changes'}, ensure_ascii=False))


if __name__ == '__main__':
    main()
