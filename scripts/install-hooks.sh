#!/usr/bin/env bash
set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
chmod +x "$repo_root/.githooks/pre-push"
git -C "$repo_root" config core.hooksPath .githooks
echo "Installed git hooks from .githooks (core.hooksPath=.githooks)"
