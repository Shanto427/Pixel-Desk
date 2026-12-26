#!/usr/bin/env bash
# Regenerate patches/pixel-desk.patch from a local RustDesk checkout that
# carries the Pixel Desk changes (branch `pixel-desk`, based on the pinned
# upstream commit 8fb3cfc846f36ec0c4d9b42a0208fd3a007eb36c).
#
# Usage: scripts/regenerate-patch.sh [path-to-rustdesk-checkout]
set -euo pipefail

RUSTDESK_DIR="${1:-$HOME/workspace/rustdesk}"
REPO_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PINNED_COMMIT="8fb3cfc846f36ec0c4d9b42a0208fd3a007eb36c"

cd "$RUSTDESK_DIR"
echo "Checkout: $RUSTDESK_DIR"
echo "HEAD:     $(git rev-parse HEAD) (pinned upstream: $PINNED_COMMIT)"
echo "Branch:   $(git branch --show-current)"

# Stage everything except the hbb_common submodule, diff against HEAD
# (binary included so icon/logo changes are captured), then unstage.
git add -A -- . ':!libs/hbb_common'
git diff --cached --binary > "$REPO_DIR/patches/pixel-desk.patch"
git reset -q

echo "Wrote $REPO_DIR/patches/pixel-desk.patch ($(du -h "$REPO_DIR/patches/pixel-desk.patch" | cut -f1))"
echo "Verify before pushing:"
echo "  git clone https://github.com/rustdesk/rustdesk /tmp/verify"
echo "  cd /tmp/verify && git checkout $PINNED_COMMIT"
echo "  git apply --check $REPO_DIR/patches/pixel-desk.patch"
