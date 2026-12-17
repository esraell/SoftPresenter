#!/bin/sh
# Tries an apt repository made by scripts/apt-repo.sh with apt itself, on Linux, as an ordinary
# user: nothing is installed, and the system's own apt setup, lists and caches are left alone
# (apt reads its sources, lists and cache from a new folder under /tmp).
#
#   scripts/apt-repo-test.sh DEB...        builds a repository of the .debs with apt-repo.sh,
#                                          signed with a key made for the test, and tries it
#   scripts/apt-repo-test.sh --repo REPO   tries a repository already built and signed with the
#                                          real key (packaging/linux/softpresenter.gpg)
#
# It serves the repository on 127.0.0.1 and checks that:
#   - apt update takes it, trusting its signature through Signed-By, as the package's source does;
#   - apt offers every package in it at its version, and downloads each with the right hash;
#   - each index is the one dpkg-scanpackages (and apt-ftparchive, where there is one) makes from
#     the same packages;
#   - apt update refuses the repository when its indexes were changed (Packages, Packages.gz and
#     their by-hash copies), when Release was changed (InRelease and Release, their signatures
#     kept), and, for a repository with a key made for the test, under the real key.
# The test's folder is removed when every check passes and kept, with its path said, when one
# fails. The Linux package workflow runs it on each package it builds.
set -eu
export LC_ALL=C
here=$(cd "$(dirname "$0")/.." && pwd)
for tool in apt-get apt-cache dpkg-deb gpg gpgv python3 openssl gzip; do
    command -v "$tool" >/dev/null || { echo "error: needs $tool" >&2; exit 1; }
done
[ $# -ge 1 ] || { sed -n '6,10p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }

work=$(mktemp -d /tmp/apt-repo-test.XXXXXX)
server=""
passed=0
finish() {
    [ -z "$server" ] || kill "$server" 2>/dev/null || true
    if [ "$passed" = 1 ]; then rm -rf "$work"; else echo "the test's folder is kept: $work" >&2; fi
}
trap finish EXIT
fail() {
    echo "FAILED: $*" >&2
    exit 1
}
ok() { echo "ok: $*"; }

if [ "$1" = --repo ]; then
    [ $# = 2 ] || fail "usage: $0 --repo REPO"
    repo=$(cd "$2" && pwd)
    keyring=${SOFTPRESENTER_APT_KEYRING:-$here/packaging/linux/softpresenter.gpg}
    other=""
else
    # A key for this test only, made as the real one was (Ed25519, signing only), with no passphrase.
    mkdir -m 700 "$work/gnupg"
    gpg --homedir "$work/gnupg" --batch --pinentry-mode loopback --passphrase '' \
        --quick-gen-key 'apt-repo-test (a key for one test)' ed25519 sign never 2>/dev/null
    gpg --homedir "$work/gnupg" --batch --export >"$work/test.gpg"
    gpgconf --homedir "$work/gnupg" --kill all 2>/dev/null || true
    keyring=$work/test.gpg
    other=$here/packaging/linux/softpresenter.gpg
    repo=$work/repo
    SOFTPRESENTER_APT_GNUPGHOME=$work/gnupg SOFTPRESENTER_APT_KEYRING=$keyring SOFTPRESENTER_APT_KEYCHAIN_SERVICE='' \
        "$here/scripts/apt-repo.sh" build "$repo" "$@" >"$work/build.log" 2>&1 || { cat "$work/build.log" >&2; fail "apt-repo.sh build"; }
    gpgconf --homedir "$work/gnupg" --kill all 2>/dev/null || true
    ok "built with apt-repo.sh: $(grep -c '^added:' "$work/build.log") package(s), signed with a key made for the test"
fi
dists=$repo/dists/stable
[ -f "$dists/InRelease" ] || fail "$dists/InRelease isn't there"
archs=$(sed -n 's/^Architectures: //p' "$dists/Release")

# The indexes as dpkg-scanpackages and apt-ftparchive make them from the same packages, field by
# field (each orders its fields in its own way, and adds hashes apt-repo.sh leaves out).
same_index() {
    python3 -I - "$1" "$2" <<'PY'
import sys
def entries(path):
    out = {}
    for block in open(path, encoding="utf-8").read().split("\n\n"):
        fields, name = {}, None
        for line in block.splitlines():
            if line[:1] in (" ", "\t") and name:
                fields[name] += "\n" + line
            elif line.strip():
                name, _, value = line.partition(":")
                fields[name.lower()] = value.strip()
                name = name.lower()
        if fields:
            out[(fields["package"], fields["version"], fields["architecture"])] = fields
    return out
ours, theirs = entries(sys.argv[1]), entries(sys.argv[2])
if ours.keys() != theirs.keys():
    sys.exit(f"other packages: {sorted(ours)} against {sorted(theirs)}")
for key, fields in ours.items():
    other = theirs[key]
    for name in fields.keys() | other.keys():
        if name in ("sha1", "sha512"):
            continue
        if fields.get(name) != other.get(name):
            sys.exit(f"{key}: {name}: {fields.get(name)!r} against {other.get(name)!r}")
PY
}
for arch in $archs; do
    index=$dists/main/binary-$arch/Packages
    # A first repository has no packages yet, and so no pool: its indexes are empty.
    if [ ! -d "$repo/pool" ]; then
        [ ! -s "$index" ] || fail "binary-$arch's index names packages, but there is no pool"
        ok "binary-$arch's index is empty, as the repository has no packages"
        continue
    fi
    if command -v dpkg-scanpackages >/dev/null; then
        (cd "$repo" && dpkg-scanpackages -m -a "$arch" pool /dev/null 2>/dev/null) >"$work/scan-$arch"
        same_index "$index" "$work/scan-$arch" || fail "binary-$arch's index isn't dpkg-scanpackages's"
        ok "binary-$arch's index is dpkg-scanpackages's ($(grep -c '^Package:' "$index" || true) package(s))"
    fi
    if command -v apt-ftparchive >/dev/null; then
        (cd "$repo" && apt-ftparchive --arch "$arch" packages pool 2>/dev/null) >"$work/ftp-$arch"
        same_index "$index" "$work/ftp-$arch" || fail "binary-$arch's index isn't apt-ftparchive's"
        ok "binary-$arch's index is apt-ftparchive's"
    fi
done

# The repositories served: as built, and two changed copies (indexes, then Release).
mkdir -p "$work/www" "$work/cache/archives/partial" "$work/download"
ln -s "$repo" "$work/www/good"
for copy in changed-index changed-release; do
    mkdir -p "$work/www/$copy"
    cp -R "$repo/dists" "$work/www/$copy/dists"
    ln -s "$repo/pool" "$work/www/$copy/pool"
done
# One package's hash in each non-empty index changed, as someone pointing apt at another
# package would; Packages.gz and the by-hash copies made from it, under the names Release gives.
changed=0
for arch in $archs; do
    dir=$work/www/changed-index/dists/stable/main/binary-$arch
    [ -s "$dir/Packages" ] || continue
    old=$(openssl dgst -sha256 -r "$dir/Packages" | cut -d' ' -f1)
    oldgz=$(openssl dgst -sha256 -r "$dir/Packages.gz" | cut -d' ' -f1)
    awk '!done && /^SHA256: / { c = substr($2, 1, 1); sub(/^SHA256: ./, "SHA256: " (c == "0" ? "1" : "0")); done = 1 } { print }' \
        "$dir/Packages" >"$dir/Packages.changed"
    mv "$dir/Packages.changed" "$dir/Packages"
    gzip -9n -c "$dir/Packages" >"$dir/Packages.gz"
    cp "$dir/Packages" "$dir/by-hash/SHA256/$old"
    cp "$dir/Packages.gz" "$dir/by-hash/SHA256/$oldgz"
    changed=$((changed + 1))
done
[ "$changed" -gt 0 ] || echo "(no packages: the check with an index changed is left out)"
# Release's date changed, in Release and in InRelease's signed text, the signatures left as they were.
for file in Release InRelease; do
    sed 's/^Date: \(.*\)[0-9] UTC$/Date: \1X UTC/' "$work/www/changed-release/dists/stable/$file" >"$work/changed"
    cmp -s "$work/changed" "$work/www/changed-release/dists/stable/$file" && fail "the date in $file wasn't changed"
    mv "$work/changed" "$work/www/changed-release/dists/stable/$file"
done

python3 -I -u -m http.server --bind 127.0.0.1 --directory "$work/www" 0 >"$work/server.log" 2>&1 &
server=$!
port=""
for _ in $(seq 1 50); do
    port=$(sed -n 's/^Serving HTTP on .* port \([0-9]*\) .*/\1/p' "$work/server.log" | head -1)
    [ -n "$port" ] && break
    sleep 0.1
done
[ -n "$port" ] || fail "the web server didn't start: $(cat "$work/server.log")"

# apt with its sources, lists and cache in the test's folder, reading the system's dpkg status.
apt_() {
    command=$1
    lists=$2
    sources=$3
    shift 3
    mkdir -p "$lists/partial"
    "$command" -q -o Debug::NoLocking=1 -o Acquire::Retries=0 -o Acquire::Languages=none \
        -o Dir::Etc::SourceList=/dev/null -o Dir::Etc::SourceParts="$sources" \
        -o Dir::State::Lists="$lists" -o Dir::Cache="$work/cache" \
        -o Dir::State::extended_states="$work/extended_states" \
        -o APT::Architectures::=amd64 -o APT::Architectures::=arm64 "$@"
}
# A source as the package writes it (scripts/linux-deb-apt.sh), for the path $1 and the key $2.
source_for() {
    mkdir -p "$work/sources-$1"
    cat >"$work/sources-$1/softpresenter.sources" <<SOURCES
Types: deb
URIs: http://127.0.0.1:$port/$1
Suites: stable
Components: main
Architectures: $archs
Signed-By: $2
SOURCES
    echo "$work/sources-$1"
}

# As built: apt update takes it, with nothing to warn about.
sources=$(source_for good "$keyring")
apt_ apt-get "$work/lists-good" "$sources" update >"$work/update-good.log" 2>&1 || { cat "$work/update-good.log" >&2; fail "apt update refused the repository"; }
if grep -E '^(W|E|Err):' "$work/update-good.log"; then fail "apt update warned (above)"; fi
ok "apt update trusts it: $(grep -c '^Get:' "$work/update-good.log") file(s), no warning"
# Every package offered at its version, and downloaded with the right hash.
count=0
[ -d "$repo/pool" ] && debs=$(cd "$repo" && find pool -type f -name '*.deb' | sort) || debs=""
for deb in $debs; do
    package=$(dpkg-deb -f "$repo/$deb" Package)
    version=$(dpkg-deb -f "$repo/$deb" Version)
    arch=$(dpkg-deb -f "$repo/$deb" Architecture)
    apt_ apt-cache "$work/lists-good" "$sources" show "$package:$arch=$version" >/dev/null 2>&1 ||
        fail "apt doesn't offer $package $version for $arch"
    rm -f "$work/download"/*.deb
    (cd "$work/download" && apt_ apt-get "$work/lists-good" "$sources" download "$package:$arch=$version") >"$work/download.log" 2>&1 ||
        { cat "$work/download.log" >&2; fail "apt couldn't download $package $version for $arch"; }
    cmp -s "$work/download"/*.deb "$repo/$deb" || fail "the $package $version apt downloaded isn't the repository's"
    count=$((count + 1))
done
ok "apt offers and downloads all $count package(s), each at its version and hash"
# apt asked for the indexes by their hashes (an empty one, Release says, it doesn't fetch at all).
if [ "$count" -gt 0 ]; then
    grep -q 'GET /good/dists/stable/main/binary-[a-z0-9]*/by-hash/SHA256/' "$work/server.log" || fail "apt didn't ask for the indexes by their hashes"
    ok "apt asked for the indexes by their hashes"
fi

# Refused: changed indexes, a changed Release, and (with the test's key) the real key.
refused() {
    name=$1
    keyfile=$2
    want=$3
    sources=$(source_for "$name" "$keyfile")
    if apt_ apt-get "$work/lists-$name-$4" "$sources" update >"$work/update-$name-$4.log" 2>&1; then
        cat "$work/update-$name-$4.log" >&2
        fail "apt update took the repository with $5"
    fi
    grep -qiE "$want" "$work/update-$name-$4.log" || { cat "$work/update-$name-$4.log" >&2; fail "apt refused the repository with $5, but not for the reason expected ($want)"; }
    if apt_ apt-cache "$work/lists-$name-$4" "$sources" policy 2>/dev/null | grep -q "127.0.0.1:$port/$name"; then
        fail "apt kept the repository with $5"
    fi
    ok "apt update refuses the repository with $5: $(grep -iE -m1 "$want" "$work/update-$name-$4.log" | cut -c1-160)"
}
if [ "$changed" -gt 0 ]; then
    refused changed-index "$keyring" 'hash sum mismatch|unexpected size' index "its indexes changed"
fi
refused changed-release "$keyring" 'signature|NO_PUBKEY|not signed|invalid|bad' release "its Release changed"
if [ -n "$other" ]; then
    refused good "$other" 'NO_PUBKEY|signature|not signed|missing key|invalid' otherkey "another key than the one in Signed-By"
fi
passed=1
echo "every check passed"
