# shellcheck shell=bash
# split-commands.sh - shared by the Claude Code hooks in scripts/agent. Source it; do not run it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Split the command into one simple command per line, with \037 between words. Quoted text stays
# inside its word and heredoc bodies are dropped, so a commit message that mentions a Git command
# is never read as one. Parentheses are printed alone so that `cd` in a subshell stays there.
split_commands() {
  awk '
    function end_word() {
      if (has) {
        if (skip) skip = 0
        else { line = line (words++ ? "\037" : "") word }
      }
      word = ""; has = 0
    }
    function end_command() { end_word(); skip = 0; if (words) print line; line = ""; words = 0 }
    BEGIN { quote = ""; first = 1; last = 0 }
    first <= last {
      text = $0
      if (strip[first]) sub(/^\t+/, "", text)
      if (text == delimiter[first]) first++
      next
    }
    {
      size = length($0); continued = 0
      for (i = 1; i <= size; i++) {
        c = substr($0, i, 1)
        if (quote == "\047") { if (c == quote) quote = ""; else word = word c; continue }
        if (quote == "\"") {
          if (c == "\\") { i++; word = word substr($0, i, 1) }
          else if (c == quote) quote = ""
          else word = word c
          continue
        }
        if (c == "\\") {
          if (i == size) continued = 1
          else { i++; word = word substr($0, i, 1); has = 1 }
        } else if (c == "\047" || c == "\"") { quote = c; has = 1 }
        else if (c == " " || c == "\t") end_word()
        else if (c == "#" && !has) break
        else if (c == "(" || c == ")") { end_command(); print c }
        else if (c == "&" && substr($0, i + 1, 1) == ">") end_word()
        else if (c == ";" || c == "&" || c == "|" || c == "`") end_command()
        else if (substr($0, i, 3) == "<<<") { end_word(); i += 2; skip = 1 }
        else if (substr($0, i, 2) == "<<") {
          end_word(); i += 2; tabs = 0
          if (substr($0, i, 1) == "-") { tabs = 1; i++ }
          while (substr($0, i, 1) ~ /[ \t]/) i++
          name = ""
          while (i <= size && substr($0, i, 1) !~ /[ \t;&|()<>]/) { name = name substr($0, i, 1); i++ }
          i--
          gsub(/[\047"\\]/, "", name)
          last++; delimiter[last] = name; strip[last] = tabs
        } else if (c == ">" || c == "<") {
          if (word ~ /^[0-9]+$/) { word = ""; has = 0 }
          end_word()
          while (substr($0, i + 1, 1) ~ /[>&|]/) i++
          skip = 1
        } else { word = word c; has = 1 }
      }
      if (quote != "") word = word " "
      else if (!continued) end_command()
    }
    END { end_command() }
  ' <<<"$1"
}
