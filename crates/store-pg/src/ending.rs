use std::collections::BTreeMap;
use std::time::Duration;

use app::Error;
use app::ending::{EndingStore, Found, Kind, Look, Note, Outcome, Owner, Reader, Seen};
use sqlx::Row;
use uuid::Uuid;

use crate::billing::{best_term, term};
use crate::{PgStore, booking::lang, hide, text, turns::step_into};

impl EndingStore for PgStore {
    async fn looks_due(&self, most: i64) -> Result<Vec<Look>, Error> {
        let rows = sqlx::query("select id, owner_id, team, failures from plan_look where due_at <= now() order by due_at limit $1").bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        let mut all = BTreeMap::<Uuid, Look>::new();
        for row in &rows {
            let owner = Owner { id: row.get(1), team: row.get(2) };
            let look = all.entry(owner.id).or_insert_with(|| Look { owner, jobs: vec![], failures: 0 });
            look.jobs.push(row.get(0));
            look.failures = look.failures.max(row.get(3));
        }
        Ok(all.into_values().collect())
    }

    async fn state_of(&self, Owner { id, team }: Owner) -> Result<Option<Found>, Error> {
        let mut tx = self.begin(if team { Uuid::nil() } else { id }, if team { id } else { Uuid::nil() }).await?;
        let seen = sqlx::query("select paid, failed, told from plan_seen where owner_id = $1").bind(id).fetch_optional(&mut *tx).await.map_err(hide)?;
        let seen = seen.map_or(Seen::default(), |row| Seen { paid: row.get(0), failed: row.get(1), told: row.get(2) });
        if team {
            let Some(row) = sqlx::query("select exists (select 1 from team_offer where workspace_id = $1 and (offer ->> 'active')::boolean) from workspace where id = $1").bind(id).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
            let readers = sqlx::query("select user_id from membership where workspace_id = $1 and role = 'admin'").bind(id).fetch_all(&mut *tx).await.map_err(hide)?;
            return Ok(Some(Found { workspace: id, term: term(&mut tx, id).await?, seen, readers: readers.iter().map(|row| row.get(0)).collect(), offers: row.get(0) }));
        }
        let own = sqlx::query("select workspace_id from membership where user_id = $1 and not team order by workspace_id limit 1").bind(id);
        let Some(row) = own.fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let workspace: Uuid = row.get(0);
        step_into(&mut tx, workspace).await?;
        Ok(Some(Found { workspace, term: best_term(&mut tx, id, workspace).await?, seen, readers: vec![id], offers: false }))
    }

    async fn looked(&self, Look { owner, jobs, .. }: &Look, outcome: Option<&Outcome>, readers: &[Uuid]) -> Result<(), Error> {
        let mut tx = self.pool.begin().await.map_err(hide)?;
        // Those for later were planned with what was known before.
        sqlx::query("delete from plan_look where id = any($1) or owner_id = $2 and failures = 0 and due_at > now()").bind(jobs).bind(owner.id).execute(&mut *tx).await.map_err(hide)?;
        match outcome {
            None => {
                sqlx::query("delete from plan_seen where owner_id = $1").bind(owner.id).execute(&mut *tx).await.map_err(hide)?;
            }
            Some(Outcome { seen, note, again }) => {
                let keep = sqlx::query("insert into plan_seen (owner_id, paid, failed, told) values ($1, $2, $3, $4) on conflict (owner_id) do update set paid = excluded.paid, failed = excluded.failed, told = excluded.told");
                keep.bind(owner.id).bind(seen.paid).bind(seen.failed).bind(seen.told).execute(&mut *tx).await.map_err(hide)?;
                if let Some(again) = again {
                    sqlx::query("insert into plan_look (owner_id, team, due_at) values ($1, $2, $3)").bind(owner.id).bind(owner.team).bind(again).execute(&mut *tx).await.map_err(hide)?;
                }
                if let Some(note) = note {
                    let until = if let Kind::Soon(until) = note { Some(*until) } else { None };
                    let add = sqlx::query("insert into plan_note (owner_id, team, reader_id, until) select $1, $2, reader, $4 from unnest($3::uuid[]) as reader");
                    add.bind(owner.id).bind(owner.team).bind(readers).bind(until).execute(&mut *tx).await.map_err(hide)?;
                }
            }
        }
        tx.commit().await.map_err(hide)
    }

    async fn look_later(&self, look: &Look, pause: Duration) -> Result<(), Error> {
        let later = sqlx::query("update plan_look set due_at = now() + $2 * interval '1 second', failures = failures + 1 where id = any($1)");
        later.bind(&look.jobs).bind(pause.as_secs() as i32).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn forget_looks(&self) -> Result<(), Error> {
        sqlx::query("delete from plan_look").execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn notes_due(&self, lease: Duration, most: i64) -> Result<Vec<Note>, Error> {
        let take = sqlx::query(
            "update plan_note n set due_at = now() + $1 * interval '1 second' from (select id from plan_note where due_at <= now() order by due_at limit $2 for update skip locked) d
             where n.id = d.id returning n.id, n.owner_id, n.team, n.reader_id, n.until, n.failures",
        );
        let rows = take.bind(lease.as_secs() as i32).bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        let kind = |row: &sqlx::postgres::PgRow| row.get::<Option<_>, _>(4).map_or(Kind::Over, Kind::Soon);
        Ok(rows.iter().map(|row| Note { id: row.get(0), owner: Owner { id: row.get(1), team: row.get(2) }, reader: row.get(3), kind: kind(row), failures: row.get(5) }).collect())
    }

    async fn reader(&self, note: &Note) -> Result<Option<Reader>, Error> {
        let mut tx = self.begin(note.reader, if note.owner.team { note.owner.id } else { Uuid::nil() }).await?;
        let find = sqlx::query(
            "select u.email, coalesce(u.lang, 'de') as lang, coalesce(w.name, '') as name, not $3 or m.role = 'admin' as concerned
             from app_user u left join workspace w on $3 and w.id = $2 left join membership m on $3 and m.workspace_id = $2 and m.user_id = u.id where u.id = $1 and u.email is not null",
        );
        let Some(row) = find.bind(note.reader).bind(note.owner.id).bind(note.owner.team).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        Ok(Some(Reader { email: text(&row, "email").map_err(hide)?, lang: lang(row.get("lang")), name: text(&row, "name").map_err(hide)?, concerned: row.get::<Option<bool>, _>("concerned").unwrap_or(false) }))
    }

    async fn note_done(&self, note: &Note) -> Result<(), Error> {
        sqlx::query("delete from plan_note where id = $1").bind(note.id).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn note_later(&self, note: &Note, pause: Duration) -> Result<(), Error> {
        let later = sqlx::query("update plan_note set due_at = now() + $2 * interval '1 second', failures = failures + 1 where id = $1");
        later.bind(note.id).bind(pause.as_secs() as i32).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn without_plans(&self) -> Result<Option<Vec<Uuid>>, Error> {
        if sqlx::query("select 1 from plan_start limit 1").fetch_optional(&self.pool).await.map_err(hide)?.is_some() {
            return Ok(None);
        }
        let rows = sqlx::query("select id from app_user").fetch_all(&self.pool).await.map_err(hide)?;
        Ok(Some(rows.iter().map(|row| row.get(0)).collect()))
    }

    async fn give_trial(&self, user: Uuid, days: i32) -> Result<(), Error> {
        let mut tx = self.begin(user, Uuid::nil()).await?;
        let all = sqlx::query("select m.workspace_id from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and m.role = 'admin' and w.plan = 'personal' order by m.workspace_id");
        for row in all.bind(user).fetch_all(&mut *tx).await.map_err(hide)? {
            let workspace: Uuid = row.get(0);
            step_into(&mut tx, workspace).await?;
            let start = sqlx::query("insert into billing (workspace_id, trial_until) values ($1, now() + $2 * interval '1 day') on conflict (workspace_id) do update set trial_until = excluded.trial_until where billing.trial_until is null");
            start.bind(workspace).bind(days).execute(&mut *tx).await.map_err(hide)?;
        }
        sqlx::query("update app_user set tried_at = now() where id = $1 and tried_at is null").bind(user).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn plans_started(&self) -> Result<(), Error> {
        sqlx::query("insert into plan_start default values").execute(&self.pool).await.map(drop).map_err(hide)
    }
}
