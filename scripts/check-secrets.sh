#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
fail() { echo "Security check stopped: $1. See SECURITY.md." >&2; exit 1; }
command -v gitleaks >/dev/null || fail "install Gitleaks"
scan() {
  gitleaks "$@" --redact=100 --no-banner --log-level=error >/dev/null 2>&1 ||
    fail "possible secret or scanner error"
}
paths() {
  local path name
  while IFS= read -r -d '' path; do
    name=${path##*/}
    case "${name,,}" in
      .env.example) continue ;;
      .env|.env.*|*.env|*.env.*|.envrc|*.jks|*.keystore|*.p12|*.pfx|*.pem|*.key|*.log|*.sqlite*|*.db|*.kdbx|id_rsa*|id_ed25519*|.netrc|.npmrc|local.properties|key.properties|keystore.properties|signing.properties|*.local.json|driveplayer.google.json|google-services.json|google-oauth.json|ayarlar.json|*secret*.json|*credential*.json|*token*.json|*service*account*.json)
        fail "sensitive filename" ;;
    esac
  done
}
privacy() {
  local line
  while IFS= read -r line; do
    case "${line,,}" in
      *@gmail.com|*@hotmail.com|*@outlook.com|*@icloud.com|*@yahoo.com)
        fail "personal email, configure your GitHub noreply address" ;;
    esac
  done
}
history() {
  git log --format=%B "$1" | scan stdin
  git log --format= --name-only -z --no-renames --diff-filter=ACMT -m "$1" | paths
  scan git --log-opts="-m --full-history $1" .
}
case "${1:-all}" in
  staged)
    git var GIT_AUTHOR_IDENT | sed -n 's/.*<\([^>]*\)>.*/\1/p' | privacy
    git var GIT_COMMITTER_IDENT | sed -n 's/.*<\([^>]*\)>.*/\1/p' | privacy
    git diff --cached --no-renames --diff-filter=ACMT --name-only -z | paths
    scan git --staged .
    ;;
  push)
    while read -r ref tip remote old; do
      [[ $tip =~ ^0+$ ]] && continue
      git rev-parse --verify --quiet "$tip^{commit}" >/dev/null || fail "unexpected object"
      git cat-file -p "$tip" | scan stdin
      if [[ $old =~ ^0+$ ]] || ! git cat-file -e "$old^{commit}" 2>/dev/null; then
        history "$tip"
      else
        git log --format='%ae%n%ce' "$old..$tip" | privacy
        history "$old..$tip"
      fi
    done
    ;;
  all) history --all ;;
  *) fail "expected staged, push or all" ;;
esac
