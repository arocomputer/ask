#!/bin/sh
# Decide which of CI's jobs a change calls for. Reads the changed paths on
# standard input, one per line, and prints three lines as true or false, in the
# form GITHUB_OUTPUT takes:
#
#   code     the tests and the installed package (unit, e2e)
#   package  the release archives and formula (build)
#   sandbox  the sandbox under WSL (e2e (wsl))
#
# Prose and repository settings that no check reads call for none. Any path
# this script doesn't know calls for all three, so it is never skipped: add a
# new folder here only once it's clear which checks read it.
set -eu
code=false package=false sandbox=false
while IFS= read -r path; do
    case "$path" in
        scripts/wsl.sh) sandbox=true ;;
        test/sandbox/*) code=true sandbox=true ;;
        src/sandbox/* | native/*) code=true package=true sandbox=true ;;
        src/README.md) ;;
        test/*) code=true ;;
        src/* | install.sh) code=true package=true ;;
        scripts/release/* | LICENSE) package=true ;;
        # Read by no job here. Guard lints the other workflows.
        docs/* | README.md | AGENTS.md | CLAUDE.md | CHANGELOG.md | CONTRIBUTING.md | SECURITY.md | TRADEMARKS.md) ;;
        .github/workflows/ci.yml) code=true package=true sandbox=true ;;
        .github/* | .opencode/* | .githooks/* | .editorconfig) ;;
        *) code=true package=true sandbox=true ;;
    esac
done
printf 'code=%s\npackage=%s\nsandbox=%s\n' "$code" "$package" "$sandbox"