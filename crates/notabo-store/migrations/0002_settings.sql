-- Migration 2: app settings (non-secret). Each value is JSON.
-- Secrets such as the device token never go here: they live in the Keychain.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
