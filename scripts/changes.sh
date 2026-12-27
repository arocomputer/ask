#!/bin/sh
# Decide which of CI's jobs a change calls for. Reads the changed paths on
# standard input, one per line, and prints one line per job as true or false,
# in the form GITHUB_OUTPUT takes:
#
#   unit   the tests, which also check every Markdown link and the skills
#   e2e    the sandbox and the installed package on the oldest systems
#   build  the release archives and formula
#   wsl    the sandbox under WSL
#
# Settings that no check reads call for none; lint and audit always run. Any
# path this script doesn't know calls for all four, so it is never skipped: add
# a new folder here only once it's clear which checks read it.
set -eu
unit=false e2e=false build=false wsl=false
while IFS= read -r path; do
    case "$path" in
        # test/rules.test.ts reads these wherever they are.
        *.md | docs/* | .opencode/*) unit=true ;;
        scripts/wsl.sh) wsl=true ;;
        test/sandbox/*) unit=true e2e=true wsl=true ;;
        src/sandbox/* | native/*) unit=true e2e=true build=true wsl=true ;;
        test/*) unit=true ;;
        src/*) unit=true e2e=true build=true ;;
        install.sh) e2e=true build=true ;;
        scripts/release/* | LICENSE) build=true ;;
        .github/workflows/ci.yml) unit=true e2e=true build=true wsl=true ;;
        # Read by no job here. Guard lints the other workflows, and lint the hooks.
        .github/* | .githooks/* | .editorconfig) ;;
        *) unit=true e2e=true build=true wsl=true ;;
    esac
done
printf 'unit=%s\ne2e=%s\nbuild=%s\nwsl=%s\n' "$unit" "$e2e" "$build" "$wsl"
