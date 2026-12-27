use std::collections::HashSet;

use app::assistant::{Assistant, AssistantStore, Claim, Entry, Holder, Keys, Right};
use app::{Access, Error, Login, Subject};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::{PgStore, Tx, hide};

const MOST: i64 = 50;

fn rights(row: &PgRow) -> Vec<Right> {
    row.get::<Vec<String>, _>("rights").iter().filter_map(|name| Right::named(name)).collect()
}

impl PgStore {
    /// Sees the one program that this secret belongs to, and nothing else.
    async fn begin_held(&self, secret: &str) -> Result<Tx, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.assistant', $1, true)").bind(secret).execute(&mut *tx).await.map_err(hide)?;
        Ok(tx)
    }
}

/// From here on the transaction may change what is in that workspace.
async fn enter(tx: &mut Tx, workspace: Uuid) -> Result<(), Error> {
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(workspace.to_string()).execute(&mut **tx).await.map(drop).map_err(hide)
}

fn family(refresh: &str) -> &str {
    refresh.split('.').next().unwrap_or_default()
}

async fn end(mut tx: Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("delete from assistant where id = $1").bind(id).execute(&mut *tx).await.map_err(hide)?;
    tx.commit().await.map_err(hide)
}

impl AssistantStore for PgStore {
    async fn admit(&self, access: Access, entry: &Entry, code: &str) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        sqlx::query("delete from assistant where workspace_id = $1 and until < now()").bind(ws).execute(&mut *tx).await.map_err(hide)?;
        let count: i64 = sqlx::query_scalar("select count(*) from assistant where workspace_id = $1").bind(ws).fetch_one(&mut *tx).await.map_err(hide)?;
        if count >= MOST {
            return Err(Error::TooMany);
        }
        let rights: Vec<_> = entry.rights.iter().map(|right| right.name()).collect();
        let admit = sqlx::query(
            "insert into assistant (id, workspace_id, user_id, name, client, redirect, rights, proof, code, until) values ($1, $2, $3, $4, $5, $6, $7, $8, sha256(convert_to($9, 'UTF8')), now() + interval '5 minutes')",
        );
        let admit = admit.bind(Uuid::new_v4()).bind(ws).bind(access.user_id()).bind(entry.name.expose()).bind(&entry.client).bind(&entry.redirect).bind(rights).bind(&entry.proof).bind(code);
        admit.execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn assistants(&self, access: Access) -> Result<Vec<Assistant>, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let read = sqlx::query("select id, name, redirect, rights, created_at, used_at from assistant where workspace_id = $1 and refresh is not null and until > now() order by created_at, id");
        let rows = read.bind(ws).fetch_all(&mut *tx).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Assistant { id: row.get("id"), name: row.get::<&str, _>("name").into(), redirect: row.get("redirect"), rights: rights(row), created_at: row.get("created_at"), used_at: row.get("used_at") }).collect())
    }

    async fn dismiss(&self, access: Access, id: Uuid) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let gone = sqlx::query("delete from assistant where workspace_id = $1 and id = $2").bind(ws).bind(id).execute(&mut *tx).await.map_err(hide)?;
        if gone.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit().await.map_err(hide)
    }

    async fn redeem(&self, claim: &Claim<'_>, keys: &Keys) -> Result<Option<Vec<Right>>, Error> {
        let mut tx = self.begin_held(claim.code).await?;
        let read = sqlx::query(
            "select id, workspace_id, rights, client = $2 and redirect = $3 and proof = $4 and refresh is null as fits from assistant where code = sha256(convert_to($1, 'UTF8')) and until > now()",
        );
        let Some(row) = read.bind(claim.code).bind(claim.client).bind(claim.redirect).bind(claim.proof).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let id = row.get("id");
        enter(&mut tx, row.get("workspace_id")).await?;
        // A code that comes twice was seen by someone else, so what it gave away ends too.
        if row.get::<Option<bool>, _>("fits") != Some(true) {
            end(tx, id).await?;
            return Ok(None);
        }
        let give = sqlx::query(
            "update assistant set token = sha256(convert_to($2, 'UTF8')), token_until = now() + interval '1 hour', refresh = sha256(convert_to($3, 'UTF8')), family = sha256(convert_to($4, 'UTF8')),
               used_at = now(), until = now() + interval '90 days' where id = $1",
        );
        match give.bind(id).bind(&keys.token).bind(&keys.refresh).bind(family(&keys.refresh)).execute(&mut *tx).await.map_err(hide) {
            // Someone else used the same code at this moment.
            Err(Error::Stale) => return Ok(None),
            done => done?,
        };
        tx.commit().await.map_err(hide)?;
        Ok(Some(rights(&row)))
    }

    async fn turn_keys(&self, refresh: &str, client: &str) -> Result<Option<(Keys, Vec<Right>)>, Error> {
        let family = family(refresh);
        for _ in 0..3 {
            let mut tx = self.begin_held(family).await?;
            // The next ones follow from the last, so whoever asks twice gets the same.
            let read = sqlx::query(
                "select id, workspace_id, rights, client = $3 as fits, refresh = sha256(convert_to($1, 'UTF8')) as current,
                   coalesce(spent = sha256(convert_to($1, 'UTF8')) and turned_at > now() - interval '1 minute', false) as lost,
                   encode(sha256(seed || convert_to('token ' || $1, 'UTF8')), 'hex') as token, $2 || '.' || encode(sha256(seed || convert_to('refresh ' || $1, 'UTF8')), 'hex') as next
                 from assistant where family = sha256(convert_to($2, 'UTF8')) and until > now()",
            );
            let Some(row) = read.bind(refresh).bind(family).bind(client).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
            if !row.get::<bool, _>("fits") {
                return Ok(None);
            }
            let (id, keys) = (row.get("id"), Keys { token: row.get("token"), refresh: row.get("next") });
            if row.get("lost") {
                return Ok(Some((keys, rights(&row))));
            }
            enter(&mut tx, row.get("workspace_id")).await?;
            if !row.get::<bool, _>("current") {
                end(tx, id).await?;
                return Ok(None);
            }
            let turn = sqlx::query(
                "update assistant set token = sha256(convert_to($2, 'UTF8')), token_until = now() + interval '1 hour', spent = refresh, refresh = sha256(convert_to($3, 'UTF8')), turned_at = now(),
                   used_at = now(), until = now() + interval '90 days' where id = $1",
            );
            match turn.bind(id).bind(&keys.token).bind(&keys.refresh).execute(&mut *tx).await.map_err(hide) {
                // The program asked twice at the same moment.
                Err(Error::Stale) => continue,
                done => done?,
            };
            tx.commit().await.map_err(hide)?;
            return Ok(Some((keys, rights(&row))));
        }
        Err(Error::Storage("keys kept changing"))
    }

    async fn holder_of(&self, token: &str) -> Result<Option<Holder>, Error> {
        let mut tx = self.begin_held(token).await?;
        let read = sqlx::query(
            "select a.id, a.workspace_id, a.rights, extract(epoch from a.created_at)::bigint as since, coalesce(a.used_at < now() - interval '5 minutes', true) as rested, u.issuer, u.subject
             from assistant a join app_user u on u.id = a.user_id where a.token = sha256(convert_to($1, 'UTF8')) and a.token_until > now()",
        );
        let Some(row) = read.bind(token).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let (id, workspace_id): (Uuid, Uuid) = (row.get("id"), row.get("workspace_id"));
        if row.get("rested") {
            enter(&mut tx, workspace_id).await?;
            let seen = sqlx::query("update assistant set used_at = now() where id = $1").bind(id).execute(&mut *tx).await.map_err(hide);
            // Another request says the same at this moment.
            if seen.is_ok() {
                tx.commit().await.map_err(hide)?;
            }
        }
        let login = Login { subject: Subject { issuer: row.get("issuer"), subject: row.get("subject") }, issued_at: row.get("since") };
        Ok(Some(Holder { id, login, workspace_id, rights: rights(&row) }))
    }

    async fn booked(&self, access: Access) -> Result<HashSet<Uuid>, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        // The same event can be here once more, or under a new id after the account was connected anew.
        let read = sqlx::query_scalar(
            "with known as materialized (select distinct uid from booking where workspace_id = $1 and uid is not null)
             select event_id from booking where workspace_id = $1 and event_id is not null
             union select event_id from remote where workspace_id = $1 and raw is not null and exists (select 1 from known) and substring(raw from '\\nUID:([^\\r\\n]+)') in (select uid from known)",
        );
        let read = read.bind(ws);
        Ok(read.fetch_all(&mut *tx).await.map_err(hide)?.into_iter().collect())
    }

    async fn forget_assistants(&self) -> Result<(), Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.tidy', 'on', true)").execute(&mut *tx).await.map_err(hide)?;
        sqlx::query("delete from assistant where until < now()").execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }
}
