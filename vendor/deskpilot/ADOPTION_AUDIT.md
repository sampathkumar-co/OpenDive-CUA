# Initial adoption hardening

Source-reviewed fixes: stale element resolution now fails closed; post-action read failure and generic UI changes no longer certify task success; uncertain action errors stop escalation; exact text verification; single toggle attempt per strategy and no blind toggle escalation; keyboard focus recheck; mouse bounds refresh and strict window hit; audit argument values omitted; deny-process names normalized.

Regression tests added for observation failure, stale identity, exact text and uppercase .EXE. Existing no-observable-press test updated for strict success semantics.

This is not yet a qualified desktop runtime. Native build/test, physical Windows input, browser automation, visual-only control, application-specific outcome verification, secure scope and cancellation remain unqualified. Explicit opt-in press retry remains risky. No upstream release workflows activated. Do not use for sensitive or irreversible actions until validation.
