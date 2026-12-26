//! How a booking page looks to guests: a colour, a logo and a picture.

use std::future::Future;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::booking::Door;
use crate::sync::Provider;
use crate::team::Role;
use crate::{Error, Identity, Service, Store};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Picture {
    Logo,
    Cover,
}
impl Picture {
    /// In bytes. The interface makes them smaller before it sends them.
    const fn most(self) -> usize {
        match self {
            Self::Logo => 300 * 1024,
            Self::Cover => 700 * 1024,
        }
    }
}

/// What an image is by its first bytes, whatever anyone says about it. Drawings with scripts in them are none.
pub fn kind_of(image: &[u8]) -> Option<&'static str> {
    match image {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Brand {
    /// Like #1c4480.
    pub color: Option<String>,
    /// Without the note that the page is made with Trinday.
    pub plain: bool,
    /// What changes with the picture, so that browsers can keep each one.
    pub logo: Option<String>,
    pub cover: Option<String>,
}

pub enum Change {
    Style { color: Option<String>, plain: bool },
    /// Without an image it goes.
    Picture { picture: Picture, image: Option<Vec<u8>> },
}
impl Change {
    fn is_valid(&self) -> bool {
        match self {
            Self::Style { color, .. } => color.as_ref().is_none_or(|color| color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))),
            Self::Picture { picture, image } => image.as_ref().is_none_or(|image| image.len() <= picture.most() && kind_of(image).is_some()),
        }
    }
    /// Going back to the usual look is always possible.
    fn adds_to(&self, now: &Brand) -> bool {
        match self {
            Self::Style { color, plain } => (color.is_some() && *color != now.color) || (*plain && !now.plain),
            Self::Picture { image, .. } => image.is_some(),
        }
    }
}

/// Who may do this was checked before.
pub trait BrandStore: Send + Sync + 'static {
    fn brand(&self, workspace: Uuid) -> impl Future<Output = Result<Brand, Error>> + Send;
    fn set_brand(&self, workspace: Uuid, change: &Change) -> impl Future<Output = Result<(), Error>> + Send;
    fn picture(&self, workspace: Uuid, picture: Picture) -> impl Future<Output = Result<Option<Vec<u8>>, Error>> + Send;
}

/// The brand with its pictures, for whoever sets it up.
pub struct Whole {
    pub brand: Brand,
    pub logo: Option<Vec<u8>>,
    pub cover: Option<Vec<u8>>,
    /// Whether guests see it with the plan of today.
    pub included: bool,
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// The page of the user, or the one of a team they administer.
    async fn page_to_brand(&self, token: &str, workspace: Uuid, team: Option<Uuid>) -> Result<(Uuid, bool), Error> {
        let access = self.authorize(token, workspace).await?;
        let Some(team) = team else { return Ok((workspace, self.set_of(access).await?.brand)) };
        if self.seat(access, team).await?.role() != Role::Admin {
            return Err(Error::Refused);
        }
        Ok((team, self.is_team_open(team).await?))
    }

    pub async fn brand(&self, token: &str, workspace: Uuid, team: Option<Uuid>) -> Result<Whole, Error> {
        let (page, included) = self.page_to_brand(token, workspace, team).await?;
        self.whole(page, included).await
    }

    async fn whole(&self, page: Uuid, included: bool) -> Result<Whole, Error> {
        Ok(Whole { brand: self.store.brand(page).await?, logo: self.store.picture(page, Picture::Logo).await?, cover: self.store.picture(page, Picture::Cover).await?, included })
    }

    pub async fn set_brand(&self, token: &str, workspace: Uuid, team: Option<Uuid>, change: Change) -> Result<Whole, Error> {
        let (page, included) = self.page_to_brand(token, workspace, team).await?;
        if !change.is_valid() {
            return Err(Error::Invalid);
        }
        if !included && change.adds_to(&self.store.brand(page).await?) {
            return Err(Error::Plan);
        }
        self.store.set_brand(page, &change).await?;
        self.whole(page, included).await
    }

    /// Nothing while the plan does not include it. It stays stored for later.
    pub(crate) async fn shown_brand(&self, door: Door) -> Result<Option<Brand>, Error> {
        let (page, included) = match door {
            Door::Person(visit) => (visit.workspace_id(), self.set_of(visit.access()).await?.brand),
            Door::Team(team) => (team, self.is_team_open(team).await?),
        };
        let brand = if included { self.store.brand(page).await? } else { Brand::default() };
        Ok((brand != Brand::default()).then_some(brand))
    }

    pub async fn shown_picture(&self, from: &str, handle: &str, picture: Picture) -> Result<Vec<u8>, Error> {
        let door = self.visit(from, handle).await?;
        self.shown_brand(door).await?.ok_or(Error::NotFound)?;
        let page = match door {
            Door::Person(visit) => visit.workspace_id(),
            Door::Team(team) => team,
        };
        self.store.picture(page, picture).await?.ok_or(Error::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_colours_and_real_images_are_taken() {
        let color = |color: &str| Change::Style { color: Some(color.into()), plain: false }.is_valid();
        assert!(color("#1c4480") && Change::Style { color: None, plain: true }.is_valid());
        assert!(!color("#1C4480") && !color("red") && !color("#1c448") && !color("#1c44é") && !color("url(//a)"));
        let image = |picture, image: Vec<u8>| Change::Picture { picture, image: Some(image) }.is_valid();
        let png = |size: usize| [b"\x89PNG\r\n\x1a\n".to_vec(), vec![0; size]].concat();
        assert!(image(Picture::Logo, png(100)) && image(Picture::Cover, b"RIFF1234WEBPVP8 ".to_vec()));
        assert!(!image(Picture::Logo, b"<svg onload='alert(1)'/>".to_vec()) && !image(Picture::Logo, vec![]));
        assert!(!image(Picture::Logo, png(400 * 1024)) && image(Picture::Cover, png(400 * 1024)));
    }
}
