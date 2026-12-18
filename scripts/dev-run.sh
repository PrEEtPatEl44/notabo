#!/bin/sh
# Cargo runner for macOS (see .cargo/config.toml). Signs the Porridge app
# binary with the "Porridge Dev" identity, if it exists, then runs it.
# Every other binary (tests, examples, the server) runs unchanged.
bin="$1"
identity="${PORRIDGE_DEV_SIGN_IDENTITY:-Porridge Dev}"
if [ "$(basename "$bin")" = "porridge" ] &&
  security find-identity -p codesigning 2>/dev/null | grep -q "\"$identity\""; then
  codesign --force --sign "$identity" --identifier dev.porridge.app "$bin" 2>/dev/null ||
    echo "dev-run: couldn't sign $bin with \"$identity\"; running unsigned" >&2
fi
exec "$@"
