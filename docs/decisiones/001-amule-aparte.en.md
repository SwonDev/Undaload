# 001. aMule runs as a separate program, not rewritten

[Español](001-amule-aparte.md)

Accepted in December 2026.

**The problem.** We want eD2k and Kad inside Undaload without anyone having to open another program. There's no maintained Rust library that shares, searches and scores the way aMule does.

**What was decided.** Undaload installs, checks, configures, starts, watches and stops `amuled` and `amuleapi`. Everything you see is Undaload's. No aMule window ever opens, and if you already have your own aMule its data isn't touched; Undaload only reads its two ports so they don't clash.

**Why not rewrite it.** It would mean several protocols with years of odd cases, and more risk of security holes and of being blocked by the networks, for the same thing on screen.

**What it costs.** A 60 MB download the first time and about 50 MB of memory when idle. macOS asks separately for network permission for `amuled`, and the app notices and explains it.

If a mature library with a compatible license turns up, we'll look at this again.
