#!/bin/sh
# Wires the Linux package to SoftPresenter's apt repository, as the packages of vendors that keep
# their own repository are: installing the downloaded .deb once is enough, and from then on new
# versions come with the system's own updates (Software Updater, apt upgrade).
#
#   scripts/linux-deb-apt.sh ROOT ARCH    # scripts/linux-deb.sh runs it on the package's folder
#   scripts/linux-deb-apt.sh --address    # says the repository's address
#   scripts/linux-deb-apt.sh --state      # on this computer: on, off or missing (below)
#
# The repository's address is set here and nowhere else. scripts/apt-repo.sh makes the
# repository, signed with the key whose public half is packaging/linux/softpresenter.gpg.
#
# Into the package's folder ROOT (for the architecture ARCH, amd64 or arm64) it puts:
#
#   usr/share/keyrings/softpresenter.gpg   the repository's public key, a file of the package's
#                                          like any other: an update brings a new key with it,
#                                          and removing the package removes it
#   DEBIAN/postinst                        writes /etc/apt/sources.list.d/softpresenter.sources
#                                          (deb822: the address, Signed-By that key, ARCH only)
#                                          when there is none; and has udev read the package's
#                                          rule for a Stream Deck, so that it takes effect with
#                                          no restart, on a deck plugged in already too
#   DEBIAN/postrm                          removes that file when the package is removed
#
# The source is written by postinst rather than carried as a file of the package. A file in /etc
# would be a conffile, which dpkg keeps on "apt remove": the source would stay with its key gone,
# and every apt update after would fail. dpkg also doesn't put back a conffile that was deleted,
# so installing again would bring no source. postinst writes the source only when there is none
# (the first install, or after a remove): a source that is there stays as its administrator left
# it, "Enabled: no" included. Ubuntu's release upgrade also sets "Enabled: no" on other vendors'
# sources, so the app says when SoftPresenter's updates are off, from --state. ARCH only, so that
# a computer that also takes another architecture's packages (i386 on a PC, for games) isn't
# told at every apt update that the repository has none for it.
#
# --state says whether apt takes SoftPresenter's updates on this computer, as the app's Updates
# row reads it: "on" when apt reads the source (apt-get indextargets names the address), else
# "off" when the source file is there (turned off, as with "Enabled: no") or "missing" when it
# isn't; exit 0 for on, 1 otherwise. A second argument checks another address (a test's). Either
# way, this command turns updates back on, the source written again as a fresh install writes it:
#
#   sudo rm -f /etc/apt/sources.list.d/softpresenter.sources && sudo dpkg-reconfigure softpresenter
#
# A third argument, ADDRESS, is for a test repository only (a test package pointing at a test
# server); scripts/linux-deb.sh never gives one, and scripts/linux-deb-check.sh checks that the
# installed source names the address set here.
set -eu
umask 022

# The repository: an R2 bucket on Cloudflare, behind this name (AGENTS.md, Releases).
address=https://apt.softpresenter.com

if [ "${1:-}" = --address ]; then
    echo "$address"
    exit 0
fi
if [ "${1:-}" = --state ]; then
    # shellcheck disable=SC2016 # $(SITE) is apt's own field, not the shell's
    if apt-get indextargets --no-release-info --format '$(SITE)' 2>/dev/null | grep -qxF "${2:-$address}"; then
        echo on
        exit 0
    fi
    if [ -e /etc/apt/sources.list.d/softpresenter.sources ]; then echo off; else echo missing; fi
    exit 1
fi
if [ $# -lt 2 ] || [ $# -gt 3 ]; then
    echo "usage: $0 ROOT ARCH [TEST-ADDRESS], or $0 --address" >&2
    exit 2
fi
root=$1
arch=$2
url=${3:-$address}
case "$arch" in
amd64 | arm64) ;;
*)
    echo "error: \"$arch\" isn't an architecture the repository has (amd64, arm64)" >&2
    exit 1
    ;;
esac
case "$url" in
http://* | https://*) ;;
*)
    echo "error: \"$url\" isn't an http or https address" >&2
    exit 1
    ;;
esac
here=$(cd "$(dirname "$0")/.." && pwd)
key=$here/packaging/linux/softpresenter.gpg
[ -s "$key" ] || { echo "error: $key isn't there" >&2; exit 1; }
[ -d "$root" ] || { echo "error: $root isn't a folder" >&2; exit 1; }

mkdir -p "$root/usr/share/keyrings" "$root/DEBIAN"
install -m 0644 "$key" "$root/usr/share/keyrings/softpresenter.gpg"

cat >"$root/DEBIAN/postinst" <<POSTINST
#!/bin/sh
# Adds SoftPresenter's apt repository, so that new versions come with the system's updates, and
# puts the package's rule for a Stream Deck in effect
# (written by scripts/linux-deb-apt.sh).
set -e
sources=/etc/apt/sources.list.d/softpresenter.sources
# Only when there is none: a source that is there stays as its administrator left it.
if [ "\$1" = configure ] && [ ! -e "\$sources" ] && [ ! -L "\$sources" ]; then
    mkdir -p /etc/apt/sources.list.d
    # Written beside it under a name apt passes over, then put in its place in one step.
    new=/etc/apt/sources.list.d/.softpresenter.sources.new
    cat >"\$new" <<'SOURCES'
# SoftPresenter's own repository, added by the softpresenter package so that new versions
# come with the system's updates. Updates of the package leave this file as it is; removing
# the package removes it. To stop SoftPresenter's updates, add the line "Enabled: no".
Types: deb
URIs: $url
Suites: stable
Components: main
Architectures: $arch
Signed-By: /usr/share/keyrings/softpresenter.gpg
SOURCES
    chmod 0644 "\$new"
    mv -f "\$new" "\$sources"
fi
# udev reads the rules again and goes through the devices that are there. Not where udev isn't
# running (a container), and never a reason for the install to fail.
if [ "\$1" = configure ] && [ -e /usr/lib/udev/rules.d/70-softpresenter-streamdeck.rules ] &&
    [ -d /run/udev ] && command -v udevadm >/dev/null; then
    udevadm control --reload-rules || true
    udevadm trigger --subsystem-match=hidraw || true
fi
exit 0
POSTINST

cat >"$root/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
# Takes SoftPresenter's apt repository off when the package goes (written by
# scripts/linux-deb-apt.sh). Not on an update, which runs this with "upgrade".
set -e
case "$1" in
remove | purge)
    rm -f /etc/apt/sources.list.d/softpresenter.sources /etc/apt/sources.list.d/.softpresenter.sources.new
    ;;
esac
exit 0
POSTRM
chmod 0755 "$root/DEBIAN/postinst" "$root/DEBIAN/postrm"
