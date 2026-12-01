use std::{env, error::Error, fmt, net::SocketAddr, path::PathBuf, time::Duration};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub session_ttl: Duration,
    pub cookie_secure: bool,
    pub bind_address: SocketAddr,
    pub turn_length: Duration,
    pub static_dir: Option<PathBuf>,
}

#[derive(Debug, PartialEq)]
pub struct ConfigError(&'static str);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| env::var(key).ok())
    }

    pub fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        // validate env without exposing values in errors
        let database_url = lookup("DATABASE_URL")
            .filter(|value| !value.trim().is_empty())
            .ok_or(ConfigError("DATABASE_URL is required"))?;
        if !database_url.starts_with("postgres://") && !database_url.starts_with("postgresql://") {
            return Err(ConfigError("DATABASE_URL must use PostgreSQL"));
        }
        // keep ttl positive and within signed limits
        let seconds = lookup("SESSION_TTL_SECONDS")
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0 && *value <= i64::MAX as u64)
            .ok_or(ConfigError(
                "SESSION_TTL_SECONDS must be a positive integer",
            ))?;
        let cookie_secure = match lookup("COOKIE_SECURE").as_deref() {
            Some("true") => true,
            Some("false") => false,
            _ => return Err(ConfigError("COOKIE_SECURE must be true or false")),
        };
        // default addr stays local, hosts like cloud run hand over PORT instead
        let bind_address = match (lookup("BIND_ADDRESS"), lookup("PORT")) {
            (Some(address), _) => address
                .parse()
                .map_err(|_| ConfigError("BIND_ADDRESS must be a socket address"))?,
            (None, Some(port)) => port
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .map(|port| SocketAddr::from(([0, 0, 0, 0], port)))
                .ok_or(ConfigError("PORT must be a port number"))?,
            (None, None) => SocketAddr::from(([127, 0, 0, 1], 3000)),
        };
        let turn_seconds = match lookup("TURN_SECONDS") {
            None => 45,
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|value| (1..=3600).contains(value))
                .ok_or(ConfigError(
                    "TURN_SECONDS must be a whole number from 1 to 3600",
                ))?,
        };
        // the built frontend is served from here when set, otherwise only /api exists
        let static_dir = lookup("STATIC_DIR")
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from);
        Ok(Self {
            database_url,
            session_ttl: Duration::from_secs(seconds),
            cookie_secure,
            bind_address,
            turn_length: Duration::from_secs(turn_seconds),
            static_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn values() -> HashMap<String, String> {
        [
            (
                "DATABASE_URL",
                "postgres://beat4beat:beat4beat@localhost:5432/beat4beat",
            ),
            ("SESSION_TTL_SECONDS", "604800"),
            ("COOKIE_SECURE", "false"),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect()
    }

    #[test]
    fn reads_local_config() {
        let values = values();
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.session_ttl, Duration::from_secs(604800));
        assert!(!config.cookie_secure);
        assert_eq!(config.bind_address.to_string(), "127.0.0.1:3000");
        assert_eq!(config.turn_length, Duration::from_secs(45));
        assert_eq!(config.static_dir, None);
    }

    #[test]
    fn listens_on_every_interface_when_the_host_gives_a_port() {
        let mut values = values();
        values.insert("PORT".into(), "8080".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.bind_address.to_string(), "0.0.0.0:8080");

        values.insert("BIND_ADDRESS".into(), "127.0.0.1:4000".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.bind_address.to_string(), "127.0.0.1:4000");

        values.remove("BIND_ADDRESS");
        for value in ["0", "http", "70000", ""] {
            values.insert("PORT".into(), value.into());
            assert!(Config::from_lookup(|key| values.get(key).cloned()).is_err());
        }
    }

    #[test]
    fn reads_the_frontend_folder() {
        let mut values = values();
        values.insert("STATIC_DIR".into(), "/srv/web".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.static_dir, Some(PathBuf::from("/srv/web")));

        values.insert("STATIC_DIR".into(), "  ".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.static_dir, None);
    }

    #[test]
    fn reads_a_custom_turn_length_and_rejects_bad_ones() {
        let mut values = values();
        values.insert("TURN_SECONDS".into(), "30".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert_eq!(config.turn_length, Duration::from_secs(30));
        for value in ["0", "-5", "ten", "3601"] {
            values.insert("TURN_SECONDS".into(), value.into());
            assert!(Config::from_lookup(|key| values.get(key).cloned()).is_err());
        }
    }

    #[test]
    fn rejects_missing_values() {
        for key in ["DATABASE_URL", "SESSION_TTL_SECONDS", "COOKIE_SECURE"] {
            let mut values = values();
            values.remove(key);
            assert!(Config::from_lookup(|key| values.get(key).cloned()).is_err());
        }
    }

    #[test]
    fn rejects_invalid_lifetime() {
        for value in ["0", "-1", "text", "9223372036854775808"] {
            let mut values = values();
            values.insert("SESSION_TTL_SECONDS".into(), value.into());
            assert!(Config::from_lookup(|key| values.get(key).cloned()).is_err());
        }
    }

    #[test]
    fn rejects_invalid_database_and_cookie_settings() {
        for (key, value) in [
            ("DATABASE_URL", ""),
            ("DATABASE_URL", "sqlite://test"),
            ("COOKIE_SECURE", "yes"),
            ("BIND_ADDRESS", "invalid"),
        ] {
            let mut values = values();
            values.insert(key.into(), value.into());
            assert!(Config::from_lookup(|key| values.get(key).cloned()).is_err());
        }
    }

    #[test]
    fn supports_secure_cookies_and_custom_address() {
        let mut values = values();
        values.insert("COOKIE_SECURE".into(), "true".into());
        values.insert("BIND_ADDRESS".into(), "127.0.0.1:4000".into());
        let config = Config::from_lookup(|key| values.get(key).cloned()).unwrap();
        assert!(config.cookie_secure);
        assert_eq!(config.bind_address.port(), 4000);
    }
}
