#!/bin/sh
# Prints the commit this source is, for a package to be built from it: the anonymous reports and
# Report a Problem say it (SOFTPRESENTER_GIT_COMMIT, read as the program is built). The packaging
# scripts (macos-app.sh, windows-package.sh, linux-deb.sh) call it.
#
# The first of these that says it:
#
#   SOFTPRESENTER_GIT_COMMIT    as given
#   git                         in a checkout (a clone of a bundle too), but not the commit of some
#                               other repository this folder only lies in
#   packaging/source-commit     in a folder or zip made by "git archive", or by GitHub: git writes
#                               the commit into that file as it exports (.gitattributes)
#
# Otherwise it prints "unknown". A build with a version to share (SOFTPRESENTER_RELEASE_VERSION or
# SOFTPRESENTER_DEV_VERSION) stops instead: its reports could not be told apart.
#
# A checkout with changes that aren't committed (new files too) isn't its commit: "-dirty" follows
# it, which the reports say as "unknown", and a release (SOFTPRESENTER_RELEASE_VERSION) stops. An
# exported folder can't tell that it was changed.
set -eu
cd "$(dirname "$0")/.."

# A release is named only by the commit it is.
say() {
    case "$1" in
    *-dirty)
        if [ -n "${SOFTPRESENTER_RELEASE_VERSION:-}" ]; then
            echo "error: this source has changes that aren't committed ($1), so a release can't say which commit it is" >&2
            exit 1
        fi
        ;;
    esac
    printf '%s\n' "$1"
}
is_commit() { printf '%s\n' "$1" | grep -qE '^[0-9a-f]{7,40}$'; }

commit=${SOFTPRESENTER_GIT_COMMIT:-}
if [ -n "$commit" ]; then
    # A development build of changed files says so.
    if ! is_commit "${commit%-dirty}"; then
        echo "error: SOFTPRESENTER_GIT_COMMIT is \"$commit\", which isn't a commit (7 to 40 hexadecimal digits)" >&2
        exit 1
    fi
    say "$commit"
    exit
fi
# What git has to say of a checkout it won't read (another user's, in a container) is left to be seen.
if [ -e .git ] && command -v git >/dev/null; then
    commit=$(git rev-parse --verify HEAD) || commit=
    if [ -n "$commit" ]; then
        changed=$(git status --porcelain) || changed="git status failed"
        if [ -n "$changed" ]; then
            printf 'not committed:\n%s\n' "$changed" >&2
            say "$commit-dirty"
            exit
        fi
    fi
fi
if [ -z "$commit" ] && [ -f packaging/source-commit ]; then
    commit=$(cat packaging/source-commit)
fi
if is_commit "$commit"; then
    say "$commit"
elif [ -n "${SOFTPRESENTER_RELEASE_VERSION:-}${SOFTPRESENTER_DEV_VERSION:-}" ]; then
    echo "error: nothing here says which commit this source is: set SOFTPRESENTER_GIT_COMMIT to it, or build in a git checkout" >&2
    exit 1
else
    echo unknown
fi
