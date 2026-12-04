import importlib.util
import contextlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

PATH = Path(__file__).resolve().parents[1] / 'verify.py'
spec = importlib.util.spec_from_file_location('verify_runner', PATH)
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class ParentLogTests(unittest.TestCase):
    def test_native_parent_log_with_reason_and_crlf(self):
        result = v.parent_results('ok a\r\nignored: documented helper b\r\n', {'a', 'b'}, {'b'}, 0)
        self.assertEqual((result['passed'], result['ignored']), (1, 1))

    def test_missing_or_duplicate_member_rejected(self):
        for text in ['ok a\n', 'ok a\nok a\nignored b\n']:
            with self.subTest(text=text), self.assertRaises(v.VerificationError):
                v.parent_results(text, {'a', 'b'}, {'b'}, 0)

    def test_stdout_child_summary_is_not_a_parent_record(self):
        with self.assertRaises(v.VerificationError):
            v.parent_results('test result: ok. 999 passed; 0 failed;\nok a\n', {'a'}, set(), 0)

    def test_nonzero_exit_and_failed_member_rejected(self):
        for text, code in [('ok a\n', 101), ('failed a\n', 0)]:
            with self.subTest(code=code), self.assertRaises(v.VerificationError):
                v.parent_results(text, {'a'}, set(), code)

    def test_ignored_cannot_masquerade_as_pass(self):
        for text in ['ok a\n', 'ignored: unknown b\n']:
            with self.subTest(text=text), self.assertRaises(v.VerificationError):
                v.parent_results(text, {'a'}, {'a'}, 0)

    def test_empty_is_only_valid_for_an_empty_enumeration(self):
        self.assertTrue(v.parent_results('', set(), set(), 0)['emptyTarget'])
        with self.assertRaises(v.VerificationError):
            v.parent_results('', {'a'}, set(), 0)

    def test_enumeration_rejects_duplicates_noise_and_wrong_total(self):
        self.assertEqual(v.members('a: test\nb: test\n2 tests, 0 benchmarks\n'), {'a', 'b'})
        for text in ['a: test\na: test\n', 'compiler noise\n', 'a: test\n2 tests, 0 benchmarks\n']:
            with self.subTest(text=text), self.assertRaises(v.VerificationError):
                v.members(text)


class ArtifactTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name).resolve()
        self.target = 'x86_64-unknown-linux-gnu'
        self.outputs = self.root / 'build'
        p = self.outputs / self.target / 'debug/deps/example'
        p.parent.mkdir(parents=True)
        p.write_bytes(b'\x7fELFfixture-only-parser-data')
        self.row = {'reason': 'compiler-artifact', 'manifest_path': str(self.root / 'Cargo.toml'),
                    'executable': str(p), 'features': ['default', 'gui', 'fleet-core'],
                    'profile': {'test': True, 'opt_level': '0'},
                    'target': {'kind': ['lib'], 'name': 'ferroc'}}

    def parse(self, rows=None):
        rows = rows or [self.row, {'reason': 'build-finished', 'success': True}]
        return v.cargo_artifacts('\n'.join(map(json.dumps, rows)), self.root, self.outputs, self.target,
                                 True, False, ['default', 'gui', 'fleet-core'])

    def test_all_features_are_bound_to_own_metadata_not_stale_constants(self):
        self.row['features'].append('fleet-quic')
        own = {'manifest_path': str(self.root / 'Cargo.toml'),
               'features': {feature: [] for feature in self.row['features']}}
        foreign = {'manifest_path': str(self.root / 'other/Cargo.toml'),
                   'features': {'unrelated': []}}
        rows = '\n'.join(map(json.dumps, [self.row, {'reason': 'build-finished', 'success': True}]))
        keys = v.verification_package({'packages': [foreign, own]}, self.root)['features']
        args = (rows, self.root, self.outputs, self.target, True, False)
        self.assertEqual(v.cargo_artifacts(*args, keys)[0]['key'], 'lib:ferroc')
        with self.assertRaisesRegex(v.VerificationError, 'Cargo feature mismatch'):
            self.parse()
        with self.assertRaisesRegex(v.VerificationError, 'Cargo feature mismatch'):
            v.cargo_artifacts(*args, [])
        with self.assertRaises(v.VerificationError):
            v.verification_package({'packages': [foreign, own, own]}, self.root)

    def test_exact_artifact_mapping(self):
        self.assertEqual(self.parse()[0]['sha256'], v.sha256(self.row['executable']))

    def test_wrong_feature_profile_or_target_rejected(self):
        for field in ['feature', 'profile', 'target']:
            with self.subTest(field=field):
                original = json.loads(json.dumps(self.row))
                if field == 'feature': self.row['features'] = ['default']
                elif field == 'profile': self.row['profile']['opt_level'] = '3'
                else: self.row['executable'] = str(self.root / 'outside')
                with self.assertRaises(v.VerificationError): self.parse()
                self.row = original

    def test_empty_duplicate_or_unsuccessful_build_rejected(self):
        for rows in [[{'reason': 'build-finished', 'success': True}],
                     [self.row, self.row, {'reason': 'build-finished', 'success': True}],
                     [self.row, {'reason': 'build-finished', 'success': False}], [self.row]]:
            with self.subTest(rows=len(rows)), self.assertRaises(v.VerificationError): self.parse(rows)

    def test_elf_cannot_be_labelled_pe(self):
        self.target = 'x86_64-pc-windows-msvc'
        p = self.outputs / self.target / 'debug/deps/test.exe'
        p.parent.mkdir(parents=True)
        p.write_bytes(b'\x7fELFwrong-platform')
        self.row['executable'] = str(p)
        with self.assertRaises(v.VerificationError): self.parse()


class ExecutionTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name).resolve()
        self.runner = v.Runner(self.root, self.root / 'out')

    def test_exit_and_both_raw_streams_preserved(self):
        folder = self.runner.command('ok', [sys.executable, '-c', 'import sys;print("out");print("err",file=sys.stderr)'], 10)
        self.assertEqual((folder / 'exit.txt').read_bytes(), b'0\n')
        self.assertEqual((folder / 'stdout.log').read_text().strip(), 'out')
        self.assertEqual((folder / 'stderr.log').read_text().strip(), 'err')

    def test_nonzero_cannot_leave_a_pass(self):
        with self.assertRaises(v.VerificationError):
            self.runner.command('bad', [sys.executable, '-c', 'raise SystemExit(7)'], 10)
        receipt = v.load_json(self.root / 'out/bad/receipt.json')
        self.assertEqual((receipt['status'], receipt['exitCode']), ('FAIL', 7))

    def test_failed_child_diagnostics_reach_outer_log_without_changing_raw_bytes(self):
        capture = io.StringIO()
        command = [sys.executable, '-c',
                   'import sys; print("actual failing member"); '
                   'print("::error::child text", file=sys.stderr); raise SystemExit(7)']
        with contextlib.redirect_stderr(capture), self.assertRaises(v.VerificationError):
            self.runner.command('failed-child', command, 10)
        folder = self.root / 'out/failed-child'
        self.assertIn('[stdout.log] actual failing member', capture.getvalue())
        self.assertIn('[stderr.log] ::error::child text', capture.getvalue())
        self.assertNotIn('\n::error::', capture.getvalue())
        self.assertEqual(v.load_json(folder / 'receipt.json')['exitCode'], 7)
        self.assertEqual((folder / 'stderr.log').read_text().strip(), '::error::child text')

    def test_diagnostic_tail_is_bounded_and_missing_stream_cannot_mask_failure(self):
        folder = self.root / 'tail'
        folder.mkdir()
        original = b'HEAD' + b'x' * (128 * 1024) + b'\nTAIL\n'
        (folder / 'stdout.log').write_bytes(original)
        capture = io.StringIO()
        with contextlib.redirect_stderr(capture):
            v.failure_diagnostics(folder, {'exitCode': 101, 'timedOut': False})
        self.assertNotIn('HEAD', capture.getvalue())
        self.assertIn('last 65536 of', capture.getvalue())
        self.assertIn('[stdout.log] TAIL', capture.getvalue())
        self.assertIn('diagnostic unavailable: FileNotFoundError', capture.getvalue())
        self.assertEqual((folder / 'stdout.log').read_bytes(), original)

    def test_existing_round_is_never_overwritten(self):
        command = [sys.executable, '-c', 'pass']
        folder = self.runner.command('same', command, 10)
        before = (folder / 'receipt.json').read_bytes()
        with self.assertRaises(FileExistsError): self.runner.command('same', command, 10)
        self.assertEqual(before, (folder / 'receipt.json').read_bytes())

    def test_timeout_is_failure_with_original_exit(self):
        with self.assertRaises(v.VerificationError):
            self.runner.command('timeout', [sys.executable, '-c', 'import time;time.sleep(60)'], 0.1)
        receipt = v.load_json(self.root / 'out/timeout/receipt.json')
        self.assertTrue(receipt['timedOut'])
        self.assertEqual(receipt['status'], 'FAIL')
        self.assertIsNotNone(receipt['exitCode'])

    def test_plan_separates_features_target_and_cli_outputs(self):
        entries = dict(v.plan(self.root, self.root / 'run', 'x86_64-pc-windows-msvc', True))
        self.assertIn('--all-features', entries['all-tests'])
        self.assertIn('--all-targets', entries['all-tests'])
        self.assertIn('--no-default-features', entries['default-tests'])
        self.assertIn('--release', entries['all-tests'])
        self.assertIn('x86_64-pc-windows-msvc', entries['all-tests'])
        a = entries['all-cli'][entries['all-cli'].index('--target-dir') + 1]
        b = entries['default-cli'][entries['default-cli'].index('--target-dir') + 1]
        self.assertNotEqual(a, b)


class WiringTests(unittest.TestCase):
    def test_local_wrapper_and_ci_use_shared_entry(self):
        root = PATH.parents[1]
        workflow = (root / '.github/workflows/ci.yml').read_text()
        wrapper = (root / 'scripts/verify.ps1').read_text()
        self.assertEqual(workflow.count('scripts/verify.py --target'), 2)
        for target in ['x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu']:
            self.assertIn('scripts/verify.py --target ' + target, workflow)
        self.assertIn("Join-Path $PSScriptRoot 'verify.py'", wrapper)
        self.assertNotIn('cargo test', wrapper)

    def test_ci_always_preserves_receipts_without_publishing_diagnostics(self):
        workflow = (PATH.parents[1] / '.github/workflows/ci.yml').read_text()
        for platform in ['windows', 'linux']:
            block = workflow.split(f'      - name: Preserve {platform.title()} verification receipts\n', 1)[1].split('      - name:', 1)[0]
            self.assertIn('if: ${{ always() }}', block)
            self.assertIn('name: verification-' + platform, block)
            self.assertIn('!artifacts/verify-ci-' + platform + '/target-all/**', block)
            self.assertIn('!artifacts/verify-ci-' + platform + '/target-default/**', block)
            self.assertIn('if-no-files-found: error', block)
        self.assertIn('pattern: ferroc-*', workflow)

    def test_tag_only_and_existing_package_gates_remain(self):
        workflow = (PATH.parents[1] / '.github/workflows/ci.yml').read_text()
        self.assertIn("tags: ['**']", workflow)
        self.assertNotIn('workflow_dispatch:', workflow)
        self.assertNotIn('pull_request:', workflow)
        self.assertNotIn('schedule:', workflow)
        for gate in ['verify-linux-compat.py', 'verify-windows-resources.ps1', '--verify-tag', '--no-default-features']:
            self.assertIn(gate, workflow)


if __name__ == '__main__':
    unittest.main()
