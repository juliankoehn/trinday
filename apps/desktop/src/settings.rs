//! Which server and which sign-in service. An installed app has them built in, so nothing around it can redirect it.

struct Built {
    server: &'static str,
    issuer: &'static str,
    client: &'static str,
    audience: &'static str,
}

/// Set by scripts/package only.
const BUILT: Option<Built> = match (option_env!("TRINDAY_SERVER"), option_env!("TRINDAY_ISSUER"), option_env!("TRINDAY_CLIENT_ID"), option_env!("TRINDAY_AUDIENCE")) {
    (Some(server), Some(issuer), Some(client), Some(audience)) => Some(Built { server, issuer, client, audience }),
    (None, None, None, None) => None,
    _ => panic!("scripts/package sets all four"),
};

/// The entry in the system keyring. The installed app and the one in development do not share a sign-in.
pub const KEYRING: &str = if BUILT.is_some() { "com.trinday.desktop" } else { "calendar" };

/// The icon of notifications. Only the package brings its own.
pub const ICON: &str = if BUILT.is_some() { "trinday" } else { "x-office-calendar" };

pub fn setting(name: &str) -> Result<String, String> {
    match (&BUILT, name) {
        (Some(built), "CALENDAR_SERVER") => Ok(built.server.into()),
        (Some(built), "CALENDAR_ISSUER") => Ok(built.issuer.into()),
        (Some(built), "CALENDAR_CLIENT_ID") => Ok(built.client.into()),
        (Some(built), "CALENDAR_AUDIENCE") => Ok(built.audience.into()),
        (Some(_), _) => Err(format!("{name} is not built in")),
        (None, _) => std::env::var(name).map_err(|_| format!("{name} is not set, start with scripts/dev")),
    }
}
