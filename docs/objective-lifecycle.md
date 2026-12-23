# Objective lifecycle

Every instruction with a goal runs through one coordinator (`src/adaptive/coordinator.rs`), from two entry points:

- `adaptive --operator-objective` for a task, a goal, one route or read-only discovery
- `adaptive --workflow` (also spelled `--operator-workflow`) for an explicit graph or ordered stages

Both end with exactly one `objective_result` event.

## Plan

`planning.rs` holds the only planning exchange outside public research: review the disclosure, ask, classify the failure, allow one reviewed retry, then escalate only if configured. A brief 503 or an invalid reply can be retried. A 429, a long `Retry-After` or an exhausted budget cannot. A retry always comes before any effect of that plan.

`workflow.rs` checks a planner's split of an instruction across scopes. One to six stages may use the same scope more than once. A stage can carry a value from one declared source scope. A condition compares either file existence or one labelled control's exact text. Its truth comes from the user's wording, so a planner cannot reverse it. Any condition wording outside a small list is refused.

`plan_memory.rs` can keep the plan of a fully verified objective when learning is on. It stores the instruction wording with values removed, control labels and step structure. A match replaces the planner's reply only. Validation, observation, review and verification still run. Plans that needed observed text to prove an answer are not kept.

## Review

`strict` asks at every step, and stays the default for any request that does not name a policy. `workspace_plan`, `browser_plan` and `native_plan` review one plan for one surface. `objective_plan` first reviews the whole objective with its exact scopes and planning destination. For 300 seconds that covers local observation, control labels sent to that destination, and reading files the instruction names. It never covers a change: exact changes are listed for review. A copy from a workspace file to a page field is listed by file and field, not by contents. A value read from a file, page or window is shown before it is written to a Windows control.

The 150-second work limit does not count time spent waiting for the operator. Each review still times out after 120 seconds, and the whole objective after 900.

## Act and verify

Browser stages of one objective share one page session. A control that the page replaces during a review can be reviewed again once, because nothing was dispatched.

Each change must bind to one original clause that names its control and states its complete value. `wording.rs` withholds credit when that clause also names another live control or starts a further part with an operation no adapter performs, such as submit or send. It is a deliberately small English word list. It lowers the chance of a false completion and does not replace the operator's review.

An answer is credited when its clause names the control's label. Otherwise `read_review.rs` asks for proof, and checks that each quoted excerpt occurs in the observed text.
