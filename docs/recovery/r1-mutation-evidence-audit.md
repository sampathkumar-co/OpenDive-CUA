# G0/G1 mutation and evidence follow-up

2026-12-17. Cache revision 32c4d37f6108a51cf572482c8880519f988103a1 and process-lifetime revision cf4d497a5830a80481f9af2ec5e811beb899d84d both passed all seven observed workflows. Read-stability revision cae8f67ab40b9a4bed4f5504c48c53b7853e33c6 was still testing at initial inspection.

Linux mkdir verification now anchors the first post-create directory observation to the original pinned parent and rechecks parent and child identities using the existing root-relative kernel resolution policy. Deterministic tests replace child/parent and verify refusal. mkdirat does not atomically return an inode handle; replacement between mkdirat and first pin remains possible with a hostile same-user writer. No claim of atomic mutation or rollback. Isolated nested writes remain forbidden; trusted-root/ancestor assumptions remain explicit.

Windows relative FILE_CREATE now verifies native FILE_CREATED completion disposition; file creation rechecks the original handle after content readback. Existing no-write/delete-share and ACL requirements remain unchanged.

G0 log validation now parses the exact same bytes hashed from one file handle and rejects hardlinked log aliases by link count and object identity. Synthetic regression does not constitute actual runtime evidence. Evidence parser remains an integrity/consistency check, not independently authenticated provenance.

No gate threshold, approval or isolation policy weakened. All new changes require CI. Independent G1 review and archive verification remain pending. Hardware-dependent work reserved for Codex; no physical machine used.
