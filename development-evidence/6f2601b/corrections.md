# Five targeted prequalification corrections

Revision `6f2601ba4b70446cfbd47dac59c6ddcac709fa78` from `3d526f939518670421fa7dedce38f8e5b25b7a87`. The implementation branch contains only the requested corrections and the development controls needed to verify them. [Exact-revision Windows and Linux CI](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51063531357)

| Correction | Independent development evidence |
| --- | --- |
| Workspace planning and recovery retry | The baseline stopped on the first malformed reply in both paths. The corrected runtime passed 16 controlled scenarios. Malformed replies recovered in one approved correction. HTTP 503 with a one-second Retry-After delayed the single retry by at least 950 ms in both paths. Repeated malformed output, denied retry, cancellation, long Retry-After, HTTP 429 and depleted call budget produced no additional effect. The recovery fixture used a read-only replacement and checked the actual replacement path independently. |
| Scoped review defaults | Two real Workbench runs independently produced the same file with exact contents. The default requested two approvals and explicit strict confirmation requested seven. The pair used two controlled model calls and 70 simulated tokens per run. Authorization tests still covered scope denial, revocation, destination occupation and unapproved destinations. Existing frames without a confirmation field retain strict mode for qualification compatibility. |
| Filename identity | Paired CLI runs showed that the baseline could read names containing zero-width space and soft hyphen. The candidate refused both while preserving the plain name and an exact Telugu filename containing a script joiner. The witness confirmed every original file remained unchanged. The normal Workbench filename suite also passed 12 cases. |
| Plain CLI consent | A redirected `y` created the fixture directory on the baseline. The same pipe was rejected by default on the candidate and the directory remained absent. Explicitly supervised approval still worked. Workbench retains its session-bound approval transport. |
| Desktop inspection | A live Windows DesktopInspect receipt retained `observation_complete`, with both action effect and window identity verification false. The old receipt also reported `verified`; the corrected receipt omits that field. Windows and Linux adapters use the same observation distinction, and remaining production consumers require observation completeness before using inventory. |

The exact local Windows Rust suite passed 303 tests with 11 ignored. The controlled provider tests used no hosted inference, so the estimated development inference cost was $0. Existing evaluation requirements, score thresholds, historical results and holdouts were left intact.

## Exact CI and package custody

Both development jobs passed for the exact SHA. The first Windows run timed out in the existing browser transfer control, before any page effect was witnessed. The unchanged revision passed on the second Windows attempt. The first run and its raw artifacts are preserved. The portable package passed member-hash and revision checks. The executable matches the portable manifest and the unsigned installer is hashed. [Exact CI, including both attempts](https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51063531357)
