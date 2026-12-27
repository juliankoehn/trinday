//! Sign-in with an OpenID Connect provider, for an app on the user's computer and for a website.

mod session;
mod sign_in;
mod website;

pub use session::{Account, Provider, Session, TokenError, Vault, VaultError, is_safe};
pub use sign_in::{Pages, ProviderConfig, Secret, SignInError, Start, Tokens, address, challenge, random, redeem, refresh, sign_in};
pub use website::{SignedIn, Website};
