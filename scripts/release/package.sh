#!/bin/sh
# Build and verify everything a release publishes, the same way in CI and before publication: the
# npm package, the Homebrew formula and four archives. Each archive holds ask compiled by Bun
# into one file for each system, with licenses and attribution; Linux bundles also hold ask.sandbox, ask.bwrap
# and upstream sources/licenses. Helpers compile statically into native/build, where the
# npm package picks it up too. The version comes from the tag, set in package.json for the
# build and restored after. Only the host's binaries run, to check them; the others are checked
# by file type.
set -eu

fail() { printf 'package: %s\n' "$*" >&2; exit 1; }
[ "$#" -eq 2 ] || fail 'usage: scripts/release/package.sh vX.Y.Z OUTPUT_DIRECTORY'
tag=$1
out=$2
case $tag in *[!v0-9.rc-]* | '') fail 'invalid version' ;; esac
printf '%s\n' "$tag" | LC_ALL=C grep -Eq '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.[1-9][0-9]*)?$' ||
    fail 'expected vX.Y.Z or vX.Y.Z-rc.N without leading zeros'
[ -n "$out" ] || fail 'output directory is empty'
command -v bun >/dev/null 2>&1 || fail 'needs bun on PATH'
zigcc() {
    if command -v zig >/dev/null 2>&1; then zig cc "$@"
    elif python3 -c 'import ziglang' 2>/dev/null; then python3 -m ziglang cc "$@"
    else fail 'needs zig on PATH (or pip install ziglang) to build ask.sandbox'
    fi
}
zigversion() {
    if command -v zig >/dev/null 2>&1; then zig version; else python3 -m ziglang version; fi
}
mkdir -p "$out"
[ -z "$(ls -A "$out")" ] || fail 'output directory must be empty (no stale release assets)'
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/../.."
# Packing for npm rebuilds dist/ from nothing, which would take the archives with it.
case $out/ in "$(pwd)"/dist/*) fail 'output directory must be outside dist/' ;; esac
work=$(mktemp -d "${TMPDIR:-/tmp}/ask-package.XXXXXX")
cp package.json "$work/package.json"
trap 'cp "$work/package.json" package.json; rm -rf "$work"' EXIT
version=${tag#v}
npm pkg set version="$version"

host_os=$(uname -s | tr '[:upper:]' '[:lower:]')
case $(uname -m) in x86_64 | amd64) host_arch=amd64 ;; aarch64 | arm64) host_arch=arm64 ;; *) host_arch=other ;; esac

# bubblewrap takes most of a minute to build, so a build in native/build is kept when its stamp
# says this bubblewrap.sh and this Zig made it; CI restores one from its cache. Anything else is
# rebuilt, and a release starts without one.
mkdir -p native/build
stamp="$(sha256sum scripts/release/bubblewrap.sh | cut -d' ' -f1) $(zigversion)"
if [ "$(cat native/build/ask.bwrap.stamp 2>/dev/null)" != "$stamp" ] ||
    ! { [ -x native/build/ask.bwrap-x64 ] && [ -x native/build/ask.bwrap-arm64 ] && [ -f native/build/ask.sandbox.sources.tar.gz ]; }; then
    rm -f native/build/ask.bwrap.stamp
    sh scripts/release/bubblewrap.sh native/build
    printf '%s\n' "$stamp" > native/build/ask.bwrap.stamp
fi
for cpu in x64 arm64; do
    case $cpu in x64) triple=x86_64-linux-musl ;; arm64) triple=aarch64-linux-musl ;; esac
    zigcc -target "$triple" -static -s -std=c11 -O2 -Wall -Werror -o "native/build/ask.sandbox-$cpu" native/sandbox.c
done

for os in linux darwin; do
    for arch in amd64 arm64; do
        target="ask_${tag}_${os}_${arch}"
        stage="$work/$target"
        unpack="$work/verify-$target"
        archive="$out/$target.tar.gz"
        mkdir -p "$stage" "$unpack"
        case $arch in amd64) cpu=x64 ;; arm64) cpu=arm64 ;; esac
        bun build --compile --minify --target="bun-$os-$cpu" src/cli.ts --outfile "$stage/ask" >/dev/null
        cp LICENSE "$stage/"
        cp node_modules/@arocomputer/ai/LICENSE "$stage/AI-LICENSE"
        cp node_modules/@arocomputer/ai/NOTICE "$stage/AI-NOTICE"
        members="ask LICENSE AI-LICENSE AI-NOTICE"
        if [ "$os" = linux ]; then
            cp "native/build/ask.sandbox-$cpu" "$stage/ask.sandbox"
            cp "native/build/ask.bwrap-$cpu" "$stage/ask.bwrap"
            cp native/build/ask.sandbox.sources.tar.gz "$stage/"
            members="ask ask.sandbox ask.bwrap ask.sandbox.sources.tar.gz LICENSE AI-LICENSE AI-NOTICE"
        fi
        # shellcheck disable=SC2086 # members is a word list on purpose
        tar -C "$stage" -czf "$archive" $members
        # shellcheck disable=SC2086
        printf '%s\n' $members > "$work/expected"
        tar -tzf "$archive" > "$work/members"
        diff -u "$work/expected" "$work/members"
        tar -C "$unpack" -xzf "$archive"
        [ -f "$unpack/ask" ] && [ -x "$unpack/ask" ]
        cmp "$stage/ask" "$unpack/ask"
        cmp LICENSE "$unpack/LICENSE"
        case $os/$arch in
            linux/amd64) kind='ELF 64-bit.*x86-64' ;;
            linux/arm64) kind='ELF 64-bit.*(aarch64|ARM)' ;;
            darwin/amd64) kind='Mach-O 64-bit.*x86_64' ;;
            darwin/arm64) kind='Mach-O 64-bit.*arm64' ;;
        esac
        file "$unpack/ask" | grep -Eq "$kind" || fail "$target is not a $os/$arch binary: $(file -b "$unpack/ask")"
        if [ "$os" = linux ]; then
            file "$unpack/ask.sandbox" | grep -Eq "$kind.*statically linked" || fail "$target's ask.sandbox is not a static $os/$arch binary: $(file -b "$unpack/ask.sandbox")"
            file "$unpack/ask.bwrap" | grep -Eq "$kind.*statically linked" || fail "$target's ask.bwrap is not static $os/$arch"
            tar -tzf "$unpack/ask.sandbox.sources.tar.gz" | grep -q './bubblewrap.LICENSE' || fail 'missing bundled source/license material'
        fi
        if [ "$os/$arch" = "$host_os/$host_arch" ]; then
            got=$("$unpack/ask" --version)
            [ "$got" = "ask version $version" ] || fail "$target says \"$got\", not ask version $version"
            got=$(printf '%s\n' '{"code":"return 42","names":[]}' | "$unpack/ask" __execute)
            [ "$got" = '{"type":"done","output":"42"}' ] || fail "$target could not start its bundled Code Mode evaluator"
            if [ "$os" = linux ]; then "$unpack/ask.sandbox" --abi >/dev/null || fail "$target's ask.sandbox doesn't run"; fi
            if [ "$os" = linux ]; then "$unpack/ask.bwrap" --version | grep -qx 'bubblewrap 0.13.1' || fail 'wrong bundled bubblewrap'; fi
        fi
    done
done
(
    cd "$out"
    # macOS ships shasum; Linux runners ship sha256sum. Both emit the installer's format.
    set -- "ask_${tag}_darwin_amd64.tar.gz" "ask_${tag}_darwin_arm64.tar.gz" \
        "ask_${tag}_linux_amd64.tar.gz" "ask_${tag}_linux_arm64.tar.gz"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum -- "$@" > checksums.txt
        sha256sum --check checksums.txt
    else
        shasum -a 256 -- "$@" > checksums.txt
        shasum -a 256 --check checksums.txt
    fi
)
npm pack --silent --pack-destination "$out" > "$work/packed"
[ "$(cat "$work/packed")" = "arocomputer-ask-$version.tgz" ] && [ -f "$out/arocomputer-ask-$version.tgz" ] ||
    fail "npm packed $(cat "$work/packed"), not arocomputer-ask-$version.tgz"
scripts/release/formula.sh "$tag" "$out/checksums.txt" > "$out/ask.rb"
ruby -c "$out/ask.rb" >/dev/null
