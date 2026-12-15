"""Evaluate measured evidence against a versioned gate contract. Not an attestation."""
import argparse
import hashlib
import json
import math
import re
from pathlib import Path


def load(path):
    return json.loads(Path(path).read_text(encoding='utf-8'))


def evaluate(contract, evidence, root, revision):
    if not re.fullmatch(r'[0-9a-f]{40}', revision):
        raise ValueError('expected a full source commit SHA')
    if contract['version'] != 1 or evidence.get('version') != 1:
        raise ValueError('unsupported schema')
    if evidence.get('revision') != revision:
        raise ValueError('evidence revision mismatch')
    if evidence.get('contract_sha256') != hashlib.sha256(json.dumps(contract, sort_keys=True, separators=(',', ':')).encode()).hexdigest():
        raise ValueError('contract hash mismatch')
    root = Path(root).resolve()
    by_id = {}
    for gate in contract['gates']:
        gid = gate['id']
        if gid in by_id or any(d not in by_id for d in gate['depends']):
            raise ValueError('duplicate gate or unordered dependency')
        failures, missing = [], []
        data = evidence.get('gates', {}).get(gid, {})
        metrics = data.get('metrics', {})
        artifacts = data.get('artifacts', [])
        kinds = set()
        for item in artifacts:
            p = root / item['path']
            if not p.resolve().is_relative_to(root) or not p.is_file():
                failures.append('invalid artifact path')
                continue
            if hashlib.sha256(p.read_bytes()).hexdigest() != item.get('sha256'):
                failures.append('artifact hash mismatch')
                continue
            kinds.add(item['kind'])
        for kind in gate['evidence']:
            if kind not in kinds:
                missing.append('artifact:' + kind)
        seen = set()
        for req in gate['requirements']:
            name, op, target = req['metric'], req['op'], req['value']
            if name in seen:
                raise ValueError('duplicate metric')
            seen.add(name)
            if name not in metrics:
                missing.append(name)
                continue
            value = metrics[name]
            if op == 'eq' and type(target) is bool:
                ok = type(value) is bool and value == target
            elif type(value) not in (int, float) or not math.isfinite(value):
                ok = False
            elif op == 'ge':
                ok = value >= target
            elif op == 'le':
                ok = value <= target
            elif op == 'eq':
                ok = value == target
            else:
                raise ValueError('unknown comparison')
            if not ok:
                failures.append(f'{name}: {value!r} {op} {target!r} not met')
        deps = [d for d in gate['depends'] if by_id[d]['status'] != 'CRITERIA_MET']
        status = 'FAIL' if failures else 'BLOCKED' if deps or missing else 'CRITERIA_MET'
        by_id[gid] = {'status': status, 'failed': failures, 'missing': missing, 'dependencies': deps}
    return by_id


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--contract', required=True)
    p.add_argument('--evidence', required=True)
    p.add_argument('--revision', required=True)
    p.add_argument('--root', default='.')
    args = p.parse_args()
    results = evaluate(load(args.contract), load(args.evidence), args.root, args.revision)
    print(json.dumps(results, indent=2))
    return 0 if all(r['status'] == 'CRITERIA_MET' for r in results.values()) else 1


if __name__ == '__main__':
    raise SystemExit(main())
