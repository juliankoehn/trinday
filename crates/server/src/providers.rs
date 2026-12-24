//! All providers of calendars as one. Each account belongs to one of them.

use app::sync::{Credential, Fault, Found, Listing, Look, Place, Proposal, Provider};
use domain::Text;
use caldav::CalDav;
use google::{GOOGLE, Google};
use microsoft::{MICROSOFT, Microsoft};

pub struct Providers {
    pub caldav: CalDav,
    /// `None` while this server has no access to Google. Accounts from before wait.
    pub google: Option<Google>,
    /// The same for Microsoft.
    pub microsoft: Option<Microsoft>,
}

macro_rules! at {
    ($self:ident, $credential:expr, $provider:ident => $call:expr) => {
        if $credential.provider == GOOGLE {
            let $provider = $self.google.as_ref().ok_or(Fault::Later(None))?;
            $call.await
        } else if $credential.provider == MICROSOFT {
            let $provider = $self.microsoft.as_ref().ok_or(Fault::Later(None))?;
            $call.await
        } else {
            let $provider = &$self.caldav;
            $call.await
        }
    };
}

impl Provider for Providers {
    fn login(&self, provider: &str, server: &str, account: &str) -> Option<(String, String)> {
        self.caldav.login(provider, server, account)
    }
    async fn find(&self, credential: &Credential, home: Option<&str>) -> Result<Found, Fault> {
        at!(self, credential, provider => provider.find(credential, home))
    }
    async fn list(&self, place: &Place, calendar: &str, since: Option<&str>) -> Result<Listing, Fault> {
        at!(self, place.credential, provider => provider.list(place, calendar, since))
    }
    async fn fetch(&self, place: &Place, calendar: &str, paths: &[String]) -> Result<Vec<Look>, Fault> {
        at!(self, place.credential, provider => provider.fetch(place, calendar, paths))
    }
    async fn put(&self, place: &Place, path: &str, raw: &str, etag: Option<&str>) -> Result<(), Fault> {
        at!(self, place.credential, provider => provider.put(place, path, raw, etag))
    }
    async fn delete(&self, place: &Place, path: &str, etag: Option<&str>) -> Result<(), Fault> {
        at!(self, place.credential, provider => provider.delete(place, path, etag))
    }
    async fn propose(&self, place: &Place, path: &str, proposal: &Proposal) -> Result<(), Fault> {
        at!(self, place.credential, provider => provider.propose(place, path, proposal))
    }
    fn renewed(&self, credential: &Credential) -> Option<Text> {
        self.microsoft.as_ref().filter(|_| credential.provider == MICROSOFT)?.renewed(credential)
    }
    async fn leave(&self, credential: &Credential) {
        if let Some(google) = self.google.as_ref().filter(|_| credential.provider == GOOGLE) {
            google.leave(credential).await;
        }
    }
}
