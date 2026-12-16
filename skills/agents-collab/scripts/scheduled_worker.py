"""Experimental single-attempt host for a previously recorded packet-only assignment.

The operator, not the task, supplies an independently authorized, isolated runner.
See references/scheduled-worker.md. Neither the environment nor receipts prove authority.
"""
import argparse
from contextlib import contextmanager
import datetime as dt
import json
import math
import os
from pathlib import Path
import pwd
import re
import selectors
import signal
import subprocess
import sys
import time

if __name__ == '__main__':
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(Path(__file__).resolve().parent))

import backend
from backend import safe

SETTINGS = Path(pwd.getpwuid(os.getuid()).pw_dir) / '.config/agents-collab'
POLICY = SETTINGS / 'scheduled-workers.json'
RESERVE = 5  # Leave time for local cleanup and reconciliation.


def require(ok, message):
    if not ok:
        raise ValueError(message)


def context():
    job, slot, project, deadline = (os.environ['SCHEDULED_' + k] for k in
                                    ('JOB', 'SLOT', 'PROJECT', 'DEADLINE_MONOTONIC'))
    due = dt.datetime.fromisoformat(slot)
    require(due.utcoffset() == dt.timedelta(0) and due.isoformat(timespec='microseconds') == slot
            and re.fullmatch('[a-z0-9][a-z0-9-]{0,63}', job), 'invalid scheduled identity')
    require(Path(project).is_dir() and str(Path(project).resolve(strict=True)) == project,
            'expected canonical project')
    end = float(deadline)
    require(0 < end - time.monotonic() <= 3600, 'invalid scheduler deadline')
    session = Path(os.environ['FREEHAND_SESSION']).name
    require(session and session not in ('.', '..'), 'missing lead session')
    return dict(job=job, slot=slot, project=project, session=session), end


def private(path, limit):
    path = safe.safe_path(path)
    st = path.stat()
    require(st.st_uid == os.getuid() and not st.st_mode & 0o077, 'expected owner-only file')
    return safe.read_regular(path, limit)


def authorize(run, state, assignment, effort):
    spec, requested = assignment['spec'], assignment['requested']
    require(run['project'] == state['spec']['repository'], 'wrong repository')
    require((spec['role'], requested['transport']) in {('writer', 'claude-cli'), ('reviewer', 'freehand-cli')}
            and effort not in ('auto', 'inherit', 'interface-default') and requested['model'] != 'auto',
            'unsupported scheduled role or controls')
    key = dict(job=run['job'], project=run['project'], record_project=state['spec']['project'],
               role=spec['role'], agent=spec['agent'], transport=requested['transport'],
               model=requested['model'], effort=effort)
    require(not backend.overlap(POLICY.parent, Path(run['project'])), 'settings overlap project')
    rules = safe.strict_json(private(POLICY, 65536))
    require(isinstance(rules, list) and all(isinstance(r, dict) and set(r) == set(key) |
            {'runner', 'sha256', 'seconds'} for r in rules), 'invalid worker policy')
    matches = [r for r in rules if all(r[k] == v for k, v in key.items())]
    require(len(matches) == 1, 'one explicit worker policy required')
    rule = matches[0]
    require(type(rule['seconds']) is int and 1 <= rule['seconds'] <= 3600, 'invalid call limit')
    path = safe.safe_path(rule['runner'])
    require(str(path) == rule['runner'] and path.parent == POLICY.parent, 'runner outside settings')
    code = private(path, 256 * 1024)
    require(safe.digest(code) == rule['sha256'], 'runner pin mismatch')
    return rule, code


def remaining(end, wall):
    left = min(end - time.monotonic(), wall - time.time())
    if not math.isfinite(left) or left <= 0:
        raise TimeoutError('worker deadline reached')
    return left


# Hash the bytes actually executed, not merely a path inspected before launch.
BOOT = """import hashlib, sys
code = open('runner.py', 'rb').read(262145)
if hashlib.sha256(code).hexdigest() != sys.argv[1]:
    sys.exit(1)
exec(compile(code, 'runner.py', 'exec'), {'__name__': '__main__'})
"""


def check_platform():
    require(all(hasattr(os, name) for name in ('waitid', 'P_PID', 'WNOWAIT', 'WEXITED', 'WNOHANG'))
            and signal.getsignal(signal.SIGCHLD) == signal.SIG_DFL,
            'scheduled worker needs non-reaping waitid and default child handling')


@contextmanager
def cancellation():
    # Only flag a stop: never raise across Popen, group cleanup or wait.
    stopped = False

    def stop(*_):
        nonlocal stopped
        stopped = True

    def check():
        if stopped:
            raise InterruptedError('scheduled worker cancelled')

    previous = {}
    try:
        for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
            previous[sig] = signal.signal(sig, stop)
        yield check
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)
    check()


def stop_group(pid):
    try:
        os.killpg(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    except PermissionError:
        # Darwin reports EPERM even for a group containing only the unreaped
        # leader. Never ignore a live member, an absent leader or a failed check.
        if sys.platform != 'darwin':
            raise
        rows = subprocess.check_output(['/bin/ps', '-A', '-o', 'pid=,pgid=,stat='],
                                       timeout=1, env={'LC_ALL': 'C'}).splitlines()
        target = str(pid).encode()
        members = [(process, status[:1]) for process, group, status in
                   (row.split() for row in rows) if group == target]
        if members != [(target, b'Z')]:
            raise


def supervise(folder, end, wall, pin):
    """Keep a bounded raw stream, including on interruption. No ambient worker config."""
    check_platform()
    fd = os.open(folder / 'events', os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, 'wb') as stream, (folder / 'request.json').open('rb') as request, \
            selectors.DefaultSelector() as poll, cancellation() as check:
        remaining(end, wall)
        check()
        proc = subprocess.Popen([sys.executable, '-I', '-B', '-S', '-c', BOOT, pin], cwd=folder,
                                env={'PATH': '/usr/bin:/bin', 'HOME': str(folder)}, start_new_session=True,
                                stdin=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            poll.register(proc.stdout, selectors.EVENT_READ)
            while True:
                check()
                if not poll.select(min(0.1, remaining(end, wall))):
                    continue
                data = os.read(proc.stdout.fileno(), 65536)
                if not data:
                    break
                require(stream.tell() + len(data) <= backend.MAX_INPUT, 'worker stream too large')
                stream.write(data)
            # EOF need not mean exit. Keep the leader unreaped so its ID cannot
            # be reused until every remaining local group member is signalled.
            while not os.waitid(os.P_PID, proc.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT):
                check()
                time.sleep(min(0.025, remaining(end, wall)))
        finally:
            try:
                stop_group(proc.pid)
            finally:
                proc.stdout.close()
                proc.wait(timeout=2)
        check()
        remaining(end, wall)
        return proc.returncode


def terminal(raw, dispatch, effort):
    model = dispatch['requested']['model']
    if dispatch['role'] == 'writer':
        report = safe.strict_json(raw)
        require(report['message_sha256'] == dispatch['message_sha256'] and report['effort'] == effort
                and report['isolated'] is True and report['tools'] == [] and report['fresh'] is True,
                'invalid writer receipt')
        sid = report['session_id']
    else:
        events = [safe.strict_json(line) for line in raw.splitlines() if line.strip()]
        require(len(events) >= 2 and events[0]['type'] == 'session' and events[0]['resumed'] is False
                and events[-1]['type'] == 'result' and events[-1]['status'] == 'done'
                and events[-1]['usage']['tool_calls'] == 0
                and not any(e['type'].startswith(('session', 'result', 'tool')) for e in events[1:-1]),
                'expected fresh tool-free reviewer stream')
        sid, report = events[0]['id'], events[-1]
    require(isinstance(sid, str) and sid.strip() == sid and 0 < len(sid) <= 256
            and report['model'] == model and isinstance(report['summary'], str) and report['summary'].strip(),
            'missing session or mismatched worker result')
    return sid, report['summary'].encode('utf-8')


def run(record, assignment_id):
    run_id, outer = context()
    args = argparse.Namespace(config=str(SETTINGS / 'backend.json'), actor='lead', assignment=assignment_id)
    require(POLICY.is_file(), 'no scheduled worker policy')
    check_platform()
    engine = backend.Backend(args)
    state = engine.bind(record)
    item = backend.launching_assignment(state, assignment_id, 'scheduled worker')
    spec = item['spec']
    require(len(item['observations']) == 1 and item['observations'][0]['receipt']['state'] == 'launching',
            'only the original launch intent is supported')
    resolved = backend.assignment_effort(engine, state, item)
    effort = resolved['resolved'] if resolved else item['requested']['reasoning']
    rule, code = authorize(run_id, state, item, effort)
    wall = item['deadline'] - RESERVE
    end = min(outer - RESERVE, time.monotonic() + rule['seconds'],
              time.monotonic() + wall - time.time())
    remaining(end, wall)
    dispatch = backend.render_dispatch(engine, args, state, item['requested']['transport'])
    require(dispatch['requested'] == item['requested'] and dispatch.get('effort_resolution') == resolved
            and dispatch['message_sha256'] == safe.digest(dispatch['message'].encode()), 'dispatch mismatch')
    # Exclusive creation is a durable stop, not a lock to remove for retry.
    folder = engine.host / ('scheduled-' + safe.digest(assignment_id.encode()))
    folder.mkdir(mode=0o700)
    request = dict(run=run_id, record_sha256=state['record_sha256'], dispatch=dispatch,
                   effort=effort, deadline_monotonic=end, runner_sha256=rule['sha256'])
    request_bytes = backend.encoded(request)
    safe.atomic_write(folder / 'request.json', request_bytes)
    safe.atomic_write(folder / 'runner.py', code)

    def check(snapshot):
        require(private(folder / 'request.json', len(request_bytes)) == request_bytes, 'request changed')
        backend.verify_dispatch_snapshot(engine, snapshot)
        require(authorize(run_id, snapshot, item, effort) == (rule, code), 'authorization changed')
        remaining(end, wall)

    try:
        check(state)
        rc = supervise(folder, end, wall, rule['sha256'])
        safe.atomic_write(folder / 'exit.json', backend.encoded({'exit_code': rc}))
        require(rc == 0, 'runner did not exit successfully')
        check(state)
        events = folder / 'events'
        sid, summary = terminal(safe.read_regular(events, backend.MAX_INPUT), dispatch, effort)
        prior = {o['receipt'].get('invocation') for a in state['assignments'] for o in a['observations']}
        require(sid not in prior and sid != run_id['session'], 'reused session')
        output = engine.output_path(spec['output_destination'], registered=True)
        safe.atomic_write(output, summary)
        observed = backend.parser().parse_args(['observe', '--record', str(record), '--assignment', assignment_id,
            '--state', 'completed', '--invocation', sid, '--exit-code', '0', '--interface-model', rule['model'],
            '--interface-effort', effort, '--boundary-observations',
            'Pinned packet-only host runner; interface controls, isolation and effort not independently attested.'])
        backend.check_observation(observed)
        engine.begin('scheduled-worker')
        check(state)
        engine.mutation('assignment', 'observe', backend.receipt(observed, state, effort=resolved),
                        expected_revision=state['revision'])
        if spec['role'] == 'reviewer':
            current = engine.bind(record)
            require(current['revision'] == state['revision'] + 1, 'concurrent record change')
            check(current)
            command = backend.parser().parse_args(['import-review', '--record', str(record),
                        '--input', str(output), '--freehand-events', str(events)])
            verified = backend.run_bound(engine, command, current)
            require(verified['valid_review'], 'review import rejected')
        final = engine.bind(record)
        check(final)
        completed, = [a for a in final['assignments'] if a['spec']['id'] == assignment_id]
        require(completed['state'] == 'completed' and completed['observations'][-1]['receipt']['invocation'] == sid
                and safe.read_regular(output, backend.MAX_INPUT) == summary, 'completion mismatch')
        remaining(end, wall)
        engine.finish()
        result = dict(assignment=assignment_id, role=spec['role'], session=sid,
                      packet=dispatch['packet'], artifact=dispatch['artifact'],
                      summary_sha256=safe.digest(summary), review_imported=spec['role'] == 'reviewer',
                      verdict=safe.strict_json(summary)['verdict'] if spec['role'] == 'reviewer' else None,
                      task_accepted=False)
        safe.atomic_write(folder / 'receipt.json', backend.encoded(result))
        return result
    except Exception as exc:
        safe.atomic_write(folder / 'hold.json', backend.encoded({'error': type(exc).__name__, 'retry': False}))
        raise


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--record', required=True)
    parser.add_argument('--assignment', required=True)
    opts = parser.parse_args()
    try:
        print(json.dumps(run(opts.record, opts.assignment)))
    except Exception as error:
        sys.exit('Scheduled worker held (' + type(error).__name__ + '); inspect original record and private attempt. Do not retry.')
