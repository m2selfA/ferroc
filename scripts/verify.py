#!/usr/bin/env python3
"""Shared native Cargo verification; fresh evidence root, no release publication.

Requires Python >=3.11 and libtest --logfile. The latter is deprecated upstream:
unsupported or incomplete logs fail closed instead of parsing nested stdout.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time
import uuid


class VerificationError(RuntimeError):
    pass


def require(condition, message):
    if not condition:
        raise VerificationError(message)


def sha256(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')


def source_inputs(root):
    files = [root / n for n in ['Cargo.toml', 'Cargo.lock', 'build.rs']]
    for folder, pattern in [('src', '*.rs'), ('tests', '*.rs'), ('scripts', '*.py')]:
        files += list((root / folder).rglob(pattern))
    files += list((root / 'assets').rglob('*'))
    files += list((root / 'tests/fixtures').rglob('*'))
    files += [root / '.github/workflows/ci.yml', root / 'scripts/verify.ps1']
    return {p.relative_to(root).as_posix(): sha256(p) for p in sorted(set(files)) if p.is_file()}


def members(text):
    found = []
    for line in text.splitlines():
        if not line:
            continue
        if line.endswith(': test'):
            name = line[:-6]
            require(name and not any(c.isspace() for c in name), 'invalid test name')
            found.append(name)
        elif re.fullmatch(r'\d+ tests?, 0 benchmarks?', line):
            require(int(line.split()[0]) == len(found), 'enumeration summary differs')
        else:
            raise VerificationError('unexpected libtest enumeration line: ' + line)
    require(len(found) == len(set(found)), 'duplicate enumerated member')
    return set(found)


def parent_results(text, expected, ignored, exit_code):
    """Use libtest's own file, never a merged stdout summary or child counts."""
    require(ignored <= expected, 'ignored set not a subset')
    observed = {}
    for line in text.splitlines():
        if line.startswith('ok '):
            state, name = 'ok', line[3:]
        elif line.startswith('failed '):
            state, name = 'failed', line[7:]
        elif line.startswith('ignored '):
            state, name = 'ignored', line[8:]
        elif line.startswith('ignored: '):
            matches = [n for n in ignored if line.endswith(' ' + n)]
            require(len(matches) == 1, 'ignored reason does not identify one member')
            state, name = 'ignored', matches[0]
        else:
            raise VerificationError('unknown parent log record: ' + line)
        require(name in expected and name not in observed, 'unknown/duplicate parent member: ' + name)
        require((name in ignored) == (state == 'ignored'), 'ignored member changed status')
        observed[name] = state
    require(set(observed) == expected, 'parent log missing members')
    require(exit_code == 0, 'test process nonzero exit')
    require('failed' not in observed.values(), 'failed member in parent log')
    return {'passed': sum(v == 'ok' for v in observed.values()), 'failed': 0,
            'ignored': len(ignored), 'members': sorted(observed), 'emptyTarget': not expected}


def path_equal(a, b):
    return os.path.normcase(str(Path(a).resolve())) == os.path.normcase(str(Path(b).resolve()))


def verification_package(metadata, root):
    own = [p for p in metadata['packages'] if path_equal(p['manifest_path'], root / 'Cargo.toml')]
    require(len(own) == 1, 'metadata package missing or ambiguous')
    require(isinstance(own[0]['features'], dict), 'invalid metadata feature set')
    return own[0]

def cargo_artifacts(text, root, target_dir, target, test, release, features):
    rows = [json.loads(line) for line in text.splitlines() if line]
    end = [r for r in rows if r.get('reason') == 'build-finished']
    require(len(end) == 1 and end[0].get('success') is True, 'missing successful Cargo finish')
    result = []
    for r in rows:
        if r.get('reason') != 'compiler-artifact' or not r.get('executable'):
            continue
        if not path_equal(r['manifest_path'], root / 'Cargo.toml') or r['profile']['test'] != test:
            continue
        p = Path(r['executable']).resolve()
        require(p.is_relative_to(target_dir.resolve() / target), 'Cargo executable outside explicit target')
        require(r['profile']['opt_level'] == ('3' if release else '0'), 'Cargo profile mismatch')
        require(set(r['features']) == set(features), 'Cargo feature mismatch')
        require(p.is_file(), 'Cargo executable absent')
        key = ':'.join(r['target']['kind']) + ':' + r['target']['name']
        require(not any(x['key'] == key for x in result), 'duplicate Cargo target')
        with p.open('rb') as f:
            magic = f.read(4)
        require(magic[:2] == b'MZ' if 'windows' in target else magic == b'\x7fELF', 'wrong native image type')
        result.append({'key': key, 'path': str(p), 'sha256': sha256(p), 'cargo': r})
    require(result, 'no selected Cargo artifacts')
    return result


def failure_diagnostics(folder, record):
    """Bounded human diagnostics only; original files remain the verification source."""
    limit = 64 * 1024
    print(f"[verification failure] {folder}: exit={record['exitCode']} "
          f"timedOut={record['timedOut']}", file=sys.stderr, flush=True)
    for name in ['stdout.log', 'stderr.log']:
        path = folder / name
        try:
            with path.open('rb') as stream:
                size = stream.seek(0, os.SEEK_END)
                stream.seek(max(0, size - limit))
                raw = stream.read(limit)
            print(f'[{name}] last {len(raw)} of {size} bytes; full original: {path}',
                  file=sys.stderr)
            # Prefix every line so child text cannot become a CI workflow command.
            for line in raw.decode('utf-8', errors='replace').splitlines():
                print(f'[{name}] {line}', file=sys.stderr)
        except OSError as error:
            print(f'[{name}] diagnostic unavailable: {type(error).__name__}', file=sys.stderr)
    sys.stderr.flush()

class Runner:
    def __init__(self, root, out, environment=None):
        self.root, self.out = root, out
        self.env = dict(os.environ, CARGO_TERM_COLOR='never', RUST_TEST_THREADS='1', PYTHONDONTWRITEBYTECODE='1')
        self.env.pop('CARGO_TARGET_DIR', None)
        self.env.pop('CARGO_BUILD_TARGET', None)
        self.env.pop('FERROC_TEST_BINARY', None)
        self.env.pop('FERROC_TEST_FIXTURE_ROOT', None)
        if environment:
            self.env.update(environment)

    def command(self, label, argv, seconds):
        folder = self.out / label
        folder.mkdir(parents=True, exist_ok=False)
        argv = [str(a) for a in argv]
        record = {'argv': argv, 'cwd': str(self.root), 'budgetSeconds': seconds,
                  'environmentContract': {'RUST_TEST_THREADS': '1', 'CARGO_TERM_COLOR': 'never'},
                  'startedUnixNs': time.time_ns(), 'timedOut': False, 'exitCode': None}
        save(folder / 'invocation.json', record)
        start = time.monotonic()
        process = None
        try:
            with (folder / 'stdout.log').open('wb') as out, (folder / 'stderr.log').open('wb') as err:
                process = subprocess.Popen(argv, cwd=self.root, env=self.env, stdin=subprocess.DEVNULL,
                                           stdout=out, stderr=err, start_new_session=os.name == 'posix',
                                           creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name == 'nt' else 0)
                record['pid'] = process.pid
                try:
                    process.wait(timeout=seconds)
                except subprocess.TimeoutExpired:
                    record['timedOut'] = True
                    if os.name == 'posix':
                        try:
                            os.killpg(process.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                    else:
                        cleanup = subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'], capture_output=True)
                        (folder / 'cleanup.stdout').write_bytes(cleanup.stdout)
                        (folder / 'cleanup.stderr').write_bytes(cleanup.stderr)
                        record['cleanupExit'] = cleanup.returncode
                    process.wait(timeout=15)
                record['exitCode'] = process.returncode
                (folder / 'exit.txt').write_bytes((str(process.returncode) + '\n').encode())
        except BaseException as error:
            record['error'] = type(error).__name__ + ': ' + str(error)
            raise
        finally:
            if process is not None and process.poll() is None:
                if os.name == 'posix':
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                else:
                    cleanup = subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'], capture_output=True)
                    (folder / 'cleanup.stdout').write_bytes(cleanup.stdout)
                    (folder / 'cleanup.stderr').write_bytes(cleanup.stderr)
                    record['cleanupExit'] = cleanup.returncode
                process.wait(timeout=15)
                record['exitCode'] = process.returncode
                record['cleanupUnverified'] = True
            record['elapsedSeconds'] = time.monotonic() - start
            record['status'] = 'PASS' if record['exitCode'] == 0 and not record['timedOut'] and 'error' not in record else 'FAIL'
            for stream in ['stdout.log', 'stderr.log']:
                if (folder / stream).exists():
                    record[stream + 'Sha256'] = sha256(folder / stream)
            save(folder / 'receipt.json', record)
            if record['status'] != 'PASS':
                failure_diagnostics(folder, record)
        require(record['status'] == 'PASS', label + ' failed; inspect ' + str(folder))
        return folder

    def image(self, label, artifact, cli, seconds):
        path = Path(artifact['path'])
        require(sha256(path) == artifact['sha256'], 'test image changed before execution')
        self.env['FERROC_TEST_BINARY'] = str(cli)
        self.env['FERROC_TEST_FIXTURE_ROOT'] = str(self.root / 'tests/fixtures')
        listed = self.command(label + '/enumerate', [path, '--list', '--format=terse', '--test'], 60)
        ignored = self.command(label + '/ignored', [path, '--list', '--format=terse', '--test', '--ignored'], 60)
        expected = members((listed / 'stdout.log').read_text(encoding='utf-8'))
        ignored_set = members((ignored / 'stdout.log').read_text(encoding='utf-8'))
        require(ignored_set <= expected, 'bad ignored enumeration')
        logfile = self.out / label / 'parent-results.log'
        run = self.command(label + '/run', [path, '--test', '--test-threads=1', '--color=never', '--logfile', logfile], seconds)
        require(logfile.is_file(), 'libtest --logfile unavailable or not created')
        result = parent_results(logfile.read_text(encoding='utf-8'), expected, ignored_set,
                                load_json(run / 'receipt.json')['exitCode'])
        require(sha256(path) == artifact['sha256'], 'test image changed during execution')
        save(self.out / label / 'result.json', dict(result, image=artifact, parentLogSha256=sha256(logfile)))
        return result


def load_json(path):
    return json.loads(Path(path).read_text(encoding='utf-8'))


def plan(root, out, target, release):
    profile = ['--release'] if release else []
    common = ['--locked', '--target', target]
    all_dir, default_dir = out / 'target-all', out / 'target-default'
    return [
        ('fmt', ['cargo', 'fmt', '--all', '--', '--check']),
        ('clippy', ['cargo', 'clippy', *common, '--all-features', '--all-targets', '--target-dir', all_dir, *profile, '--', '-D', 'warnings']),
        ('verifier-tests', [sys.executable, '-B', '-m', 'unittest', 'discover', '-s', 'scripts/tests', '-v']),
        ('metadata', ['cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1', '--all-features']),
        ('all-cli', ['cargo', 'build', *common, '--all-features', '--bin', 'ferroc', '--target-dir', all_dir, *profile, '--message-format=json']),
        ('all-tests', ['cargo', 'test', *common, '--all-features', '--all-targets', '--target-dir', all_dir, *profile, '--no-run', '--message-format=json']),
        ('default-cli', ['cargo', 'build', *common, '--no-default-features', '--bin', 'ferroc', '--target-dir', default_dir, *profile, '--message-format=json']),
        ('default-tests', ['cargo', 'test', *common, '--no-default-features', '--test', 'fleet_feature_gate', '--target-dir', default_dir, *profile, '--no-run', '--message-format=json']),
    ]


def verify(root, out, target, release, build_budget, test_budget):
    before = source_inputs(root)
    save(out / 'inputs-before.json', before)
    runner = Runner(root, out)
    version = runner.command('rustc', ['rustc', '-vV'], 30)
    hosts = [line[6:] for line in (version / 'stdout.log').read_text().splitlines() if line.startswith('host: ')]
    require(hosts == [target], 'native execution target must equal rustc host; cross-build is separate')
    recipes = plan(root, out, target, release)
    built = {}
    results = []
    own = None
    for name, command in recipes:
        stage = runner.command(name, command, build_budget)
        if name == 'metadata':
            own = verification_package(load_json(stage / 'stdout.log'), root)
        if name in ['all-cli', 'all-tests', 'default-cli', 'default-tests']:
            all_features = name.startswith('all-')
            require(own is not None, 'Cargo metadata must precede artifacts')
            features = own['features'] if all_features else []
            artifacts = cargo_artifacts((stage / 'stdout.log').read_text(encoding='utf-8'), root,
                                        out / ('target-all' if all_features else 'target-default'), target,
                                        name.endswith('tests'), release, features)
            built[name] = artifacts
            save(stage / 'artifacts.json', artifacts)
        if name.endswith('tests') and name != 'verifier-tests':
            all_features = name.startswith('all-')
            cli_artifacts = built['all-cli' if all_features else 'default-cli']
            require(len(cli_artifacts) == 1 and cli_artifacts[0]['key'] == 'bin:ferroc', 'unique actual CLI required')
            if all_features:
                expected = {':'.join(t['kind']) + ':' + t['name'] for t in own['targets'] if t['test']}
                require({a['key'] for a in artifacts} == expected, 'Cargo did not build every declared test target')
            else:
                require([a['key'] for a in artifacts] == ['test:fleet_feature_gate'], 'default gate artifact mismatch')
            batch = []
            for i, artifact in enumerate(artifacts):
                result = runner.image(name + '-run/' + str(i).zfill(2), artifact, Path(cli_artifacts[0]['path']), test_budget)
                result['key'] = artifact['key']
                batch.append(result)
            require(sum(x['passed'] for x in batch) > 0, 'all-zero test batch is not verification')
            results.append({'batch': name, 'targets': batch, 'passed': sum(x['passed'] for x in batch),
                            'failed': 0, 'ignored': sum(x['ignored'] for x in batch)})
    runner.env['FERROC_TEST_BINARY'] = built['all-cli'][0]['path']
    runner.command('docs', ['cargo', 'test', '--locked', '--all-features', '--doc', '--target', target,
                            '--target-dir', out / 'target-all', *(['--release'] if release else [])], build_budget)
    after = source_inputs(root)
    save(out / 'inputs-after.json', after)
    require(before == after, 'verification inputs changed during run')
    for artifacts in built.values():
        for artifact in artifacts:
            require(sha256(artifact['path']) == artifact['sha256'], 'Cargo image overwritten by later phase')
    return {'status': 'PASS', 'nativeTarget': target, 'profile': 'release' if release else 'debug',
            'inputs': len(before), 'batches': results, 'artifacts': built,
            'scope': 'Native source verification; explicit Cargo artifact selection and pre/post file hashes. This does not itself prove OS-loaded module identity, GUI interaction, package/ABI gates, tag CI execution or release authorization.'}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--target', required=True)
    parser.add_argument('--release', action='store_true')
    parser.add_argument('--plan', action='store_true', help='print the commands without writing files or running Cargo')
    parser.add_argument('--build-timeout', type=int, default=1200)
    parser.add_argument('--test-timeout', type=int, default=2700)
    args = parser.parse_args(argv)
    root = Path(__file__).resolve().parent.parent
    out = (args.output or root / 'artifacts' / ('verify-' + time.strftime('%Y%m%d-%H%M%S') + '-' + uuid.uuid4().hex[:8])).resolve()
    require(args.target in ['x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu'], 'supported native target required')
    require(1 <= args.build_timeout <= 7200 and 1 <= args.test_timeout <= 7200, 'bounded stage budgets required')
    if args.plan:
        print(json.dumps({'target': args.target, 'output': str(out), 'commands': [{'stage': n, 'argv': list(map(str, c))} for n, c in plan(root, out, args.target, args.release)], 'testExecution': 'each Cargo test image: --list, --ignored --list, serial --logfile; exact parent member reconciliation; separate all/default CLI roots; then docs'}, indent=2))
        return 0
    out.mkdir(parents=True, exist_ok=False)
    result = {'status': 'FAIL', 'output': str(out)}
    try:
        result.update(verify(root, out, args.target, args.release, args.build_timeout, args.test_timeout))
        return 0
    except (Exception, KeyboardInterrupt) as error:
        result['error'] = type(error).__name__ + ': ' + str(error)
        print(result['error'], file=sys.stderr)
        return 1
    finally:
        save(out / 'verification.json', result)
        print('Verification receipt: ' + str(out / 'verification.json'))


if __name__ == '__main__':
    raise SystemExit(main())
