# Machine gate. Run before any push (game-off only; in game mode CI runs the gates).
# -Quick: check-only pass for mid-fix loops.
param(
  [switch]$Quick,
  [int]$Jobs = 4
)
$ErrorActionPreference = "Stop"
$extra = @()
if ($Jobs -gt 0) { $extra = @("-j", "$Jobs") }

if ($Quick) {
  cargo check $extra
  if ($LASTEXITCODE -ne 0) { exit 1 }
  "Quick gate green (check only)"
  exit 0
}

cargo fmt --all --check
if ($LASTEXITCODE -ne 0) { exit 1 }
cargo clippy $extra --locked --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit 1 }
cargo test $extra --locked
if ($LASTEXITCODE -ne 0) { exit 1 }
cargo deny check licenses
if ($LASTEXITCODE -ne 0) { exit 1 }
gitleaks detect --source . --redact
if ($LASTEXITCODE -ne 0) { exit 1 }
"Full gate green: fmt, clippy, test, deny licenses, gitleaks"
