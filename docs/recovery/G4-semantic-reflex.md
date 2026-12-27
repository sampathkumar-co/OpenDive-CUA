# Session-local semantic observation and reflex

Windows desktop sessions with structured goals can enroll several controls
under one approved full-window scope. Control IDs live in the broker
session. Text controls enroll through whole-window OCR bound to a new
capture digest. Icon-only controls may enroll from an approved seed with an
exact UIA target. The broker validates the independently resolved native
hit. A seed without native or text evidence remains a review-only visual
candidate.

A semantic observation runs the existing bounded WGC feature watch. It
does one new full-window capture and compares its digest and geometry with
the last WGC sample before adopting any tracked location. Native-backed
visual candidates need a fresh hit. Changed geometry, lost candidates and
scoped state hints can cause a fresh OCR search. Conflicting positions
are invalidated. Recovery of a previously missing candidate advances its
generation. Session expiry, revocation and unrelated broker operations
discard the observation state. This does not identify arbitrary icons
without trusted metadata.

## Protocol

Example frames for a client that has already obtained the scoped process
identity:

    {"request":"semantic_enroll","goal":{"scope":{"window":{"handle":123,"pid":456,"class":"OwnedWindow","name":"Preview"},"process_created":98765},"controls":[{"id":"open","label":"Open preview"},{"id":"ready","label":"Preview ready","seed":{"x":40,"y":120,"width":240,"height":60}}]}}
    {"request":"semantic_observe","goal":{"duration_ms":700}}
    {"request":"semantic_react","goal":{"duration_ms":1500,"target":"open","trigger":"ready","outcome":"Preview expanded","wake_region":{"x":40,"y":120,"width":240,"height":60}}}
    {"request":"semantic_review","id":"ready","query":"Identify the preview readiness indicator"}

For the reflex, issue the reaction directly while the trigger was last
unobserved. Altering pixels inside the approved wake region lets the watch
end after its already queued samples are consumed. The wake supplies a
timestamp, never an action. The broker needs a digest-bound fresh capture,
a sampled tile change near the newly observed trigger label, and a separate
fresh unique target. It then asks for the exact visual click approval. The
worker rechecks the full frame and the independent outcome witness. A
successful or uncertain dispatch consumes the semantic state. A change
without sufficient evidence makes no input. The current reflex accepts
text-grounded action targets. Icon candidates, inferred coordinates and
native events alone cannot trigger input.

Semantic review is available for tracks that lack a current local
identity. It routes a fresh full-window capture through the configured
local or explicitly approved remote provider. Its response stays
review-only and does not update the enrolled identity. No transmission is
automatic. Existing direct perception and visual tracking entry points
remain available.

## Timing and verification

The protocol separates bounded-watch wall time, new capture wall time,
semantic update wall time, target rechecking, and approval plus dispatch
plus outcome verification. WGC delivery-age samples are labeled
separately. The existing visual action reports native dispatch and
independent visual outcome timing. A reflex request total includes waiting
and consent. It does not represent first-time semantic perception.

Run the Windows library tests for association, wake-region, generation,
stale-frame suppression and no-replay cases. To measure a real event and
input outcome, run this fixture on an attended Windows desktop and keep its
disposable window in front. Its application-side click counter is separate
from the broker's OCR outcome witness.

    set OPENDIVE_PHYSICAL_VALIDATION=1
    .routing-venv\Scripts\python.exe -B research\g4-semantic-reflex\probe.py <windows-binary>

The frozen pulse test remains independent. Desktop Duplication is a
sidecar pixel observer in that test, with no execution authority.

## Shared text recognition

A semantic observation collects the labels that need fresh evidence before
it asks the worker to recognize text. The batch action is separately
approved, limited to four queries in one exact window, and returns only
query results. It captures the window once and shares recognized words
across the queries. Where supported, empty hits may share one enlarged
OCR pass on the same pixels. Ambiguous primary hits stay ambiguous.
Every returned box is tied to the same frame digest and checked against
the broker's observed frame. The action retains individual exact UIA hits
where applicable. The reflex action performs its own fresh target check.
