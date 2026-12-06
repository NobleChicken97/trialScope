# CP1 log - setup and measurement

Started: 2026-12-06. Updated as work lands.

## Done and verified

- Rust workspace scaffold (worker): Cargo.toml (workspace, resolver 3), rust-toolchain.toml
  (1.100.1), five crates (engine, indexer, server, eligibility, tools) - cargo check and
  cargo fmt --check verified clean.
- Docs foundation (worker): README.md, LICENSE (MIT), .gitattributes (LF),
  .gitignore, docs/safety.md, docs/adr/001-language-and-components.md - all LF-only.
- Judged collections (partial): BEIR nfcorpus and scifact downloaded to
  data/judged/beir/ (trec-covid deferred - the mirror keeps failing with a
  transient SSL error; Pyserini or another mirror will fetch it at CP2).
- Storage ledger scripts (worker): scripts/disk_report.sh + scripts/disk_check.sh
  verified against the 16GB ledger; the scan now also includes
  C:\Users\arpan\wsl\Ubuntu\ext4.vhdx (extended by the orchestrator and re-verified).
- STORAGE ALERT: current total is 12.61GB of the 16GB cap before the project data
  lands. Virtual disks alone: Docker 9.69GB, WSL Ubuntu 2.73GB, Docker main 0.09GB.
  Only ~3.4GB headroom remains. Reclaiming requires either `docker system prune`
  or compacting the WSL vdisk - both need the user's approval because they may
  destroy other projects' data.
- STORAGE UPDATE (after CP2/CP4 builds): total 15.19GB - the 15GB CI gate now
  fails (hard cap 16GB). The WSL vdisk grew to ~5GB with toolchains, cargo
  artifacts and data. Deleting files inside WSL does not shrink the vhdx, so the
  only real reclaim is Docker prune and/or vdisk compaction, both pending the
  user. Builds are kept lean (debug info stripped, target cleaned between
  checkpoints) until then.
- STORAGE UPDATE 2: peak 17.96GB. The user enabled sparse VHD
  (wsl --manage Ubuntu --set-sparse true) and fstrim was run; only ~30MB was
  reclaimed (most of the vhdx is genuinely allocated). Cargo profiles now emit
  no debug info (Cargo.toml) and target/ is cleaned between waves, so growth is
  bounded. Remaining lever: the 9.6GB Docker vhdx (prune/compact by the user).
- Repo initialised in WSL2 Ubuntu at /root/projects/trialscope (git init pending the
  toolchain install).
- WSL toolchain install approved by the user and running (python3, pip, venv, jq, file,
  build-essential, default JDK, nodejs, npm, curl, unzip, zstd, git).
- AWS reconnaissance (read-only, CLI only):
  - account <ACCOUNT_ID>, CLI user <CLI_USER>, region ap-south-1.
  - existing 10 USD/month budget; no new budget created.
  - free plan: 118.23 USD credits remaining, expiring 2027-01-13.
  - MFA is NOT enabled on the CLI user - user action required.
  - existing S3 buckets belong to another project and are not touched.
  - recorded in docs/budget.md.
- Registry bulk endpoint identified: GET
  https://clinicaltrials.gov/api/v2/studies/download?format=json.zip
  (the v2 API; format parameter must be json.zip).
- DECISION (storage): the full bulk snapshot was stopped at ~690MB because the
  16GB ledger is already 12.6GB+ from virtual disks and the zip would push the
  project over the cap. A bounded 10k-study API sample is fetched instead
  (scripts/fetch_registry_sample.py) for parser development and measurements.
  The full snapshot is blocked until Docker space is pruned or the WSL vdisk is
  compacted (both need the user).
- Project working name recorded: browsPriv (PRD D10, PLAN decision register).

## In flight

- Toolchain install (apt, background).
- Registry snapshot download (background).
- Worker: CI skeleton + Makefile + pre-commit.

## Measured numbers

- WSL workspace: /root/projects/trialscope, ext4 on the WSL2 virtual disk.
- Snapshot download: in progress (size and checksum recorded when finished).
