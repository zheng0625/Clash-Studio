import concurrent.futures
import sqlite3

import pytest
from fastapi.testclient import TestClient

from app.engine import empty_edits
from app.main import create_app
from app.store import StaleRevision, Store


YAML = 'proxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n'


def create(store):
    return store.create('订阅 / : 名称', 'file', '', YAML, empty_edits(), YAML, {})


def test_yaml_lifecycle_backfill_and_stale_updates(tmp_path):
    store = Store(tmp_path)
    key = create(store)
    path = store.yaml_path(key)
    assert path.read_text(encoding='utf-8') == YAML
    updated = YAML.replace('DIRECT', 'REJECT')
    store.update(key, 1, {'published': updated}, 'publish')
    assert path.read_text(encoding='utf-8') == updated
    with pytest.raises(StaleRevision):
        store.update(key, 1, {'published': YAML})
    assert path.read_text(encoding='utf-8') == updated
    path.unlink()
    Store(tmp_path)
    assert path.read_text(encoding='utf-8') == updated
    path.write_text('# manual copy\n' + updated, encoding='utf-8')
    Store(tmp_path)
    assert path.read_text(encoding='utf-8').startswith('# manual copy')
    store.delete(key, 2)
    assert not path.exists()


@pytest.mark.parametrize('operation', ['create', 'update'])
def test_yaml_write_failure_rolls_back_database(tmp_path, monkeypatch, operation):
    store = Store(tmp_path)
    key = create(store) if operation == 'update' else None
    def fail(*args):
        raise OSError('simulated disk failure')
    monkeypatch.setattr(store, '_write_yaml', fail)
    with pytest.raises(OSError):
        if operation == 'create':
            create(store)
        else:
            store.update(key, 1, {'published': '# changed\n' + YAML})
    assert not list(store.yaml_directory.glob('*.tmp'))
    if key:
        assert store.get(key)['revision'] == 1
        assert store.yaml_path(key).read_text(encoding='utf-8') == YAML
    else:
        assert store.list() == []
        assert list(store.yaml_directory.iterdir()) == []


@pytest.mark.parametrize('operation', ['create', 'update', 'delete'])
def test_commit_failure_undoes_yaml_change(tmp_path, monkeypatch, operation):
    store = Store(tmp_path)
    key = create(store) if operation != 'create' else None
    real_connect = sqlite3.connect
    class FailingCommit(sqlite3.Connection):
        def commit(self):
            raise sqlite3.OperationalError('simulated commit failure')
    with monkeypatch.context() as patch:
        patch.setattr(sqlite3, 'connect', lambda *a, **k: real_connect(*a, **k, factory=FailingCommit))
        with pytest.raises(sqlite3.OperationalError):
            if operation == 'create':
                create(store)
            elif operation == 'update':
                store.update(key, 1, {'published': '# changed\n' + YAML})
            else:
                store.delete(key, 1)
    if key:
        assert store.get(key)['revision'] == 1
        assert store.yaml_path(key).read_text(encoding='utf-8') == YAML
    else:
        assert store.list() == []
        assert list(store.yaml_directory.iterdir()) == []


def test_concurrent_publish_keeps_file_and_database_consistent(tmp_path):
    store = Store(tmp_path)
    key = create(store)
    def publish(index):
        try:
            store.update(key, 1, {'published': f'# version {index}\n' + YAML})
            return True
        except StaleRevision:
            return False
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        assert sorted(pool.map(publish, [1, 2])) == [False, True]
    assert store.yaml_path(key).read_text(encoding='utf-8') == store.get(key)['published']
    for value in ['../outside', 'a/b', 'a\\b', 'a:b']:
        with pytest.raises(ValueError):
            store.yaml_path(value)


def test_api_import_publish_refresh_restore_and_delete_sync_yaml(tmp_path):
    with TestClient(create_app(tmp_path)) as client:
        headers = {'X-Clash-Studio': '1'}
        response = client.post('/api/subscriptions', headers=headers, json={'title':'Test', 'source_type':'file', 'yaml':YAML})
        assert response.status_code == 201, response.text
        profile = response.json()
        path = tmp_path / 'subscriptions' / (profile['id'] + '.yaml')
        def matches():
            assert path.read_text(encoding='utf-8') == client.get(profile['subscription_path']).text
        matches()
        edits = empty_edits()
        edits['added_rules'] = ['DOMAIN,example.invalid,REJECT']
        response = client.put(f"/api/subscriptions/{profile['id']}/edits", headers=headers, json={'revision':profile['revision'], 'edits':edits})
        assert response.status_code == 200, response.text
        profile = response.json()
        matches()
        response = client.post(f"/api/subscriptions/{profile['id']}/refresh", headers=headers, json={'revision':profile['revision'], 'yaml':YAML.replace('MATCH,DIRECT', 'MATCH,REJECT')})
        assert response.status_code == 200, response.text
        profile = response.json()
        matches()
        history = client.get(f"/api/subscriptions/{profile['id']}/history").json()
        response = client.post(f"/api/subscriptions/{profile['id']}/history/{history[-1]['id']}/restore", headers=headers, json={'revision':profile['revision']})
        assert response.status_code == 200, response.text
        profile = response.json()
        matches()
        assert client.delete(f"/api/subscriptions/{profile['id']}?revision={profile['revision']}", headers=headers).status_code == 200
        assert not path.exists()
