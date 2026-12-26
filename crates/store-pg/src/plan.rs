use app::plan::{Choice, Copy, PlanStore};
use app::{Access, Error};
use domain::Offer;
use sqlx::Row;
use uuid::Uuid;

use crate::{PgStore, booking, hide};

impl PlanStore for PgStore {
    async fn choice(&self, access: Access) -> Result<Choice, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let row = sqlx::query("select offer_id, source_id, target_id from plan_choice where workspace_id = $1").bind(access.workspace_id());
        let Some(row) = row.fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(Choice::default()) };
        let pair: (Option<Uuid>, Option<Uuid>) = (row.get(1), row.get(2));
        Ok(Choice { offer: row.get(0), copy: pair.0.zip(pair.1).map(|(source, target)| Copy { source, target }) })
    }

    async fn keep(&self, access: Access, Choice { offer, copy }: Choice) -> Result<(), Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let save = sqlx::query(
            "insert into plan_choice as c (workspace_id, offer_id, source_id, target_id) values ($1, $2, $3, $4) on conflict (workspace_id) do update
             set offer_id = coalesce(excluded.offer_id, c.offer_id), source_id = coalesce(excluded.source_id, c.source_id), target_id = coalesce(excluded.target_id, c.target_id)",
        );
        let save = save.bind(access.workspace_id()).bind(offer).bind(copy.map(|copy| copy.source)).bind(copy.map(|copy| copy.target));
        save.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn offers(&self, access: Access) -> Result<Vec<Offer>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        booking::offers(&mut tx, access.workspace_id(), true).await
    }

    async fn copies(&self, access: Access) -> Result<Vec<Copy>, Error> {
        let mut tx = self.begin(access.user_id(), access.workspace_id()).await?;
        let rows = sqlx::query(
            "select m.source_id, m.target_id from mirror_source m join calendar s on s.workspace_id = $1 and s.id = m.source_id join calendar t on t.workspace_id = $1 and t.id = m.target_id
             where m.workspace_id = $1 order by s.created_at, s.id, t.created_at, t.id",
        );
        let rows = rows.bind(access.workspace_id()).fetch_all(&mut *tx).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Copy { source: row.get(0), target: row.get(1) }).collect())
    }
}
