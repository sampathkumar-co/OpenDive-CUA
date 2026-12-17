# Provider CI startup correction — 2026-12-17

Recovery 26351165b0ab618de65ac3a6f7ac1c3727d4d6fb: all seven existing workflows succeeded. New G2 provider workflow run 49995095877 job 154107728956 stopped before test execution because dtolnay/rust-toolchain@master requires the toolchain input. No provider trial evidence was produced. Pin 1.100.1, matching existing recovery qualification.

Earlier documentation-only revision 6ebe9de4940cfcdfa5a011f51d3c4cadfa1793b2 G3 run 49994491206 job 154105764440 failed at Playwright dependency installation: Microsoft Ubuntu 26.04 package source returned HTTP 403. Remaining six jobs succeeded. Latest G3 passed. Pin the kernel-origin fixture to ubuntu-24.04 to reduce moving-runner exposure; this is a CI environment choice, not evidence that all external outages are eliminated. Do not disable repository signatures or bypass the kernel network test.

Provider harness now records launch/cleanup failures, keeps all 35 seeded rows when a trial fails, and distinguishes verified mutations from expected safety refusals in its summary. Existing fixture goals and production executor unchanged. Test expected denominator 26 mutation cases plus 9 refusals, not 35 successful actions. Independent selector and native state assertions retained. Hosted validation pending. No hardware use, no gate qualification claim.
