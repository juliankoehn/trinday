use app::Error;
use app::brand::{Brand, BrandStore, Change, Picture};
use sqlx::Row;
use uuid::Uuid;

use crate::{PgStore, hide};

impl BrandStore for PgStore {
    async fn brand(&self, workspace: Uuid) -> Result<Brand, Error> {
        let mut tx = self.begin(Uuid::nil(), workspace).await?;
        let read = sqlx::query("select color, plain, left(encode(sha256(logo), 'hex'), 16) as logo, left(encode(sha256(cover), 'hex'), 16) as cover from booking_brand where workspace_id = $1");
        let row = read.bind(workspace).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(row.map(|row| Brand { color: row.get("color"), plain: row.get("plain"), logo: row.get("logo"), cover: row.get("cover") }).unwrap_or_default())
    }

    async fn set_brand(&self, workspace: Uuid, change: &Change) -> Result<(), Error> {
        let mut tx = self.begin(Uuid::nil(), workspace).await?;
        let set = match change {
            Change::Style { color, plain } => {
                let set = "insert into booking_brand (workspace_id, color, plain) values ($1, $2, $3) on conflict (workspace_id) do update set color = excluded.color, plain = excluded.plain";
                sqlx::query(set).bind(workspace).bind(color).bind(plain)
            }
            Change::Picture { picture, image } => {
                let set = match picture {
                    Picture::Logo => "insert into booking_brand (workspace_id, logo) values ($1, $2) on conflict (workspace_id) do update set logo = excluded.logo",
                    Picture::Cover => "insert into booking_brand (workspace_id, cover) values ($1, $2) on conflict (workspace_id) do update set cover = excluded.cover",
                };
                sqlx::query(set).bind(workspace).bind(image)
            }
        };
        set.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn picture(&self, workspace: Uuid, picture: Picture) -> Result<Option<Vec<u8>>, Error> {
        let mut tx = self.begin(Uuid::nil(), workspace).await?;
        let read = match picture {
            Picture::Logo => "select logo from booking_brand where workspace_id = $1",
            Picture::Cover => "select cover from booking_brand where workspace_id = $1",
        };
        Ok(sqlx::query(read).bind(workspace).fetch_optional(&mut *tx).await.map_err(hide)?.and_then(|row| row.get(0)))
    }
}
