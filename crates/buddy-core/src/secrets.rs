//! The proxy password is kept in the system's credential store (Windows Credential Manager, the
//! macOS Keychain, or the Secret Service on Linux) and left out of settings.json. Where there is no
//! such store (a bare Linux without a keyring, Android), it stays in the file, which lives in a
//! folder only this user can read.

/// `scheme://user:password@host` -> (the address without the password, the password).
pub fn split_password(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let authority = rest.split('/').next().unwrap_or(rest);
    let (login, _) = authority.rsplit_once('@')?;
    let (user, password) = login.split_once(':')?;
    if password.is_empty() {
        return None;
    }
    let after = &rest[login.len()..]; // "@host..."
    let prefix = if scheme.is_empty() {
        String::new()
    } else {
        format!("{scheme}://")
    };
    Some((format!("{prefix}{user}{after}"), password.to_string()))
}

/// Puts the password back into an address that names a user but no password.
pub fn join_password(url: &str, password: &str) -> Option<String> {
    let start = url.find("://").map_or(0, |i| i + 3);
    let authority = url[start..].split('/').next().unwrap_or("");
    let (user, _) = authority.rsplit_once('@')?;
    if user.contains(':') {
        return None;
    }
    let at = start + user.len();
    Some(format!("{}:{password}{}", &url[..at], &url[at..]))
}

#[cfg(all(feature = "desktop", not(test)))]
mod vault {
    fn entry() -> Option<keyring::Entry> {
        // Tests with the real store use an account of their own.
        let account = std::env::var("BUDDY_VAULT_ACCOUNT").unwrap_or_else(|_| "proxy".into());
        keyring::Entry::new("Download Buddy", &account).ok()
    }
    pub fn set(password: &str) -> bool {
        entry().is_some_and(|e| e.set_password(password).is_ok())
    }
    pub fn get() -> Option<String> {
        entry()?.get_password().ok()
    }
    pub fn clear() {
        if let Some(e) = entry() {
            let _ = e.delete_credential();
        }
    }
}

// Tests must never touch the real credential store of the person running them.
#[cfg(not(all(feature = "desktop", not(test))))]
mod vault {
    pub fn set(_: &str) -> bool {
        false
    }
    pub fn get() -> Option<String> {
        None
    }
    pub fn clear() {}
}

/// What to write to the settings file for this proxy address. `before` is what the file holds now:
/// the stored password is forgotten when the login is taken out of the address.
pub(crate) fn hide(url: &str, before: &str) -> String {
    match split_password(url) {
        Some((bare, password)) if vault::set(&password) => bare,
        Some(_) => url.to_string(),
        None => {
            if before.contains('@') && !url.contains('@') {
                vault::clear();
            }
            url.to_string()
        }
    }
}

/// The full address again, from what the settings file holds.
pub(crate) fn reveal(url: &str) -> String {
    if !url.contains('@') || split_password(url).is_some() {
        return url.to_string();
    }
    vault::get()
        .and_then(|p| join_password(url, &p))
        .unwrap_or_else(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_leaves_the_address_and_comes_back() {
        for url in [
            "http://me:s3cret@proxy.test:8080",
            "socks5://me:a:b@c@proxy.test:1080/",
            "me:s3cret@proxy.test:8080",
        ] {
            let (bare, password) = split_password(url).unwrap();
            assert!(!bare.contains(&password), "{bare}");
            assert_eq!(join_password(&bare, &password).unwrap(), url);
        }
    }

    #[test]
    fn addresses_without_a_password_are_left_alone() {
        for url in [
            "",
            "http://proxy.test:8080",
            "http://me@proxy.test",
            "http://me:@proxy.test",
            "http://proxy.test/a:b@c",
        ] {
            assert_eq!(split_password(url), None, "{url}");
        }
        assert_eq!(join_password("http://proxy.test", "x"), None);
    }
}
