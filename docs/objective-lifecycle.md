# Objective lifecycle

Every instruction that needs a plan runs through one coordinator (`src/adaptive/coordinator.rs`), from three entry points:

- `adaptive --operator-objective` for a task, a goal, one route or read-only discovery
- `adaptive --workflow` (also spelled `--operator-workflow`) for an explicit graph or ordered stages
- `opendive WORKSPACE --cloud --intent TEXT`, and a voice transcript from `--voice-cloud`. Voice can only read. Without `--execute` the plan is shown and nothing runs

Each ends with exactly one `objective_result` event.

## Plan

`planning.rs` holds the only planning exchange outside public research: review the disclosure, ask, classify the failure, retry, then escalate only if configured.

| Failure | What happens |
| --- | --- |
| 408, 429, 5xx or a lost connection | Up to two more attempts, waiting at most 10 seconds each, within the objective's call and cost budget |
| 429 for an exhausted quota, or a longer `Retry-After` | Stops |
| An invalid reply, or a plan the runtime refuses | One corrected attempt, with the reason |

A retry always comes before any effect of that plan. Starting a stopped task again reads the current state first, so a field or file that is already right is not changed again. A press is written down before it happens (`journal.rs`), and a rerun warns that pressing again may repeat it.

`workflow.rs` splits an instruction across one to six stages. A condition compares either file existence or one labelled control's text. Its truth comes from the user's wording, so a planner cannot reverse it. The condition is observed again right before every change it governs, and a change that was not rechecked is refused. Condition wording that no check covers stops the task.

`plan_memory.rs` can keep the plan of a fully verified objective when learning is on. It stores the instruction wording with values removed, control labels and step structure. A match replaces the planner's reply only: observation, accounting, review and verification still run. Plans stored before the current accounting (`VERSION`) are deleted when the store is opened.

## Account for every word

`wording.rs` compares each clause of the request with the changes proposed for it. A word is explained if it names a control or value that is handled, or is ordinary wording for that kind of change. There is no list of forbidden verbs: anything unexplained stays open.

- Negation, a protected control, the opposite direction or an unchecked condition is refused.
- A named control that the plan leaves out is a gap.
- Open words go to one `coverage_review` call that can only call them background. If it says they ask for more, or set a limit, the task stops before any change.

An answer is credited when its clause names what was read. Otherwise `read_review.rs` asks for proof, and checks that each quoted excerpt occurs in the observed text.

## Review

| Policy | What is asked |
| --- | --- |
| `objective` | The scopes and destination once. Then only for a press, a change on a public website, or anything unclear. Workbench default |
| `objective_plan` | The scopes once, then each exact plan |
| `workspace_plan`, `browser_plan`, `native_plan` | One plan for one surface |
| `strict` | Every step. Default for a request that names no policy |

No policy skips the checks before and after each action. A grant lasts 300 seconds of work. The 150-second work limit does not count time spent waiting for the operator. A review waits up to 15 minutes, and the whole objective up to an hour.

## Act and verify

Browser stages of one objective share one page session. A control that the page replaces during a review can be reviewed again once, because nothing was dispatched. Pages and windows get time to settle before the final check, so a value the application reverts is not reported as done.

A press counts only if something visible changes. If the user stated a result, that result must appear and must not have been there before. If not, an error message on the page stops the task.

## Public websites

`g3_site_session.py` opens one `https://` site in a fresh, anonymous session. A gate on this computer resolves each name once and refuses private addresses. Pages stay on the approved origin. Other hosts can supply only passive assets such as scripts and images. Password and payment fields are never offered or filled, downloads and sockets are off, and the session is discarded afterwards. Every change on a public site needs its plan reviewed.
