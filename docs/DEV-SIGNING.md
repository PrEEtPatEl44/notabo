# Signing dev builds (macOS)

Porridge keeps its server sign-in token in the macOS Keychain. macOS ties a
Keychain item's "Always Allow" to the app's code signature, and every rebuild
of an unsigned (ad-hoc) dev binary looks like a new app, so you'd be asked for
your login password again and again.

`.cargo/config.toml` runs the app through `scripts/dev-run.sh`, which signs
the `porridge` binary with a stable local identity named **Porridge Dev**
before starting it (`pnpm tauri dev` and `cargo run`). Answer the Keychain
prompt once with **Always Allow** and it stays allowed across rebuilds.
Without the identity the script does nothing; tests and other binaries are
never signed.

## One-time setup

Creates a self-signed code-signing certificate (10 years) in your login
keychain. Only `codesign` may use its private key.

```sh
d=$(mktemp -d) && cd "$d"
cat > cert.cnf <<'CNF'
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = Porridge Dev
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 3650 -config cert.cnf
p=$(openssl rand -hex 16)
/usr/bin/openssl pkcs12 -export -inkey key.pem -in cert.pem -name "Porridge Dev" -out dev.p12 -passout pass:$p
security import dev.p12 -k ~/Library/Keychains/login.keychain-db -P "$p" -T /usr/bin/codesign
rm -rf "$d"
security find-identity -p codesigning | grep "Porridge Dev"   # CSSMERR_TP_NOT_TRUSTED is expected
```

To use another identity, set `PORRIDGE_DEV_SIGN_IDENTITY`. To remove it, delete
the "Porridge Dev" certificate and key in Keychain Access.

Release builds are signed with a Developer ID and notarized instead (later);
they never prompt.
