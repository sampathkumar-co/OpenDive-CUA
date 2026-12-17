# G1 filesystem observation stability

2026-12-17. Recovery branch only.

Previous lifecycle revision cf4d497a5830a80481f9af2ec5e811beb899d84d: all seven observed CI workflows passed, including Linux G1 and Rust verification with descendant cleanup regression. Cache revision 32c4d37f6108a51cf572482c8880519f988103a1: Linux G1, Windows G1, Linux G2, gate checker passed at last inspection; full outcomes pending.

Finding: Linux workspace read checked the inode and hardlink count before reading, but could return bytes after observed file modification, relinking, or name replacement. Add post-read handle metadata (identity, type, length, mode, link count, mtime and ctime) and re-resolve the name through the pinned root with the existing kernel policy. Reject changed or missing names instead of reporting a successful read. Windows retains pinned ancestor and no-write/no-delete share handles and now explicitly rechecks type/reparse/link count after reading. No weakening of path grammar, kernel isolation, approval, or read size.

Deterministic Linux tests exercise the exact postcondition helper against content length change, added hardlink and replaced name; normal unchanged read remains supported. No adversarial timing or test-specific production paths. This catches observable changes, not all transient races or a proof of atomic snapshots; same-user hostile writers, renamed root semantics, filesystem timestamp resolution and concurrent changes after checks remain outside the guarantee. No bytes released on detected failure. Existing isolated nested mutation restriction retained. Linux mkdir identity under malicious concurrent replacement still open, as are directory snapshot consistency, Windows ACL ownership and independent review.

Hardware reserved for Codex; none accessed. New revision CI required, no threshold change.
