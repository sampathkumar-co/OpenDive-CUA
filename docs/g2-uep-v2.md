# Universal Execution Protocol: G2 V2

Baseline executor 270ffa2628f2de647d36fcb238ba4e38f35e792d. Frozen holdout v1 df91210886f3e9ed2227be73a8bc2f3bb98c1348, run 49612542410: 0/50, 20 window, 15 control discovery, 15 oracle setup failures; no dispatch. This is development evidence, never an unseen holdout again. Preserve gate contract unchanged.

## Primitive contract
- Observation, target proposal, authorization, dispatch and verification are separate stages.
- A discovered path is a hint; it never grants authorization. Mutation still requires exact approved window/process identity, target runtime ID, role, name, AutomationId, current state, fresh resolution and same-element comparison. No ambiguous/fuzzy mutation or replay.
- Bounded sibling pages expose structural metadata and supported action capabilities. No full-tree claim; raw child indices include skipped items. Page limit 16, path depth 24, 512 siblings per parent, parent runtime ID required for non-root pages. Same process throughout and no password subtree traversal.
- Legacy flat observation remains supported. No application-specific execution rules added.
- A page is not atomic or an event-driven cache. Provider churn may invalidate paths; fail closed. Depth/sibling bounds and provider errors are explicit coverage limits. The first stage does not add arbitrary delegated launch, unsupported action patterns, global visual/input fallback, or a universal planner.
- Test with random layouts and adversarial stale targets, then a separately authored new real-app holdout after executor freeze. A synthetic pass cannot substitute for real generalization or G2 qualification.

## Window identity graph
A separately approved, read-only window graph returns visible top-level windows, pinned process creation identities, observed process-parent relations when both endpoints are in scope, and observed native owner-window relations. Unresolved or changing identities are explicit; no graph edge implies delegated activation ownership or mutation permission. It is a bounded point-in-time observation, not a live event-driven desktop graph. Root targeting and hosted scopes still revalidate independently.

## Generic pattern transitions (increment 1)
RangeValue, horizontal/vertical Scroll and ExpandCollapse are discovered by live provider capability rather than application names or control role. Separate state fields avoid conflating text/selection/range values. Typed transitions require an exact path and pinned identity, observed precondition and bounded provider values; a single native call and exact postcondition readback are mandatory. Scroll verifies the other scrollable axis is unchanged. Expansion may return a new exact name only after verification. Remaining patterns (Text, Grid, ItemContainer, VirtualizedItem, legacy accessibility, etc.) are not implemented by this increment. No generic launcher or global input authority added.

## Candidate proposal primitive
`desktop_uia_find_page` uses provider capability as a hard filter, optional exact automation ID and parent label, normalized Unicode token evidence and optional role hint. Results expose evidence and ties; the page is explicitly incomplete relative to the whole tree. No automatic action, no inferred global uniqueness, no benchmark-specific scoring weights. The caller must explore relevant pages, review ambiguity and separately approve the exact target. Pure resolver tests cover order permutations and tie handling; they are not native environments or evidence of generalization.

## Bounded event invalidation
`desktop_uia_watch` subscribes to native WinEvents only for an explicitly approved process and window identity, for 100–1500 ms. It counts structural/state events without reading event payloads, marks unknown scope conservatively, bounds events to 4096, and unhooks on exit. A signal invalidates cached observation; absence of a signal does not establish unchanged state. This is an event transport/invalidation primitive, not a persistent complete UIA subscription, atomic cache, or verification substitute.

## Generic single selection and toggle
The generic transition primitive now advertises binary Toggle and single SelectionItem patterns independently of role, including TreeItem/DataItem providers where supported. A selection container must be a same-process ControlView descendant (or the root), must expose single-selection semantics, and must retain its identity after mutation. Unsupported multi-select, indeterminate state and foreign containers fail. This does not add application-specific behavior or grant permission from a proposed match.

## Bounded read patterns and generic value/invoke
Path-scoped Value and Invoke discovery can use provider capabilities outside the old role list; existing role-specific state fields are not conflated. Oversize values are explicitly omitted, and oversize identity labels produce non-actionable structural nodes rather than truncated action identities. A new read-only typed operation reads TextPattern (up to 2048 UTF-16 units, explicit truncation), Grid dimensions, GridItem coordinates/spans with containing-grid scope, and Table dimensions/orientation. ScrollItem, ItemContainer, VirtualizedItem and LegacyIAccessible are capability metadata only, not implemented mutation routes. No claim of complete document editing, grid-cell dispatch or virtual-item realization. The Notepad development harness now waits on its exact process handle even after failure; it stops activation if cleanup cannot be independently verified. The original failed run remains evidence.

Read operations are tested against independently measured native Edit and ListView state. An omitted value cannot satisfy an empty-string mutation precondition or postcondition. Parent-name omission remains explicit. Read tests are development evidence, not a sealed holdout.
