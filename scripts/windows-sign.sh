#!/bin/sh
# Signs a Windows build for sharing, on a computer that can reach the project's Microsoft
# Artifact Signing account: every program and library in the zip that has no signature yet is
# signed and timestamped (jsign, https://github.com/ebourg/jsign), the zip is made again in the
# same layout, and each signature is read back and checked. A build machine and GitHub's runners
# need no key: they build, and this signs.
#
#   scripts/windows-sign.sh ZIP|EXE [--out FILE] [--include-pinned]
#
# ZIP is the Windows package (scripts/windows-package.sh, or a development build's zip), or any
# zip of Windows programs. It is left as it is; the result is written beside it as
# NAME-signed.zip (or --out), so a VERSION file beside it stays beside the result. EXE is one
# program (an installer, or its uninstaller), signed the same
# way into NAME-signed.exe.
#
# What is signed: each .exe and .dll that carries no signature. Left as they are:
# - a file already signed, by its maker (Microsoft's WebView2Loader.dll) or by an earlier run;
# - FFmpeg's two programs (ffmpeg.exe and ffprobe.exe), whose SHA-256s the version of the app
#   they ship with checks (FFMPEG_SHA256 and FFPROBE_SHA256 in crates/sp-app/src/ffmpeg_fetch.rs):
#   a signature changes the file, so the app would no longer take the copy beside it and would
#   download the unsigned one instead. --include-pinned signs them too; that is only for making
#   a new FFmpeg release, whose programs' new SHA-256s then go into ffmpeg_fetch.rs and
#   crates/sp-video/src/ffmpeg.rs.
#
# What it needs, never from this repository: an Entra app registration with the "Artifact Signing
# Certificate Profile Signer" role on the certificate profile, as lines NAME=value in
# ~/.config/softpresenter/windows-signing/azure.env (or the file SOFTPRESENTER_WINDOWS_SIGNING_ENV
# names), or from the environment, which wins:
#   TENANT_ID, CLIENT_ID, CLIENT_SECRET    the app registration and its secret
#   ACCOUNT_URI                            the account's endpoint, https://<region>.codesigning.azure.net
#   ACCOUNT_NAME, PROFILE_NAME             the signing account and its certificate profile
# and jsign 7 or newer: SOFTPRESENTER_JSIGN (a .jar or a command), or else the newest
# jsign-*.jar in ~/.config/softpresenter/windows-signing/tools, or else `jsign` on the PATH, with
# Java 8 or newer for a .jar. Also curl, openssl, zip and unzip. The secret goes to Microsoft's
# sign-in on curl's standard input and the access token to jsign in its environment: neither is
# ever on a command line or printed. Never run it with shell tracing (sh -x): it refuses, as
# tracing would print the secret and the access token.
set -eu
case $- in *x*)
    echo "error: don't run windows-sign.sh with shell tracing (sh -x, set -x): it would print CLIENT_SECRET and the access token" >&2
    exit 1
    ;;
esac
config="$HOME/.config/softpresenter/windows-signing"

input='' out='' include_pinned=''
while [ $# -gt 0 ]; do
    case "$1" in
    --out) [ $# -ge 2 ] || { echo "--out needs a file name" >&2; exit 2; }; out=$2; shift 2 ;;
    --include-pinned) include_pinned=1; shift ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) input=$1; shift ;;
    esac
done
case "$input" in
*.zip | *.exe) [ -f "$input" ] ;;
*) false ;;
esac || { echo "usage: scripts/windows-sign.sh ZIP|EXE [--out FILE] [--include-pinned]" >&2; exit 2; }
kind=${input##*.}
fail() { echo "error: $*" >&2; exit 1; }
for tool in openssl zip unzip; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is needed"
done
# The programs that see the secret or the access token are the system's own, by their full paths,
# never others of those names found earlier on the PATH.
system_tool() {
    for dir in /usr/bin /bin; do
        [ -x "$dir/$1" ] && { printf '%s\n' "$dir/$1"; return; }
    done
    fail "$1 is needed in /usr/bin or /bin"
}
curl=$(system_tool curl)
sed=$(system_tool sed)
tr=$(system_tool tr)
tail=$(system_tool tail)
grep=$(system_tool grep)

# The account, read (not run) from its file, unless the environment has it.
envfile=${SOFTPRESENTER_WINDOWS_SIGNING_ENV:-$config/azure.env}
read_setting() { "$sed" -n "s/^$1=//p" "$envfile" 2>/dev/null | "$tail" -1 | "$tr" -d '\r' | "$sed" -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'$/\1/"; }
TENANT_ID=${TENANT_ID:-$(read_setting TENANT_ID)}
CLIENT_ID=${CLIENT_ID:-$(read_setting CLIENT_ID)}
CLIENT_SECRET=${CLIENT_SECRET:-$(read_setting CLIENT_SECRET)}
ACCOUNT_URI=${ACCOUNT_URI:-$(read_setting ACCOUNT_URI)}
ACCOUNT_NAME=${ACCOUNT_NAME:-$(read_setting ACCOUNT_NAME)}
PROFILE_NAME=${PROFILE_NAME:-$(read_setting PROFILE_NAME)}
for name in TENANT_ID CLIENT_ID CLIENT_SECRET ACCOUNT_URI ACCOUNT_NAME PROFILE_NAME; do
    eval "value=\${$name}"
    [ -n "$value" ] || fail "no $name: set it in the environment or in $envfile (see the top of this script)"
done
# jsign wants the endpoint's host name, and is given the access token for it: only
# <region>.codesigning.azure.net passes, the region one or more lowercase letters and digits
# (https:// before it and one / after it may be there). Checked by the shell itself, character by
# character, so that no newline or other character can slip a second name past a line match.
endpoint=${ACCOUNT_URI#https://}
endpoint=${endpoint%/}
region=${endpoint%.codesigning.azure.net}
case "$region" in
'' | "$endpoint" | *[!abcdefghijklmnopqrstuvwxyz0123456789]*)
    fail "ACCOUNT_URI isn't an Artifact Signing endpoint (https://<region>.codesigning.azure.net)" ;;
esac

# jsign: a jar run with Java, or a command.
jsign=${SOFTPRESENTER_JSIGN:-}
if [ -z "$jsign" ]; then
    jsign=$(ls "$config"/tools/jsign-*.jar 2>/dev/null | sort -V | tail -1 || true)
fi
if [ -z "$jsign" ]; then
    jsign=$(command -v jsign 2>/dev/null || true)
fi
[ -n "$jsign" ] || fail "no jsign: set SOFTPRESENTER_JSIGN, or put jsign-<version>.jar in $config/tools"
run_jsign() {   # never with the loops' standard input, which holds their file lists
    case "$jsign" in
    *.jar) "$java" -jar "$jsign" "$@" </dev/null ;;
    *) "$jsign" "$@" </dev/null ;;
    esac
}
# jsign is given the access token: its Java is the system's (/usr/bin/java on a Mac finds the JDK
# macOS knows of), or JAVA_HOME's.
java=''
case "$jsign" in *.jar)
    if [ -n "${JAVA_HOME:-}" ]; then java=$JAVA_HOME/bin/java; else java=$(system_tool java); fi
    [ -x "$java" ] || fail "Java is needed to run $jsign ($java isn't there)"
    ;;
esac


umask 077
work=$(mktemp -d "${TMPDIR:-/tmp}/sp-windows-sign.XXXXXX")
trap 'rm -rf "$work"' EXIT
input=$(cd "$(dirname "$input")" && pwd)/$(basename "$input")
[ -n "$out" ] || out="$(dirname "$input")/$(basename "$input" ".$kind")-signed.$kind"
case "$out" in /*) ;; *) out="$(pwd)/$out" ;; esac
[ "$out" != "$input" ] || fail "--out must not be the zip being signed"

sha256() { if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1; }

# What the package holds, and which of its programs and libraries to sign.
mkdir "$work/unpacked" "$work/check"
if [ "$kind" = zip ]; then
    unzip -q "$input" -d "$work/unpacked"
else
    cp "$input" "$work/unpacked/"
fi
(cd "$work/unpacked" && find . -type f | sed 's|^\./||' | LC_ALL=C sort) >"$work/files.before"
(cd "$work/unpacked" && while IFS= read -r file; do printf '%s  %s\n' "$(sha256 "$file")" "$file"; done <"$work/files.before") >"$work/sums.before"
grep -iE '\.(exe|dll)$' "$work/files.before" >"$work/programs" || fail "$input holds no .exe or .dll"

# Whether a file carries a signature: jsign reads it from a copy, so nothing lands in the package.
signature_of() {   # $1: file in the package; writes $work/check/sig.der, true if there is one
    rm -f "$work/check/file" "$work/check/file.sig" "$work/check/sig.der"
    cp "$1" "$work/check/file"
    run_jsign extract --format DER "$work/check/file" >/dev/null 2>&1 && [ -s "$work/check/file.sig" ] &&
        mv "$work/check/file.sig" "$work/check/sig.der"
}
# Who signed it (the certificate that isn't the issuer of another in the signature), its issuer,
# its dates, and when it was timestamped: the time (genTime) in the RFC 3161 timestamp token kept
# in Microsoft's attribute 1.3.6.1.4.1.311.3.3.1, read from the TSTInfo inside it.
describe() {   # $1: file in the package; prints "subject|issuer|notBefore|notAfter|timestamp"
    signature_of "$1" || return 1
    openssl pkcs7 -inform DER -in "$work/check/sig.der" -print_certs >"$work/check/certs.pem" 2>/dev/null || return 1
    rm -f "$work/check"/cert-*.pem
    awk -v dir="$work/check" '/BEGIN CERTIFICATE/{n++; inside=1} inside{print >> (dir "/cert-" n ".pem")} /END CERTIFICATE/{inside=0}' "$work/check/certs.pem"
    : >"$work/check/issuers"
    for cert in "$work/check"/cert-*.pem; do
        openssl x509 -in "$cert" -noout -issuer -nameopt RFC2253 | sed 's/^issuer=//' >>"$work/check/issuers"
    done
    leaf=
    for cert in "$work/check"/cert-*.pem; do
        subject=$(openssl x509 -in "$cert" -noout -subject -nameopt RFC2253 | sed 's/^subject=//')
        grep -qxF "$subject" "$work/check/issuers" || { leaf=$cert; break; }
    done
    [ -n "$leaf" ] || return 1
    tstinfo=$(openssl asn1parse -inform DER -in "$work/check/sig.der" 2>/dev/null | awk '
        /:1\.3\.6\.1\.4\.1\.311\.3\.3\.1$/ { token = 1 }
        token && /:(id-smime-ct-TSTInfo|1\.2\.840\.113549\.1\.9\.16\.1\.4)$/ { info = 1; next }
        info && /OCTET STRING/ { sub(/:.*/, ""); gsub(/ /, ""); print; exit }')
    stamp=
    if [ -n "$tstinfo" ]; then
        stamp=$(openssl asn1parse -inform DER -in "$work/check/sig.der" -strparse "$tstinfo" 2>/dev/null |
            awk '/GENERALIZEDTIME/ { sub(/.*GENERALIZEDTIME *:/, ""); print; exit }')
    fi
    printf '%s|%s|%s|%s|%s\n' \
        "$(openssl x509 -in "$leaf" -noout -subject -nameopt RFC2253 | sed 's/^subject=//')" \
        "$(openssl x509 -in "$leaf" -noout -issuer -nameopt RFC2253 | sed 's/^issuer=//')" \
        "$(openssl x509 -in "$leaf" -noout -startdate | sed 's/^notBefore=//')" \
        "$(openssl x509 -in "$leaf" -noout -enddate | sed 's/^notAfter=//')" \
        "$stamp"
}

: >"$work/to-sign"
while IFS= read -r file; do
    if signature_of "$work/unpacked/$file"; then
        about=$(describe "$work/unpacked/$file" || echo "?|?|?|?|?")
        echo "already signed, left as it is: $file ($(printf '%s' "$about" | cut -d'|' -f1))"
    elif [ -z "$include_pinned" ] && case "$(basename "$file" | tr 'A-Z' 'a-z')" in ffmpeg.exe | ffprobe.exe) true ;; *) false ;; esac; then
        echo "NOT signed, on purpose: $file is FFmpeg, whose SHA-256 the app checks (ffmpeg_fetch.rs); a signature would change it"
    else
        printf '%s\n' "$file" >>"$work/to-sign"
    fi
done <"$work/programs"

if [ -s "$work/to-sign" ]; then
    # An access token for the signing service, by the app registration's secret (on curl's
    # standard input, never its command line). Only the error's code is shown if it fails.
    code=$(printf '%s' "$CLIENT_SECRET" | "$curl" -sS -o "$work/token.json" -w '%{http_code}' --max-time 60 \
        --data-urlencode "client_secret@-" --data-urlencode "client_id=$CLIENT_ID" \
        --data-urlencode "scope=https://codesigning.azure.net/.default" --data-urlencode "grant_type=client_credentials" \
        "https://login.microsoftonline.com/$TENANT_ID/oauth2/v2.0/token") || fail "couldn't reach Microsoft's sign-in"
    token=$("$sed" -n 's/.*"access_token" *: *"\([^"]*\)".*/\1/p' "$work/token.json")
    if [ "$code" != 200 ] || [ -z "$token" ]; then
        why=$("$sed" -n 's/.*"error" *: *"\([^"]*\)".*/\1/p' "$work/token.json")
        aadsts=$("$grep" -o 'AADSTS[0-9]*' "$work/token.json" | head -1 || true)
        fail "Microsoft's sign-in refused the app registration (HTTP $code, ${why:-no reason given}${aadsts:+, $aadsts})"
    fi
    rm -f "$work/token.json"

    export AZ_TOKEN="$token"
    unset token
    while IFS= read -r file; do
        echo "signing $file"
        run_jsign --storetype TRUSTEDSIGNING --keystore "$endpoint" --storepass env:AZ_TOKEN \
            --alias "$ACCOUNT_NAME/$PROFILE_NAME" --alg SHA-256 \
            --tsaurl http://timestamp.acs.microsoft.com --tsmode RFC3161 --tsretries 3 --tsretrywait 10 \
            --quiet "$work/unpacked/$file" || fail "jsign couldn't sign $file"
    done <"$work/to-sign"
    unset AZ_TOKEN
else
    echo "nothing to sign"
fi

# Each signature, read back: a timestamp is required, as the signing certificate lasts only days
# and the signature outlives it only through the timestamp. Every file is signed by the same.
signer=
while IFS= read -r file; do
    about=$(describe "$work/unpacked/$file") || fail "$file has no signature that can be read after signing"
    subject=$(printf '%s' "$about" | cut -d'|' -f1)
    issuer=$(printf '%s' "$about" | cut -d'|' -f2)
    stamp=$(printf '%s' "$about" | cut -d'|' -f5)
    [ -n "$stamp" ] || fail "$file was signed without a timestamp"
    case "$issuer" in *"CN=Microsoft ID Verified"*) ;; *) fail "$file's certificate wasn't issued by Artifact Signing ($issuer)" ;; esac
    [ -z "$signer" ] || [ "$signer" = "$subject" ] || fail "$file is signed by $subject, the others by $signer"
    signer=$subject
    echo "checked $file: timestamped $stamp; certificate $(printf '%s' "$about" | cut -d'|' -f3) to $(printf '%s' "$about" | cut -d'|' -f4)"
done <"$work/to-sign"
[ -z "$signer" ] || echo "signed by: $signer"

# The same files as before, the unsigned ones unchanged to the byte, zipped again the same way.
(cd "$work/unpacked" && find . -type f | sed 's|^\./||' | LC_ALL=C sort) >"$work/files.after"
cmp -s "$work/files.before" "$work/files.after" || fail "the package's files changed while signing: $(diff "$work/files.before" "$work/files.after" | head -5)"
(cd "$work/unpacked" && while IFS= read -r file; do printf '%s  %s\n' "$(sha256 "$file")" "$file"; done <"$work/files.after") >"$work/sums.after"
changed=$(diff "$work/sums.before" "$work/sums.after" | sed -n 's/^> [0-9a-f]*  //p' | LC_ALL=C sort)
[ "$changed" = "$(LC_ALL=C sort "$work/to-sign")" ] || fail "files other than those signed changed: $changed"
rm -f "$out"
if [ "$kind" = exe ]; then
    cp "$work/unpacked/$(basename "$input")" "$out"
else
    (cd "$work/unpacked" && ls -A | zip -qr -X "$out" -@)
    unzip -Z1 "$out" | grep -v '/$' | LC_ALL=C sort >"$work/files.zipped"
    cmp -s "$work/files.before" "$work/files.zipped" || fail "the signed zip doesn't hold the same files"
fi
echo "done: $out (SHA-256 $(sha256 "$out"))"
