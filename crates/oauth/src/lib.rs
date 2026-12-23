//! Sign-in with an OpenID Connect provider for an app on the user's computer.

mod session;
mod sign_in;

pub use session::{Account, Provider, Session, TokenError, Vault, VaultError, is_safe};
pub use sign_in::{Pages, ProviderConfig, Secret, SignInError, Tokens, refresh, sign_in};
