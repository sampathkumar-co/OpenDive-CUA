"""Run the portable supervised G6 and G7 harnesses, which no other development job covers."""
import argparse
from pathlib import Path
import subprocess
import sys

HARNESSES = {
    "integrated-workflow": ("g7/integrated_workflow.py",),
    "workflow-graph": ("g7/workflow_graph.py",),
    "checkpoint": ("g7/workflow_checkpoint.py",),
    "checkpoint-typed": ("g7/workflow_checkpoint.py", "--typed-input"),
    "observed-browser-denial": ("g7/observed_browser_denial.py",),
    "route-denial": ("g7/route_denial.py",),
    "file-to-browser": ("g7/local_transfer.py",),
    "browser-recovery": ("g7/browser_recovery.py",),
    "workspace-recovery": ("g7/recovery.py",),
    "recovery-denial": ("g7/model_recovery_denial.py",),
    "source-freshness": ("product_source_freshness.py",),
    "skill-discovery": ("g6/discovery.py",),
    "local-first": ("g6/local_first.py",),
    "local-sequence": ("g6/local_sequence.py",),
    "skill-model-denial": ("g6/model_denial.py",),
    "browser-skill": ("g6/browser_mutation.py",),
    "browser-skill-transfer": ("g6/browser_transfer.py",),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    args.evidence.mkdir(parents=True)
    failed = []
    for name, (script, *options) in HARNESSES.items():
        result = subprocess.run([sys.executable, str(Path(__file__).parent / script), str(args.binary.resolve(strict=True)),
                                 str(args.evidence.resolve() / name), *options], capture_output=True, text=True, timeout=300)
        (args.evidence / f"{name}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
        print(f"{name}: {'passed' if result.returncode == 0 else 'FAILED'}", flush=True)
        if result.returncode:
            failed.append(name)
            print((result.stdout + result.stderr)[-1500:], flush=True)
    if failed:
        raise SystemExit(f"{len(failed)} of {len(HARNESSES)} failed: {', '.join(failed)}")
    print(f"{len(HARNESSES)} of {len(HARNESSES)} passed")


if __name__ == "__main__":
    main()
