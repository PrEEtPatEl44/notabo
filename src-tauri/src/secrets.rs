//! Where the server credential lives: the session token from Sign in with
//! Google, or a device token (tests, headless use). On macOS that's the Keychain; tests use an
//! in-memory store so they never touch the user's login keychain or show a
//! Keychain prompt. The token never goes into SQLite, files or logs.

use std::sync::Mutex;

pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

pub type Secrets = Box<dyn SecretStore>;

/// The device token, as a generic password in the login Keychain.
#[cfg(target_os = "macos")]
pub struct Keychain {
    service: &'static str,
    account: &'static str,
}

#[cfg(target_os = "macos")]
impl Keychain {
    pub fn device_token() -> Self {
        Self {
            service: "dev.porridge.app",
            account: "device-token",
        }
    }
}

/// errSecItemNotFound.
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
impl SecretStore for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(self.service, self.account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "the saved device token is not valid text".into()),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(format!("Keychain: {e}")),
        }
    }

    fn set(&self, value: &str) -> Result<(), String> {
        security_framework::passwords::set_generic_password(
            self.service,
            self.account,
            value.as_bytes(),
        )
        .map_err(|e| format!("Keychain: {e}"))
    }

    fn delete(&self) -> Result<(), String> {
        use security_framework::passwords::delete_generic_password;
        match delete_generic_password(self.service, self.account) {
            Err(e) if e.code() != NOT_FOUND => Err(format!("Keychain: {e}")),
            _ => Ok(()),
        }
    }
}

/// For tests (and platforms without a Keychain implementation yet).
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Default)]
pub struct Memory(Mutex<Option<String>>);

impl SecretStore for Memory {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.to_string());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Touches the real login Keychain (a test-only service name, removed at
    /// the end), so it's opt-in: `cargo test -p porridge -- --ignored keychain`.
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let k = Keychain {
            service: "dev.porridge.app.test",
            account: "device-token-test",
        };
        k.delete().unwrap();
        assert_eq!(k.get().unwrap(), None);
        k.set("pdt_one").unwrap();
        assert_eq!(k.get().unwrap().as_deref(), Some("pdt_one"));
        k.set("pdt_two").unwrap();
        assert_eq!(k.get().unwrap().as_deref(), Some("pdt_two"), "overwrites");
        k.delete().unwrap();
        assert_eq!(k.get().unwrap(), None);
        k.delete().unwrap();
    }
}
