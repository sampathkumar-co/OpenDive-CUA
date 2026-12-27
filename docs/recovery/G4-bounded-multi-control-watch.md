# Bounded multi-control window observation

Windows builds with visual capture support the desktop action
`desktop_visual_feature_watch`. It requires exact approval and runs one
foreground WGC capture for 250 to 3,000 ms. A desktop-session goals client
can discover it through the `local_visual_feature_watch` ready flag.

Obtain a fresh `frame_sha256_base64` from the existing approved full-window
`desktop_visual_frame` operation. Supply that digest and one to four
distinct, nonoverlapping seed rectangles in window-relative physical pixels:

```json
{"request":"action","action":{"type":"desktop_visual_feature_watch","request":{"watch":{"window":{"handle":123,"pid":456,"class":"OwnedFixture","name":"Preview"},"process_created":12345,"duration_ms":1500,"state_events":true},"initial_sha256_base64":"<frame_sha256_base64>","targets":[{"id":"toolbar-symbol","bounds":{"x":48,"y":24,"width":24,"height":24}},{"id":"preview-text","bounds":{"x":120,"y":24,"width":96,"height":24}}]}}}
```

The first sample must match the full-window digest. Each supplied rectangle
must have sufficient contrast and structure. Later samples compare signed
luminance gradients within a bounded translation and scale search around
each prior location. Weak matches, close alternatives, or overlapping
matches require fresh perception. A lost track stays lost for the burst.
Enabling the scoped event journal makes a received event invalidate all
review bounds at completion. Window or process scope changes end the watch.

The watch returns per-seed review status, timestamps and local bounds where
available, as well as the existing exact pixel-change and separate event
evidence. Enrollment and per-frame feature processing are timed separately.
Each seed ID is client-supplied. The feature match cannot establish the
meaning of an icon or label, uniqueness outside the search neighborhood,
or identity after arbitrary layout changes. No model, input action or
automatic retry is triggered by a watch result.

The previous OCR-gated single-target reflex remains available through its
existing authorization, fresh checks and outcome witness. This feature has
no automatic handoff to that execution path.
