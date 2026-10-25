#!/usr/bin/env python3
"""Verification-only regressions for the source denominator audit."""
import copy
from pathlib import Path
import tempfile
import unittest

from coverage_manifest import audit


class AuditTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / 'src').mkdir()
        (self.root / 'src/main.rs').write_text('fn main() { println!("runtime"); }\n')
        (self.root / 'src/tests.rs').write_text('#[test] fn test() {}\n')
        summary = {'lines': {'count': 100, 'covered': 91, 'percent': 91},
                   'regions': {'count': 101, 'covered': 90},
                   'functions': {'count': 10, 'covered': 9}}
        self.report = {'data': [{'files': [{'filename': str(self.root / 'src/main.rs'), 'summary': summary}],
                                 'totals': copy.deepcopy(summary)}]}

    def test_full_production_inventory_and_exact_threshold(self):
        manifest, metrics = audit(self.root, self.report)
        self.assertTrue(manifest['complete'])
        self.assertEqual(metrics['percent'], 91)
        self.assertEqual(metrics['errors'], [])
        self.assertEqual(manifest['files'][1]['classification'], 'verification')

    def test_unexecuted_source_cannot_disappear(self):
        (self.root / 'src/unexecuted.rs').write_text('pub fn runtime() {}\n')
        manifest, metrics = audit(self.root, self.report)
        self.assertFalse(manifest['complete'])
        self.assertIn('unmapped production source: src/unexecuted.rs', metrics['errors'])

    def test_aggregate_and_production_have_independent_gates(self):
        self.report['data'][0]['files'][0]['summary']['lines']['covered'] = 90
        _, metrics = audit(self.root, self.report)
        self.assertTrue(any('production Rust' in e for e in metrics['errors']))
        self.report['data'][0]['totals']['lines']['percent'] = 90
        _, metrics = audit(self.root, self.report)
        self.assertTrue(any('native aggregate' in e for e in metrics['errors']))

    def test_zero_line_and_duplicate_mappings_need_review(self):
        self.report['data'][0]['files'][0]['summary']['lines']['count'] = 0
        self.report['data'][0]['files'][0]['summary']['lines']['covered'] = 0
        manifest, metrics = audit(self.root, self.report)
        self.assertFalse(manifest['complete'])
        self.assertTrue(any('zero executable' in e for e in metrics['errors']))
        self.report['data'][0]['files'] *= 2
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            audit(self.root, self.report)


if __name__ == '__main__':
    unittest.main()
