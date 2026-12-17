#!/bin/sh
# SoftPresenter's apt repository: the Linux packages, with the signed indexes apt reads, so that a
# computer that installed the .deb once (scripts/linux-deb-apt.sh) gets every later version with
# the system's own updates. It runs on the Mac that holds the repository's key; the key never goes
# on a build server or GitHub.
#
#   scripts/apt-repo.sh build REPO [DEB...]   adds the .debs (amd64, arm64) to the repository in
#                                             the folder REPO, made if new, then writes its
#                                             indexes, signs them and checks the result
#   scripts/apt-repo.sh check REPO            checks the signatures and every size and hash
#   scripts/apt-repo.sh upload REPO           uploads it to the R2 bucket (needs the bucket, and
#                                             CLOUDFLARE_ACCOUNT_ID), then runs "live"
#   scripts/apt-repo.sh live REPO [ADDRESS]   checks that the repository at ADDRESS (by default
#                                             the one in scripts/linux-deb-apt.sh) is REPO's
#
# REPO is kept from one release to the next: the pool keeps every version, and a version once in
# it is never replaced (a file of the same name with other contents stops the build). Its layout
# is Debian's, so apt needs nothing of its own:
#
#   softpresenter.gpg                         the public key, for setting the source up by hand
#   pool/main/s/softpresenter/<package>_<version>_<arch>.deb
#   dists/stable/InRelease, Release.gpg       Release, signed (InRelease holds it, Release.gpg
#                                             beside it), with the size and SHA-256 of each index
#   dists/stable/main/binary-<arch>/Packages  the index of the packages for amd64 or arm64, also
#                                             as Packages.gz, and under by-hash/SHA256/<its hash>
#
# apt asks for the indexes by their hash ("Acquire-By-Hash: yes"), so a cache that still has
# the last InRelease is never out of step with the indexes: only InRelease and Release change in
# place, everything else is a new file. "upload" sends the new files first and InRelease last.
#
# The indexes are written here, from each .deb's own control file, with the tools a Mac has (its
# tar reads a .deb; on Linux, dpkg-deb does) and openssl for the hashes: the same indexes on both,
# and the same as dpkg-scanpackages and apt-ftparchive make (scripts/apt-repo-test.sh compares
# them). The key: the GnuPG home folder SOFTPRESENTER_APT_GNUPGHOME, or else
# ~/.config/softpresenter/apt-signing, holding the secret half of packaging/linux/softpresenter.gpg
# (SOFTPRESENTER_APT_KEYRING names another public key, for scripts/apt-repo-test.sh's own).
#
# The key has a passphrase, kept in the Mac's login keychain as the password of the item whose
# service is softpresenter-apt-signing and account apt, so each signing asks the key's owner to
# let it be read. It goes from the keychain to gpg through a pipe: never on a command line, in
# the environment or on disk. Another setup names its own: SOFTPRESENTER_APT_KEYCHAIN_SERVICE
# (empty for a key with no passphrase, as scripts/apt-repo-test.sh's) and SOFTPRESENTER_APT_KEYCHAIN
# (a keychain file, instead of the keychains macOS searches).
set -eu
# Shell tracing would write the passphrase into the signing log (and the terminal): refused.
case $- in *x*)
    echo "error: don't run apt-repo.sh with shell tracing (sh -x, set -x): it would print the key's passphrase" >&2
    exit 1
    ;;
esac
umask 022
export LC_ALL=C

here=$(cd "$(dirname "$0")/.." && pwd)
keyring=${SOFTPRESENTER_APT_KEYRING:-$here/packaging/linux/softpresenter.gpg}
gnupghome=${SOFTPRESENTER_APT_GNUPGHOME:-$HOME/.config/softpresenter/apt-signing}
service=${SOFTPRESENTER_APT_KEYCHAIN_SERVICE-softpresenter-apt-signing}
keychain=${SOFTPRESENTER_APT_KEYCHAIN:-}
# The Mac's own keychain tool, by its full path: it hands over the passphrase, so never another
# program of that name found earlier on the PATH.
security=/usr/bin/security
bucket=${SOFTPRESENTER_APT_BUCKET:-softpresenter-apt}
suite=stable
component=main
archs="amd64 arm64"

fail() {
    echo "error: $*" >&2
    exit 1
}
sha256() { openssl dgst -sha256 -r "$1" | cut -d' ' -f1; }
md5() { openssl dgst -md5 -r "$1" | cut -d' ' -f1; }
size() { wc -c <"$1" | tr -d ' '; }
# The value of the field $1 in the control text on standard input (its first line only).
field() { awk -v name="$1" 'BEGIN { name = tolower(name) ":" } tolower(substr($0, 1, length(name))) == name { sub(/^[^:]*:[ \t]*/, ""); print; exit }'; }

# The control file of the .deb $1, as it is in the package.
control_of() {
    if [ "$(uname -s)" = Darwin ]; then
        # The Mac's tar (bsdtar) reads the .deb's ar archive, and the control archive inside it.
        [ "$(tar -xOf "$1" debian-binary 2>/dev/null)" = 2.0 ] || return 1
        member=$(tar -tf "$1" 2>/dev/null | grep -E '^control\.tar(\.(gz|xz|zst))?$' | head -1)
        [ -n "$member" ] || return 1
        tar -xOf "$1" "$member" | tar -xOf - ./control 2>/dev/null
    else
        dpkg-deb --info "$1" control 2>/dev/null
    fi
}

need() {
    for tool in "$@"; do
        command -v "$tool" >/dev/null || fail "needs $tool"
    done
}

# Adds the .deb $2 to the pool of the repository $1 (with $3 "check", only checks it). It takes only SoftPresenter's own packages,
# named softpresenter_<version>_<amd64|arm64>.deb as scripts/linux-deb.sh names them, and the
# package must say the same name, version and architecture as its file name. GitHub turns the "~"
# of a pre-release's version into "." in the names of a release's files (0.9.0~dev.38 is
# downloaded as softpresenter_0.9.0.dev.38_amd64.deb), so that spelling of the version is taken
# too; the pool keeps the package's own.
add() {
    repo=$1
    deb=$2
    [ -f "$deb" ] || fail "$deb isn't there"
    name=$(basename "$deb")
    case "$name" in
    softpresenter_*_amd64.deb | softpresenter_*_arm64.deb) ;;
    *) fail "$deb: the repository takes only softpresenter_<version>_<amd64|arm64>.deb" ;;
    esac
    control=$(control_of "$deb") || fail "$deb isn't a .deb (no control file found in it)"
    package=$(printf '%s\n' "$control" | field Package)
    version=$(printf '%s\n' "$control" | field Version)
    arch=$(printf '%s\n' "$control" | field Architecture)
    [ "$package" = softpresenter ] || fail "$deb: the package in it is \"$package\", not softpresenter"
    printf '%s\n' "$version" | grep -qE '^[0-9][A-Za-z0-9.+~-]*$' || fail "$deb: \"$version\" isn't a version this repository takes"
    case " $archs " in
    *" $arch "*) ;;
    *) fail "$deb is for \"$arch\"; the repository has $archs" ;;
    esac
    named_version=${name#softpresenter_}
    named_version=${named_version%_*.deb}
    named_arch=${name##*_}
    named_arch=${named_arch%.deb}
    [ "$arch" = "$named_arch" ] || fail "$deb: its file name says $named_arch, but the package in it is for $arch"
    [ "$named_version" = "$version" ] || [ "$named_version" = "$(printf '%s' "$version" | tr '~' '.')" ] ||
        fail "$deb: its file name says version $named_version, but the package in it is $version"
    # Its control file becomes one entry of an index: no blank line within it, and none of the
    # fields the index adds.
    if printf '%s\n' "$control" | grep -q '^[[:space:]]*$'; then
        fail "$deb: its control file has a blank line"
    fi
    if printf '%s\n' "$control" | grep -qiE '^(Filename|Size|MD5sum|SHA1|SHA256|SHA512):'; then
        fail "$deb: its control file already has an index's fields"
    fi
    first=$(printf '%s' "$package" | cut -c1)
    dir=$repo/pool/$component/$first/$package
    dest=$dir/${package}_${version}_$arch.deb
    if [ -e "$dest" ]; then
        cmp -s "$deb" "$dest" || fail "$dest is already in the repository with other contents; a version, once out, is never replaced (give it a new version)"
        [ "${3:-}" = check ] || echo "already in the repository: ${dest#"$repo"/}"
        return
    fi
    # "check": only whether it would be taken, so that a build stops before adding any of its .debs.
    [ "${3:-}" != check ] || return 0
    mkdir -p "$dir"
    cp "$deb" "$dest.new"
    chmod 0644 "$dest.new"
    mv "$dest.new" "$dest"
    echo "added: ${dest#"$repo"/} ($version, $arch)"
}

# The index entry of the .deb $1, whose path in the repository is $2: its control file, with
# where it is, its size and its hashes (before Description, as Debian's indexes have them).
entry() {
    control_of "$1" | awk -v f="Filename: $2" -v s="Size: $(size "$1")" -v m="MD5sum: $(md5 "$1")" -v h="SHA256: $(sha256 "$1")" '
        /^[[:space:]]*$/ { next }
        !done && /^Description:/ { print f; print s; print m; print h; done = 1 }
        { print }
        END { if (!done) { print f; print s; print m; print h }; print "" }'
}

# Writes the indexes of the repository $1 and Release, as .new files beside where they go.
index() {
    repo=$1
    dists=$repo/dists/$suite
    mkdir -p "$dists"
    files=""
    for arch in $archs; do
        dir=$dists/$component/binary-$arch
        mkdir -p "$dir/by-hash/SHA256"
        : >"$dir/Packages.new"
        count=0
        if [ -d "$repo/pool" ]; then
            find "$repo/pool" -type f -name "*_$arch.deb" | sort >"$dir/.debs"
            while IFS= read -r deb; do
                rel=${deb#"$repo"/}
                [ "$(control_of "$deb" | field Architecture)" = "$arch" ] || fail "$rel isn't for $arch"
                entry "$deb" "$rel" >>"$dir/Packages.new"
                count=$((count + 1))
            done <"$dir/.debs"
            rm -f "$dir/.debs"
        fi
        gzip -9n -c "$dir/Packages.new" >"$dir/Packages.gz.new"
        for name in Packages Packages.gz; do
            cp "$dir/$name.new" "$dir/by-hash/SHA256/$(sha256 "$dir/$name.new")"
            files="$files $component/binary-$arch/$name"
        done
        echo "index for $arch: $count package(s)"
    done
    {
        echo "Origin: SoftPresenter"
        echo "Label: SoftPresenter"
        echo "Suite: $suite"
        echo "Codename: $suite"
        echo "Date: $(date -u '+%a, %d %b %Y %H:%M:%S UTC')"
        echo "Architectures: $archs"
        echo "Components: $component"
        echo "Description: SoftPresenter, presentation software for churches"
        echo "Acquire-By-Hash: yes"
        echo "MD5Sum:"
        for file in $files; do echo " $(md5 "$dists/$file.new") $(size "$dists/$file.new") $file"; done
        echo "SHA256:"
        for file in $files; do echo " $(sha256 "$dists/$file.new") $(size "$dists/$file.new") $file"; done
    } >"$dists/Release.new"
}

# The fingerprint of the key in the public keyring.
fingerprint() {
    gpg --batch --with-colons --show-keys "$keyring" 2>/dev/null | awk -F: '$1 == "fpr" { print $10; exit }'
}

# The repository's key is at hand: the GnuPG folder is its owner's alone and holds the secret half
# of the public key in $keyring, whose fingerprint it sets in $fpr. Checked before anything is
# written, so a build that can't be signed changes nothing.
signing_key() {
    [ -d "$gnupghome" ] || fail "no key: $gnupghome isn't there (SOFTPRESENTER_APT_GNUPGHOME)"
    [ "$(ls -ld "$gnupghome" | cut -c1-10)" = drwx------ ] || fail "$gnupghome is open to others; it must be yours alone (chmod 700)"
    fpr=$(fingerprint)
    [ -n "$fpr" ] || fail "no key found in $keyring"
    held=0
    gpg --homedir "$gnupghome" --batch --list-secret-keys "$fpr" >/dev/null 2>&1 && held=1
    gpgconf --homedir "$gnupghome" --kill all 2>/dev/null || true
    [ "$held" = 1 ] || fail "$gnupghome doesn't hold the secret key of $keyring ($fpr)"
    # The passphrase's keychain item is there (its name only: reading the password is signing's).
    if [ -n "$service" ]; then
        [ -x "$security" ] ||
            fail "the key's passphrase is in the Mac's keychain (\"$service\"), and this computer has no $security; sign on the Mac"
        # shellcheck disable=SC2086 # $keychain is one path or nothing
        "$security" find-generic-password -s "$service" -a apt $keychain >/dev/null 2>&1 ||
            fail "the keychain has no passphrase for the key (an item with service \"$service\" and account \"apt\"); AGENTS.md, Releases, says how it is added"
    fi
}

# Signs $1 into $2 with the repository's key, in the way the gpg options after them say. The
# passphrase, read from the keychain once per build into $passphrase, reaches gpg through a pipe
# from the shell's own printf: never a command line, the environment or a file.
gpg_sign() {
    from=$1
    to=$2
    shift 2
    if [ -n "$service" ]; then
        printf '%s\n' "$passphrase" | gpg --homedir "$gnupghome" --batch --yes --pinentry-mode loopback --passphrase-fd 0 \
            --local-user "$fpr!" --digest-algo SHA512 --output "$to" "$@" "$from"
    else
        gpg --homedir "$gnupghome" --batch --yes --pinentry-mode error \
            --local-user "$fpr!" --digest-algo SHA512 --output "$to" "$@" "$from" </dev/null
    fi
}

# Signs Release (InRelease and Release.gpg) with the repository's key, then puts the new indexes,
# Release and its signatures in their places.
sign() {
    repo=$1
    dists=$repo/dists/$suite
    signing_key
    passphrase=""
    if [ -n "$service" ]; then
        # macOS asks the key's owner to let security read it (the item trusts no program).
        # shellcheck disable=SC2086 # $keychain is one path or nothing
        passphrase=$("$security" find-generic-password -s "$service" -a apt -w $keychain) ||
            fail "the passphrase couldn't be read from the keychain (\"$service\"): refused, or the keychain is locked"
    fi
    log=$(mktemp "${TMPDIR:-/tmp}/apt-repo.XXXXXX")
    signed=0
    if gpg_sign "$dists/Release.new" "$dists/InRelease.new" --clearsign 2>"$log" &&
        gpg_sign "$dists/Release.new" "$dists/Release.gpg.new" --armor --detach-sign 2>>"$log"; then
        signed=1
    fi
    passphrase=""
    # The agent goes, and with it any passphrase it kept.
    gpgconf --homedir "$gnupghome" --kill all 2>/dev/null || true
    if [ "$signed" != 1 ]; then
        cat "$log" >&2
        rm -f "$log"
        fail "signing failed"
    fi
    rm -f "$log"
    # The indexes first, then Release, Release.gpg and InRelease.
    for arch in $archs; do
        dir=$dists/$component/binary-$arch
        mv "$dir/Packages.new" "$dir/Packages"
        mv "$dir/Packages.gz.new" "$dir/Packages.gz"
    done
    mv "$dists/Release.new" "$dists/Release"
    mv "$dists/Release.gpg.new" "$dists/Release.gpg"
    mv "$dists/InRelease.new" "$dists/InRelease"
    echo "signed with $fpr"
}

# Checks that InRelease and Release.gpg are signed with the repository's key, that InRelease holds
# Release, that every index has the size and hash Release gives (by its by-hash name too), and that
# every package has the size and hash its index gives.
check() {
    repo=$1
    dists=$repo/dists/$suite
    [ -f "$dists/InRelease" ] || fail "$dists/InRelease isn't there"
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/apt-repo.XXXXXX")
    if ! gpgv --homedir "$tmp" --keyring "$keyring" --output "$tmp/InRelease.text" "$dists/InRelease" 2>"$tmp/gpgv.log"; then
        cat "$tmp/gpgv.log" >&2
        fail "InRelease isn't signed with the key in $keyring"
    fi
    if ! gpgv --homedir "$tmp" --keyring "$keyring" "$dists/Release.gpg" "$dists/Release" 2>"$tmp/gpgv.log"; then
        cat "$tmp/gpgv.log" >&2
        fail "Release.gpg isn't Release's signature by the key in $keyring"
    fi
    cmp -s "$tmp/InRelease.text" "$dists/Release" || fail "InRelease doesn't hold Release"
    awk '/^SHA256:/ { on = 1; next } /^[^ ]/ { on = 0 } on { print $1, $2, $3 }' "$dists/Release" >"$tmp/indexes"
    while read -r hash bytes file; do
        [ -f "$dists/$file" ] || fail "$file, named in Release, isn't there"
        [ "$(size "$dists/$file")" = "$bytes" ] || fail "$file isn't the size Release gives"
        [ "$(sha256 "$dists/$file")" = "$hash" ] || fail "$file doesn't have the SHA-256 Release gives"
        cmp -s "$dists/$file" "$dists/$(dirname "$file")/by-hash/SHA256/$hash" || fail "$file has no copy under by-hash"
    done <"$tmp/indexes"
    packages=0
    for arch in $archs; do
        dir=$dists/$component/binary-$arch
        gzip -dc "$dir/Packages.gz" | cmp -s - "$dir/Packages" || fail "binary-$arch's Packages.gz isn't Packages"
        awk '/^Filename:/ { f = $2 } /^Size:/ { s = $2 } /^SHA256:/ { h = $2 } /^$/ { if (f != "") print f, s, h; f = ""; s = ""; h = "" }' \
            "$dir/Packages" >"$tmp/packages"
        while read -r file bytes hash; do
            [ -f "$repo/$file" ] || fail "$file, in binary-$arch's index, isn't there"
            [ "$(size "$repo/$file")" = "$bytes" ] || fail "$file isn't the size its index gives"
            [ "$(sha256 "$repo/$file")" = "$hash" ] || fail "$file doesn't have the SHA-256 its index gives"
            packages=$((packages + 1))
        done <"$tmp/packages"
    done
    rm -rf "$tmp"
    echo "checked $repo: signed with $(fingerprint), $packages package(s), every size and hash right"
}

# The address of the repository: $1, or else the one the package's source names.
address_of() {
    if [ -n "$1" ]; then printf '%s\n' "$1"; else "$here/scripts/linux-deb-apt.sh" --address; fi
}

# A path in the repository as apt asks for it: a version's "~" percent-encoded (%7e), which the
# server must decode.
url_path() { printf '%s' "$1" | sed 's/~/%7e/g'; }

# The files the InRelease of the repository $1 names, that never change once there, with their
# sizes ("<path> <bytes>", one a line): each index by its hash, and each package in the indexes.
named_files() {
    awk -v at="dists/$suite/" '/^SHA256:/ { on = 1; next } /^[^ ]/ { on = 0 }
        on { dir = $3; sub(/\/[^\/]*$/, "", dir); print at dir "/by-hash/SHA256/" $1, $2 }' "$1/dists/$suite/Release"
    for arch in $archs; do
        awk '/^Filename:/ { f = $2 } /^Size:/ { s = $2 } /^$/ { if (f != "") print f, s; f = ""; s = "" }' \
            "$1/dists/$suite/$component/binary-$arch/Packages"
    done
}

# Before the new InRelease goes up: every file it names (the indexes by their hashes, and the
# packages) is in the bucket, at its size. "upload" sends such a file only when $repo/.uploaded
# doesn't list it, and that list is only this folder's memory: a file deleted from the bucket since,
# or a bucket made again, would leave an InRelease naming files apt can't get, and every apt update
# would fail. Each is asked for (HEAD) at the address apt uses, whose cache never keeps a 404. A
# file not there, or at another size, is taken off the list, so that the next upload sends it again.
present() {
    repo=$1
    address=$2
    sent=$repo/.uploaded
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/apt-repo.XXXXXX")
    named_files "$repo" >"$tmp/files"
    missing=0
    while read -r file bytes; do
        headers=$(curl -sSI --max-time 60 "$address/$(url_path "$file")") ||
            { rm -rf "$tmp"; fail "couldn't ask $address for $file; nothing more was sent (run upload again)"; }
        got=$(printf '%s\n' "$headers" | tr -d '\r' |
            awk 'NR == 1 { code = $2 } tolower($1) == "content-length:" { length_ = $2 } END { if (code == 200) print length_ }')
        if [ "$got" != "$bytes" ]; then
            echo "not in the bucket at $bytes bytes (${got:-not there}): $file" >&2
            awk -v f="$file" '$1 != f' "$sent" >"$sent.new"
            mv "$sent.new" "$sent"
            missing=$((missing + 1))
        fi
    done <"$tmp/files"
    rm -rf "$tmp"
    [ "$missing" = 0 ] ||
        fail "$missing file(s) the new InRelease names aren't in the bucket, so the indexes, Release and InRelease weren't sent; they are off $sent now: run upload again to send them"
    echo "in the bucket: every file the new InRelease names"
}

# The repository at the address $2 (by default the package's) is the one in $1: its InRelease is
# the same (waiting up to two minutes for the cache's to expire) and signed with the key, and its
# indexes and packages are there by the names apt asks for, with the right sizes and SHA-256s
# (each package downloaded once for it).
live() {
    repo=$1
    address=$(address_of "${2:-}")
    dists=$repo/dists/$suite
    need curl
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/apt-repo.XXXXXX")
    tries=0
    until curl -fsS -o "$tmp/InRelease" "$address/dists/$suite/InRelease" && cmp -s "$tmp/InRelease" "$dists/InRelease"; do
        tries=$((tries + 1))
        [ "$tries" -lt 24 ] || { rm -rf "$tmp"; fail "$address/dists/$suite/InRelease isn't the one in $repo after two minutes"; }
        sleep 5
    done
    gpgv --homedir "$tmp" --keyring "$keyring" "$tmp/InRelease" 2>/dev/null || { rm -rf "$tmp"; fail "the live InRelease isn't signed with the key"; }
    awk '/^SHA256:/ { on = 1; next } /^[^ ]/ { on = 0 } on { print $1, $3 }' "$dists/Release" >"$tmp/indexes"
    while read -r hash file; do
        curl -fsS -o "$tmp/index" "$address/dists/$suite/$(dirname "$file")/by-hash/SHA256/$hash" ||
            fail "$address doesn't have $file by its hash"
        [ "$(sha256 "$tmp/index")" = "$hash" ] || fail "$address has another $file under its hash"
    done <"$tmp/indexes"
    for arch in $archs; do
        awk '/^Filename:/ { f = $2 } /^Size:/ { s = $2 } /^SHA256:/ { h = $2 } /^$/ { if (f != "") print f, s, h; f = ""; s = ""; h = "" }' \
            "$dists/$component/binary-$arch/Packages"
    done >"$tmp/packages"
    while read -r file bytes hash; do
        curl -fsS -o "$tmp/package" "$address/$(url_path "$file")" || { rm -rf "$tmp"; fail "$address doesn't have $file"; }
        got=$(size "$tmp/package")
        [ "$got" = "$bytes" ] || { rm -rf "$tmp"; fail "$address has $file at $got bytes, not $bytes"; }
        [ "$(sha256 "$tmp/package")" = "$hash" ] || { rm -rf "$tmp"; fail "$address has another $file (its SHA-256 isn't the index's)"; }
        rm -f "$tmp/package"
    done <"$tmp/packages"
    rm -rf "$tmp"
    echo "the repository at $address is the one in $repo"
}

# Uploads the repository $1 to the R2 bucket: the packages and the indexes by their hashes first
# (files that never change, sent once), then checks that the bucket has every one the new
# InRelease names ("present"), then the indexes by name, Release and Release.gpg, and InRelease
# last, so that whoever reads the new InRelease finds everything it names. Then checks it at the
# address $2 (by default the package's; another only to try a stand-in bucket).
upload() {
    repo=$1
    wrangler=${WRANGLER:-wrangler}
    need "$wrangler" curl
    [ -n "${CLOUDFLARE_ACCOUNT_ID:-}" ] || fail "set CLOUDFLARE_ACCOUNT_ID to the Cloudflare account that holds softpresenter.com"
    address=$(address_of "${2:-}")
    check "$repo"
    "$wrangler" r2 bucket info "$bucket" >/dev/null 2>&1 ||
        fail "the R2 bucket \"$bucket\" isn't there, or this account can't see it (AGENTS.md, Releases)"
    sent=$repo/.uploaded
    touch "$sent"
    put() {
        "$wrangler" r2 object put "$bucket/$1" --file "$repo/$1" --content-type "$2" --cache-control "$3" --remote >/dev/null ||
            fail "uploading $1 failed"
        echo "uploaded $1"
    }
    # A file that never changes: sent once, and kept a year in caches.
    put_once() {
        line="$1 $(sha256 "$repo/$1")"
        grep -qxF "$line" "$sent" && return
        put "$1" "$2" "public, max-age=31536000, immutable"
        echo "$line" >>"$sent"
    }
    short="public, max-age=60"
    # A first repository may have no packages yet, and so no pool.
    if [ -d "$repo/pool" ]; then (cd "$repo" && find pool -type f -name '*.deb' | sort) >"$sent.list"; else : >"$sent.list"; fi
    while IFS= read -r file; do put_once "$file" application/vnd.debian.binary-package; done <"$sent.list"
    (cd "$repo" && find dists -type f -path '*/by-hash/SHA256/*' | sort) >"$sent.list"
    while IFS= read -r file; do put_once "$file" application/octet-stream; done <"$sent.list"
    rm -f "$sent.list"
    present "$repo" "$address"
    cp "$keyring" "$repo/softpresenter.gpg"
    put softpresenter.gpg application/pgp-keys "$short"
    for arch in $archs; do
        put "dists/$suite/$component/binary-$arch/Packages" "text/plain; charset=utf-8" "$short"
        put "dists/$suite/$component/binary-$arch/Packages.gz" application/gzip "$short"
    done
    put "dists/$suite/Release" "text/plain; charset=utf-8" "$short"
    put "dists/$suite/Release.gpg" application/pgp-signature "$short"
    put "dists/$suite/InRelease" "text/plain; charset=utf-8" "$short"
    live "$repo" "$address"
}

command=${1:-}
[ $# -ge 2 ] || { sed -n '7,15p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }
repo=$2
need openssl gzip gpgv awk
case "$command" in
build)
    shift 2
    need gpg gpgconf
    [ "$(uname -s)" = Darwin ] || need dpkg-deb
    signing_key
    mkdir -p "$repo"
    for deb in "$@"; do add "$repo" "$deb" check; done
    for deb in "$@"; do add "$repo" "$deb"; done
    cp "$keyring" "$repo/softpresenter.gpg"
    index "$repo"
    sign "$repo"
    check "$repo"
    ;;
check) check "$repo" ;;
upload) upload "$repo" "${3:-}" ;;
live) live "$repo" "${3:-}" ;;
*)
    sed -n '7,15p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
