import os
import subprocess
import sys
from types import SimpleNamespace

import pytest

import server.elevation as elevation


@pytest.mark.skipif(sys.platform != 'win32', reason='Windows process handle API')
def test_windows_native_query_of_live_process():
    broker = SimpleNamespace(rpc=lambda *a, **k: pytest.fail('native handle unavailable'))
    process = elevation.ElevatedProcess(broker, os.getpid())
    try:
        assert process._handle is not None
        assert process.poll() is None
    finally:
        process.__del__()


def test_native_poll_does_not_wait_for_broker_and_closes_exited_handle(monkeypatch):
    closed = []
    state = {'wait': 258, 'code': 259}
    native = SimpleNamespace(
        WaitForSingleObject=lambda handle, timeout: state['wait'],
        GetExitCodeProcess=lambda handle: state['code'],
        CloseHandle=closed.append,
    )
    monkeypatch.setattr(elevation, '_open_process', lambda pid: (native, 42))
    broker = SimpleNamespace(rpc=lambda *a, **k: pytest.fail('status must not use pipe RPC'))
    process = elevation.ElevatedProcess(broker, 123)
    for _ in range(100):
        assert process.poll() is None
    with pytest.raises(subprocess.TimeoutExpired):
        process.wait(timeout=0)
    # 259 is a valid exit code: use the signaled handle to distinguish it from
    # STILL_ACTIVE, rather than treating this terminated child as still alive.
    state['wait'] = 0
    assert process.poll() == 259
    assert process.poll() == 259
    process.__del__()
    assert closed == [42]


def test_process_handle_released_when_wrapper_is_discarded(monkeypatch):
    closed = []
    native = SimpleNamespace(CloseHandle=closed.append)
    monkeypatch.setattr(elevation, '_open_process', lambda pid: (native, 42))
    process = elevation.ElevatedProcess(None, 123)
    process.__del__()
    process.__del__()
    assert closed == [42]


def test_restricted_process_access_falls_back_to_helper(monkeypatch):
    def denied(pid):
        raise OSError('access denied')
    monkeypatch.setattr(elevation, '_open_process', denied)
    calls = []
    def rpc(op, **kwargs):
        calls.append((op, kwargs))
        return {'code': None}
    process = elevation.ElevatedProcess(SimpleNamespace(rpc=rpc), 123)
    assert process.poll() is None
    assert calls == [('poll', {'pid': 123})]


def test_desktop_elevation_reenters_its_own_executable(tmp_path, monkeypatch):
    executable = tmp_path / 'desktop folder' / 'ClashStudio.exe'
    executable.parent.mkdir()
    executable.touch()
    monkeypatch.setenv('CLASH_STUDIO_NATIVE_HELPER', str(executable))
    broker = elevation.Elevation(tmp_path, tmp_path / 'user data')
    broker.token = 'a' * 64
    command, arguments = broker.helper_command('pipe', 123, 'S-1-5-21-123')
    assert command == executable
    assert arguments.startswith('--core-helper ')
    assert 'python' not in arguments
    assert '"' + str((tmp_path / 'user data').resolve()) + '"' in arguments


def test_desktop_missing_executable_does_not_silently_launch_python(tmp_path, monkeypatch):
    from fastapi import HTTPException
    monkeypatch.setenv('CLASH_STUDIO_NATIVE_HELPER', str(tmp_path / 'missing.exe'))
    with pytest.raises(HTTPException) as error:
        elevation.Elevation(tmp_path).helper_command('pipe', 123, 'S-1-5-21-123')
    assert error.value.status_code == 503


def test_source_launch_keeps_python_helper_compatibility(tmp_path, monkeypatch):
    monkeypatch.delenv('CLASH_STUDIO_NATIVE_HELPER', raising=False)
    executable, arguments = elevation.Elevation(tmp_path).helper_command('pipe', 123, 'S-1-5-21-123')
    assert executable.name == 'pythonw.exe'
    assert '--core-helper' in arguments
    assert str(tmp_path / 'run.py') in arguments


def test_helper_start_error_preserves_safe_stage_and_windows_error(tmp_path):
    import json
    from fastapi import HTTPException
    broker = elevation.Elevation(tmp_path)
    broker.connection = SimpleNamespace(send_bytes=lambda value: None, poll=lambda timeout: True,
        recv_bytes=lambda limit: json.dumps({'ok':False, 'code':'HELPER_CORE_SPAWN', 'error':'内核启动失败', 'os_error':2}).encode())
    with pytest.raises(HTTPException) as error:
        broker.rpc('start', candidate='candidate-test.yaml')
    assert error.value.detail == {'code':'HELPER_CORE_SPAWN', 'message':'内核启动失败', 'os_error':2}


def test_compatibility_mode_still_requests_uac_through_main_executable(tmp_path, monkeypatch):
    executable = tmp_path / 'ClashStudio.exe'
    executable.touch()
    monkeypatch.setenv('CLASH_STUDIO_NATIVE_HELPER', str(executable))
    monkeypatch.setenv('CLASH_STUDIO_HELPER_MODE', 'compat')
    command, arguments = elevation.Elevation(tmp_path).helper_command('pipe', 123, 'S-1-5-21-123')
    assert command == executable
    assert arguments.startswith('--core-helper-compat ')
    assert 'python' not in arguments
