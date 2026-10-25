#!/usr/bin/env python3
"""Audit the native Rust report against every shipped Rust source file."""
import argparse
import json
from pathlib import Path
import sys


def inventory(root):
    files = []
    for directory in ['src', 'scripts', 'tests']:
        for path in sorted((root / directory).rglob('*')):
            if not path.is_file() or path.suffix not in ['.rs', '.py', '.sh']:
                continue
            verification = directory in ['scripts', 'tests'] or path.name.endswith('tests.rs') or path.name == 'test_support.rs'
            files.append({'path': path.relative_to(root).as_posix(),
                          'language': {'.rs': 'rust', '.py': 'python', '.sh': 'bash'}[path.suffix],
                          'classification': 'verification' if verification else 'production'})
    return files


def audit(root, report, threshold=91):
    files = inventory(root)
    mappings = {}
    for unit in report['data']:
        for item in unit['files']:
            path = Path(item['filename'])
            if path.is_absolute():
                try:
                    path = path.relative_to(root)
                except ValueError:
                    continue
            key = path.as_posix()
            if key in mappings:
                raise ValueError(f'duplicate native file mapping: {key}')
            mappings[key] = item['summary']
    errors = []
    total = covered = regions = covered_regions = functions = covered_functions = 0
    production = [f for f in files if f['classification'] == 'production']
    if not production:
        errors.append('no production sources inventoried')
    for entry in production:
        key = entry['path']
        if key not in mappings:
            errors.append(f'unmapped production source: {key}')
            continue
        summary = mappings[key]
        entry['executable_lines'] = summary['lines']['count']
        if entry['executable_lines'] == 0:
            errors.append(f'zero executable lines require manual declaration-only review: {key}')
        total += summary['lines']['count']
        covered += summary['lines']['covered']
        regions += summary['regions']['count']
        covered_regions += summary['regions']['covered']
        functions += summary['functions']['count']
        covered_functions += summary['functions']['covered']
    percent = covered * 100 / total if total else 0
    if percent < threshold:
        errors.append(f'production Rust line coverage {percent:.4f}% is below {threshold}%')
    native_totals = report['data'][0]['totals']['lines']
    if native_totals['percent'] < threshold:
        errors.append(f'native aggregate is below {threshold}%')
    return {'complete': not any('unmapped' in e or 'no production' in e or 'zero executable' in e for e in errors),
            'files': files}, {'language': 'rust', 'threshold': threshold, 'covered': covered,
                             'total': total, 'percent': percent,
                             'regions': {'covered': covered_regions, 'total': regions},
                             'functions': {'covered': covered_functions, 'total': functions},
                             'errors': errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('report', type=Path)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--threshold', type=float, default=91)
    args = parser.parse_args()
    root = args.root.resolve()
    try:
        manifest, metrics = audit(root, json.loads(args.report.read_text()), args.threshold)
    except (OSError, KeyError, ValueError, TypeError) as error:
        print(f'coverage audit failed: {error}', file=sys.stderr)
        return 1
    out = args.output or root / 'coverage'
    out.mkdir(parents=True, exist_ok=True)
    (out / 'production-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    (out / 'production-metrics.json').write_text(json.dumps(metrics, indent=2) + '\n')
    print(json.dumps(metrics, indent=2))
    return int(bool(metrics['errors']))


if __name__ == '__main__':
    sys.exit(main())
