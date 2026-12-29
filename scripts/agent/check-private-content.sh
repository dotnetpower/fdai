#!/usr/bin/env bash
# check-private-content.sh - keep secrets and private names out of this public repository.
#
#   staged           the lines that the staged changes add, and the names of new files
#   message <file>   a commit message
#   text             standard input, used for pull request and issue text
#
# Private names, such as customers, are never listed in the repository. Each person keeps them in
# ~/.config/fdai/private-terms.txt (or $FDAI_PRIVATE_TERMS), one per line; # starts a comment. Without
# that file only the secret patterns apply. Ids of cloud accounts are checked by `fdai-xtask check-public-ids`.
# A finding names the kind and the place, never the value. Exit 1 means something was found.
# FDAI_ALLOW_PRIVATE_CONTENT=1 skips the check once, for a value that is proven to be made up.
set -uo pipefail

[[ "${FDAI_ALLOW_PRIVATE_CONTENT:-0}" != "1" ]] || exit 0
terms="${FDAI_PRIVATE_TERMS:-$HOME/.config/fdai/private-terms.txt}"

kinds=("private key" "GitHub token" "storage or service key" "signed storage link" "Slack token or webhook" "Entra client secret")
patterns=(
  '(^[[:space:]]*-----BEGIN ([A-Z]+ )?PRIVATE KEY-----[[:space:]]*$|PRIVATE KEY-----(\\n|[[:space:]])*[A-Za-z0-9+/]{40,})'
  '(gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60})'
  '(AccountKey|SharedAccessKey)=[A-Za-z0-9+/]{40,}'
  '[?&]sig=[A-Za-z0-9%]{40,}'
  '(xox[abprs]-[0-9]{8,}-[A-Za-z0-9-]{20,}|hooks\.slack\.com/services/T[A-Z0-9]{8,}/B[A-Z0-9]{8,}/[A-Za-z0-9]{20,})'
  '(^|[^A-Za-z0-9_~.-])[A-Za-z0-9_~.-]{3}8Q~[A-Za-z0-9_~.-]{31,34}($|[^A-Za-z0-9_~.-])'
)

found=0
report() { echo "BLOCKED: $1 in $2" >&2; found=1; }

check() { # <place>, the text on standard input
  local text i number term
  text="$(cat)"
  [[ -n "$text" ]] || return 0
  for i in "${!patterns[@]}"; do
    grep -qE -e "${patterns[i]}" <<<"$text" && report "${kinds[i]}" "$1"
  done
  [[ -f "$terms" ]] || return 0
  number=0
  while IFS= read -r term || [[ -n "$term" ]]; do
    number=$((number + 1))
    term="${term%%#*}"
    term="$(sed 's/^[[:space:]]*//; s/[[:space:]]*$//' <<<"$term")"
    [[ ${#term} -ge 2 ]] || continue
    grep -qiF -e "$term" <<<"$text" && report "a private name (line $number of $terms)" "$1"
  done <"$terms"
  return 0
}

case "${1:-}" in
  staged)
    while IFS= read -r -d '' path; do
      check "$path" < <(
        git diff --cached --no-color --no-ext-diff -U0 -- ":(top,literal)$path" | sed -n '/^@@/,$ { /^+/ s/^+//p; }'
      )
      check "the file name $path" <<<"$path"
    done < <(git diff --cached --name-only --diff-filter=ACMR -z)
    ;;
  message) check "the commit message" < <(grep -v '^#' "${2:?message file}") ;;
  text) check "the text for GitHub" ;;
  *) echo "Usage: $0 staged | message <file> | text" >&2; exit 2 ;;
esac

if [[ $found -ne 0 ]]; then
  echo "This repository is public. Use a made-up value such as example.com or Contoso instead." >&2
  exit 1
fi
