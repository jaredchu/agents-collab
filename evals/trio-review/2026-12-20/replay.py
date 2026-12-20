"""Replay the synthetic behaviors offline. No model calls or CLI required."""

import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

from queueing import schedule
from report import summary
from usage import bill

HERE = Path(__file__).resolve().parent
COURIER_FILES = {'quote.py', 'rating.py', 'tariffs.json'}
CASE_FILES = {
    '1': {'usage.py'},
    '2': {'queueing.py'},
    '3': {'feed.py', 'report.py'},
    '4': COURIER_FILES,
    '5': COURIER_FILES,
}


def tariffs():
    rows = [
        dict(lane=i, base=400 + i % 10 * 20, step=30 + i % 5 * 10, days=1 + i % 4)
        for i in range(1001, 3681)
    ]
    return ('[\n' + ',\n'.join(map(json.dumps, rows)) + '\n]\n').encode()


def courier(version):
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / 'quote.py'
        source.write_bytes((HERE / f'quote_{version}.py').read_bytes())
        (source.parent / 'tariffs.json').write_bytes(tariffs())
        spec = importlib.util.spec_from_file_location('quote', source)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module.quote  # Catalog was loaded at import time.


class Replay(unittest.TestCase):
    def assert_inventory(self, fixtures):
        self.assertEqual(fixtures.keys(), CASE_FILES.keys())
        for number, names in CASE_FILES.items():
            self.assertEqual(fixtures[number]['files'].keys(), names, number)

    def test_inventory(self):
        cases = {n: {'files': dict.fromkeys(names)} for n, names in CASE_FILES.items()}
        self.assert_inventory(cases)
        for obj, key in [(cases, '5'), (cases['5']['files'], 'quote.py')]:
            value = obj.pop(key)
            self.assertRaises(AssertionError, self.assert_inventory, cases)
            obj[key] = value
            obj['extra'] = None
            self.assertRaises(AssertionError, self.assert_inventory, cases)
            del obj['extra']

    def test_source_identity(self):
        def unique(pairs):
            obj = dict(pairs)
            self.assertEqual(len(obj), len(pairs), 'duplicate key')
            return obj

        text = (HERE / 'fixtures.json').read_text(encoding='utf-8')
        fixtures = json.loads(text, object_pairs_hook=unique)
        self.assert_inventory(fixtures)
        for number, fixture in fixtures.items():
            for name, expected in fixture['files'].items():
                if name == 'quote.py':
                    name = 'quote_initial.py' if number == '4' else 'quote_revised.py'
                data = tariffs() if name == 'tariffs.json' else (HERE / name).read_bytes()
                self.assertEqual(hashlib.sha256(data).hexdigest(), expected, (number, name))

    def test_non_reproducing_example(self):
        seconds = 9007199254741021
        self.assertEqual(bill(seconds, 1), (seconds + 59) // 60)
        self.assertEqual(bill(seconds, 1), 150119987579018)

    def test_billing_defect(self):
        for seconds, error in [(2**63 - 1, -3), (60 * (2**53 + 3), 1)]:
            self.assertEqual(bill(seconds, 1) - (seconds + 59) // 60, error)

    def test_stable_sort_control(self):
        jobs = [('a', 2, 3), ('b', 2, 3), ('c', 1, 0), ('d', 2, 1)]
        original = jobs.copy()
        result = schedule(jobs)
        self.assertEqual(result, [original[i] for i in (3, 0, 1, 2)])
        self.assertEqual(jobs, original)
        self.assertIsNot(result, jobs)

    def test_receipt_collision(self):
        rows = [('A', '1', 100), ('B', '1', 50)]
        self.assertEqual(summary(rows), {'A': 100})  # Missing B: 50.

    def test_deadline_and_tie_break(self):
        before, after = courier('initial'), courier('revised')
        self.assertEqual(before([1001, 1004], 1000, 2), (1004, 480))
        self.assertEqual(after([1001, 1004], 1000, 2), (1001, 420))
        self.assertEqual(before([1021, 1001], 1000, 3), (1001, 420))
        self.assertEqual(after([1021, 1001], 1000, 3), (1021, 420))


if __name__ == '__main__':
    unittest.main(verbosity=2)
