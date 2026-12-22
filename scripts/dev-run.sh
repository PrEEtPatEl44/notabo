#!/bin/sh
# Cargo runner for macOS (see .cargo/config.toml). Signs the Notabo app
# binary with the "Notabo Dev" identity, if it exists, then runs it.
# Every other binary (tests, examples, the server) runs unchanged.
bin="$1"
identity="${NOTABO_DEV_SIGN_IDENTITY:-Notabo Dev}"
if [ "$(basename "$bin")" = "notabo" ] &&
  security find-identity -p codesigning 2>/dev/null | grep -q "\"$identity\""; then
  codesign --force --sign "$identity" --identifier dev.notabo.app "$bin" 2>/dev/null ||
    echo "dev-run: couldn't sign $bin with \"$identity\"; running unsigned" >&2
fi
exec "$@"
