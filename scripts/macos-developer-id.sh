# What scripts/macos-sign-notarize.sh and scripts/macos-dmg.sh share, read with `.` (not run):
# the Developer ID identity and the notary key, each from a file outside the repository, and the
# notary service's check and the stapling of its ticket.
#
# - developer_id: sets `identity` to the Developer ID Application identity's SHA-1, from
#   SOFTPRESENTER_SIGN_IDENTITY or ~/.config/softpresenter/developer-id/identity.sha1 (a renewed
#   certificate sits beside the old one under the same name, so a name may be ambiguous).
# - notary_key: sets NOTARY_KEY (the .p8 file), NOTARY_KEY_ID and NOTARY_ISSUER, from the
#   environment or ~/.config/softpresenter/notary/notary.env (or the file SOFTPRESENTER_NOTARY_ENV
#   names), lines NAME=value. The file is read, never run.
# - notarize FILE WORK: sends FILE (a zip or a disk image) to Apple's notary service and waits;
#   on anything but Accepted it prints Apple's log and stops. WORK is a folder for its files.
# - staple PATH WORK: staples the ticket to an app or a disk image, and checks it.
#
# `fail` must be defined by the script that reads this. The system's tools are called by their
# full paths, and it refuses to be read with the shell's tracing on (sh -x), which would print the
# notary key's settings.

case $- in *x*) echo "error: shell tracing (set -x) would print the signing settings: run it without" >&2; exit 2 ;; esac

config="$HOME/.config/softpresenter"

developer_id() {
    identity=${SOFTPRESENTER_SIGN_IDENTITY:-}
    if [ -z "$identity" ] && [ -f "$config/developer-id/identity.sha1" ]; then
        identity=$(tr -d ' \n' <"$config/developer-id/identity.sha1")
    fi
    [ -n "$identity" ] || fail "no identity: set SOFTPRESENTER_SIGN_IDENTITY or write its SHA-1 to $config/developer-id/identity.sha1"
    /usr/bin/security find-identity -v -p codesigning | grep -F "$identity" | grep -q '"Developer ID Application: ' ||
        fail "$identity is not a valid Developer ID Application identity in this Mac's keychains"
}

notary_key() {
    envfile=${SOFTPRESENTER_NOTARY_ENV:-$config/notary/notary.env}
    read_setting() { sed -n "s/^$1=//p" "$envfile" 2>/dev/null | tail -1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/"; }
    NOTARY_KEY=${NOTARY_KEY:-$(read_setting NOTARY_KEY)}
    NOTARY_KEY_ID=${NOTARY_KEY_ID:-$(read_setting NOTARY_KEY_ID)}
    NOTARY_ISSUER=${NOTARY_ISSUER:-$(read_setting NOTARY_ISSUER)}
    case "$NOTARY_KEY" in "~/"*) NOTARY_KEY="$HOME/${NOTARY_KEY#\~/}" ;; esac
    [ -n "$NOTARY_KEY_ID" ] && [ -n "$NOTARY_ISSUER" ] && [ -f "$NOTARY_KEY" ] ||
        fail "no notary key: NOTARY_KEY (a .p8 file), NOTARY_KEY_ID and NOTARY_ISSUER, in the environment or $envfile"
}

notarize() {
    file=$1
    work=$2
    echo "sending it to Apple's notary service (a few minutes)"
    set +e
    /usr/bin/xcrun notarytool submit "$file" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" \
        --issuer "$NOTARY_ISSUER" --wait --timeout 1h --output-format json >"$work/submit.json" 2>"$work/submit.err"
    sent=$?
    set -e
    status=$(/usr/bin/plutil -extract status raw "$work/submit.json" 2>/dev/null || echo "unknown")
    id=$(/usr/bin/plutil -extract id raw "$work/submit.json" 2>/dev/null || echo "")
    rm -f "$work/notary-log.json"
    if [ -n "$id" ]; then
        /usr/bin/xcrun notarytool log "$id" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" \
            "$work/notary-log.json" >/dev/null 2>&1 || true
    fi
    if [ "$sent" != 0 ] || [ "$status" != "Accepted" ]; then
        cat "$work/submit.err" >&2
        [ -f "$work/notary-log.json" ] && cat "$work/notary-log.json" >&2
        fail "the notary service did not accept it (status: $status, submission ${id:-none})"
    fi
    issues=$(/usr/bin/plutil -extract issues raw "$work/notary-log.json" 2>/dev/null || echo "")
    echo "notarized: submission $id accepted${issues:+ (it noted: see the log)}"
    if [ -n "$issues" ] && [ "$issues" != "<null>" ]; then cat "$work/notary-log.json"; fi
}

staple() {
    path=$1
    work=$2
    # The ticket may take a moment to be served after the submission is accepted.
    stapled=
    for try in 1 2 3 4 5; do
        if /usr/bin/xcrun stapler staple "$path" >"$work/staple.txt" 2>&1; then stapled=1; break; fi
        sleep $((try * 10))
    done
    [ -n "$stapled" ] || { cat "$work/staple.txt" >&2; fail "the ticket could not be stapled to $path"; }
    /usr/bin/xcrun stapler validate "$path" >/dev/null || fail "the ticket stapled to $path does not validate"
}
