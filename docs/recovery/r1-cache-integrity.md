# Cache integrity and ownership follow-up

2026-12-17. G0/G1 foundation audit; legacy read-only plan cache, not G6 skill qualification.

Findings: single-writer assumption was unenforced; a second process could clean active temporary files or race eviction. Lossy native path conversion could alias different Unix workspace names. Windows enumeration checked reparse bits but not hardlink count before eviction; existing-file probe swallowed errors.

Changes: retain an exclusive native file lock for Memory lifetime, before any recovery or eviction. Fail closed on contention, never unlink the lock file. New lock uses checked regular-file open, no-follow on Linux, checked reparse/hardlink handle on Windows. Linux validates effective ownership and rejects group/world-writable cache directory and entries. Windows still requires a dedicated trusted ACL-protected directory; not an ACL ownership proof. Check candidate entries on handles before counting/eviction and do not swallow existing-path errors.

Cache key v2 uses exact native path bytes (UTF-16 code units on Windows), length-delimited scope and unchanged intent normalization. Old entries remain bounded/evictable but are not recalled under new keys. Cache may cold-start; no unsafe automatic migration. No raw observations or write plans added. Lock is cooperative among updated processes; prior versions, hostile same-user replacement, unsafe ancestors, external filesystem semantics and cache authenticity are outside this guarantee. File locking uses Rust standard library stabilized in 1.89; current hosted toolchain observed 1.100.1. No dependency or frozen gate change. Explicitly assess older compiler support before distribution.

Tests: second opener cannot clean pending file, release permits recovery, non-Unicode scope alias resistance, Linux shared writable directory denied. Existing cache tests and all gate workflows must rerun. Actual cross-process/crash and Windows ACL tests still pending.

Latest predecessor cf4d497: Linux G1, Linux G2 and gate checker passed when inspected; remaining workflow outcomes not yet established. Hardware work reserved for Codex. No hardware accessed.
