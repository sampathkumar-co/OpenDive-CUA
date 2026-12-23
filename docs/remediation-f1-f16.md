# F1–F16 remediation status

Branch `dev/audit-remediation`, from `76e2f463398ca7cd295df0579b5419c6d6f828fe`. Working notes, updated as findings are reproduced again through the real execution path. "Closed" needs a passing rerun, not only a code change.

| ID | State | Evidence so far |
|---|---|---|
| F1, F9 | Linux paths rerun | all condition and stale-condition cases stop; true conditions run |
| F2 | Linux paths rerun | 5 of 5 opposite or protected changes refused |
| F3, F4 | Linux paths rerun | 10 of 10 incomplete results refused |
| F5 | in progress | operating-system lock written |
| F6 | Linux paths rerun | 429, 5xx, dropped and non-JSON replies recover |
| F7 | in progress | public site session written, not yet run on a real site |
| F8 | pages rerun, Windows open | ordinary markup, frames, buttons, dates |
| F10–F16 | in progress | |
