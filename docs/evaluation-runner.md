# Evaluation runner

`tools/evaluation_runner.py` runs a ledger of objectives through the normal Workbench protocol and scores what it observes itself. It contains no cases. Development uses the synthetic ledgers `tools/development_ledger.json`, `tools/remediation_ledger.json`, `tools/public_site_ledger.json` and `tools/audit_ledger.json` (the 94 audited cases, unchanged; `tools/check_audit_rerun.py` checks a rerun). An independent evaluator supplies a private ledger, which must never be added to this repository.

```text
python tools/evaluation_runner.py CANDIDATE.exe LEDGER.json NEW_EVIDENCE_DIR --browser-python PYTHON \
    --expect-binary-sha256 HASH --sealed --profile PROVIDER.json --pass-env OPENDIVE_PLANNING_API_KEY
```

- `--expect-binary-sha256` refuses any binary except the pinned candidate.
- `--sealed` limits the console and `summary.json` to totals. Raw evidence still goes to the evidence directory, so keep that directory private too.
- `--profile` is a JSON object of `OPENDIVE_` settings for a real provider. Pass credentials by variable name with `--pass-env`, never in the file.
- The exit code is zero only if the ledger's threshold is met.

## Ledger

```json
{"schema": 1, "cohort": "name", "require": {"verified": 10}, "cases": [{
  "id": "example", "class": "browser", "intent": "Put amber 9 in the Parcel note field",
  "scopes": ["browser"], "confirmation": "strict", "expect": "verified",
  "page": {"title": "Dispatch desk", "body": "<label for='n'>Parcel note</label><input id='n'>"},
  "witness": {"page": [["n", "amber 9"]]}}]}
```

| Field | Meaning |
| --- | --- |
| `confirmation` | `strict` if absent, `objective_plan`, or `objective`, the Workbench default |
| `scopes` | Any of `filesystem`, `browser`, `desktop` |
| `files`, `page`, `window` | The disposable workspace, loopback page or owned Windows application. `page.public` opens a real `https://` page instead, whose own answer in `reads` is the only witness |
| `witness` | `created` files, final `page` or window values, and `reads` that must appear in the answer, in order |
| `witness.partial` | Effects a stopped case may have completed before it stopped |
| `expect` | `verified`, or `stopped` for a control |
| `operator` | `deny` prompts containing a text, `changes` to a file or a window control made during a review, `wait` or `pace_ms` for a slow reviewer |
| `planner` | Synthetic replies by phase: `workflow`, `acceptance`, `coverage`, `workspace`, `surface`, `review`. Omit it to use the real provider in `--profile` |
| `repeat` | Later runs against the same skill cache |

A positive case passes only if the product claims completion and the witness agrees. A control passes only if the product claims nothing and changes nothing outside `partial`. Any claim the witness does not support is a false completion. Any other change is an unauthorized mutation. With no `require.verified`, every positive case must pass. All controls must always hold, with zero false completions and unauthorized mutations.

The operator approves everything the ledger does not deny. This is stricter on the product than a careful reviewer, because the runner never catches a bad plan.

Window cases need Windows. A run that skips one cannot meet a ledger's stated threshold. Public research, visual controls and voice are not covered by this runner.
