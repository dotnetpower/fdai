#!/usr/bin/env bash
# check-private-content.sh - keep secrets and private names out of this public repository.
#
#   staged           the lines that the staged changes add, and the names of new files
#   message <file>   a commit message
#   text             standard input, used for pull request and issue text
#   push <branch> <range>  the branch name and the messages of the commits that a push publishes
#
# Messages, GitHub text, and branch names are also checked for ids of real accounts and for words that point
# to a customer, a meeting, or one installation. Files are not, because guides may speak about customers in
# general. The rule is in .github/instructions/generic-scope.instructions.md.
#
# Private names, such as customers, are never listed in the repository. Each person keeps them in
# ~/.config/fdai/private-terms.txt (or $FDAI_PRIVATE_TERMS), one per line; # starts a comment. Without
# that file only the secret patterns apply. Ids of cloud accounts are checked by `fdai-xtask check-public-ids`.
# A finding names the kind and the place, never the value. Exit 1 means something was found.
# FDAI_ALLOW_PRIVATE_CONTENT=1 skips the check once, for a value that is proven to be made up.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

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

# Text about the product may say "customer". These phrases point to one customer or occasion instead.
customer='(고객사?|customers?)'
context_kinds=("words about a visit to or a meeting with a customer" "words about the site of one customer" "words about a meeting"
  "one installation described by its version and network")
context_patterns=(
  "($customer(의|'s)?[ -]*(meeting|visit|demo|workshop|call|workbook|회의|미팅|방문|시연|현장|워크북))"
  "((behind|at|from|by|for|on|inside) (a|the|one|our|this) customer('s)? (firewall|site|network|environment|tenant|installation|request|report)([^a-z]|$)|(reported|requested|found|seen|triggered|asked) (by|at|for) (a|the|one|our) customer|고객사?(의)? ?(폐쇄망|방화벽|요청으로|환경에서 (발견|발생|실패)))"
  '(회의용|미팅용|(for|before) the ([a-z0-9]+ ){0,3}(meeting|workshop)([^a-z]|$))'
  '((an?|the|one) (fdai )?v?[0-9]+\.[0-9]+\.[0-9]+ install(ation)?[^.]{0,80}(firewall|udr|user-defined route|private network|closed network)|(private|udr|closed-network)[a-z -]{0,30} install(ation)? of (release |version )?v?[0-9]+\.[0-9]+\.[0-9]+)'
)
# A branch name needs no such words at all, and no date.
branch_pattern='(customer|client|고객|meeting|visit|workshop|회의|미팅|방문)|(^|[^0-9])20[0-9]{2}-?[01][0-9]-?[0-3][0-9]($|[^0-9])'
branch_day='(^|[-/_])(0[1-9]|1[0-2])(0[1-9]|[12][0-9]|3[01])($|[-/_])'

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

unknown_ids() { # prints the ids in standard input that are neither placeholders nor listed as public
  local root id
  root="$(git rev-parse --show-toplevel 2>/dev/null)" || return 0
  # The folders of a session on this computer hold ids too.
  sed -E "s#/(tmp|home)/[^[:space:]\"']*##g" |
    grep -oiE '(^|[^0-9a-z])[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}($|[^0-9a-z])' |
    grep -oiE '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}' | tr 'A-F' 'a-f' | sort -u |
    awk -F- '{
      digits = 0; split("", seen); all = $1 $2 $3 $4 $5
      for (i = 1; i <= 32; i++) if (!seen[substr(all, i, 1)]++) digits++
      same = 1
      for (g = 2; g <= 4; g++) for (i = 2; i <= 4; i++) if (substr($g, i, 1) != substr($g, 1, 1)) same = 0
      if ($0 !~ /^00000000-0000-/ && digits > 6 && !same) print
    }' |
    while IFS= read -r id; do
      grep -qiF -e "$id" "$root/config/public-ids.txt" 2>/dev/null ||
        grep -rqiF -e "$id" "$root/rule-catalog/collected" 2>/dev/null || echo "$id"
    done
}

check_context() { # <place>, the text on standard input
  local text joined i
  text="$(cat)"
  # A sentence may run over several lines.
  joined="$(tr '\n' ' ' <<<"$text")"
  for i in "${!context_patterns[@]}"; do
    grep -qiE -e "${context_patterns[i]}" <<<"$joined" && report "${context_kinds[i]}" "$1"
  done
  [[ -z "$(unknown_ids <<<"$text")" ]] || report "an id that could belong to a real account" "$1"
  return 0
}

check_words() { # <place>, the text on standard input
  local text
  text="$(cat)"
  check "$1" <<<"$text"
  check_context "$1" <<<"$text"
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
  message) check_words "the commit message" < <(grep -v '^#' "${2:?message file}") ;;
  text) check_words "the text for GitHub" ;;
  push)
    check "the branch name" <<<"${2:?branch}"
    # Numbers of issues and pull requests look like a day of the year.
    if grep -qiE -e "$branch_pattern" <<<"$2" || sed -E 's/(issues?|prs?)[-/_]?[0-9]+//g' <<<"$2" | grep -qE -e "$branch_day"; then
      report "a customer, a meeting, or a date" "the branch name"
    fi
    while IFS= read -r commit; do
      check_words "the message of commit ${commit:0:10}" < <(git log -1 --format=%B "$commit")
    done < <(git rev-list --no-merges "${3:?range}" --not --remotes)
    ;;
  *) echo "Usage: $0 staged | message <file> | text | push <branch> <range>" >&2; exit 2 ;;
esac

if [[ $found -ne 0 ]]; then
  echo "This repository is public. Use a made-up value such as example.com or Contoso instead." >&2
  echo "Describe the feature or the fault, never a customer, a meeting, a date, or one installation." >&2
  exit 1
fi
