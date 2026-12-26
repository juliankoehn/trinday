use std::collections::BTreeMap;
use std::time::Duration;

use app::Error;
use app::billing::{Account, BillingStore, Bought, Due, Payer, State, Subscription};
use app::ending::Term;
use chrono::{DateTime, Utc};
use domain::{Interval, Plan};
use sqlx::Row;
use uuid::Uuid;

use crate::{PgStore, Tx, hide};

/// What a workspace may use by itself: given, tried or paid.
pub(crate) async fn term(tx: &mut Tx, workspace: Uuid) -> Result<Term, Error> {
    let find = sqlx::query(
        "select w.plan, w.kind, t.until, coalesce(b.paid_until > now(), false) as paid, coalesce(b.subscription is not null and not b.ending and not b.failed, false) as goes_on, coalesce(b.failed and b.paid_until = t.until, false) as failed
         from workspace w left join billing b on b.workspace_id = w.id left join lateral (select greatest(b.trial_until, b.paid_until) as until) t on true where w.id = $1",
    );
    let row = find.bind(workspace).fetch_optional(&mut **tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
    let given = match row.get::<&str, _>("plan") {
        "personal" => Plan::Personal,
        "pro" => Plan::Pro,
        "team" => Plan::Team,
        _ => return Err(Error::Storage("unknown plan")),
    };
    let sold = if row.get::<&str, _>("kind") == "team" { Plan::Team } else { Plan::Pro };
    let until: Option<DateTime<Utc>> = row.get("until");
    let own = match until.filter(|until| *until > Utc::now()) {
        None => Term::FREE,
        Some(_) if row.get("paid") && row.get("goes_on") => Term { plan: sold, until: None, failed: false },
        until => Term { plan: sold, until, failed: row.get("failed") },
    };
    Ok(Term::best([Term { plan: given, until: None, failed: false }, own]))
}

/// The best of what the user has and what their teams have. `tx` has to be with their own workspace.
pub(crate) async fn best_term(tx: &mut Tx, user: Uuid, workspace: Uuid) -> Result<Term, Error> {
    let mut all = vec![term(tx, workspace).await?];
    let teams = sqlx::query("select w.id from membership m join workspace w on w.id = m.workspace_id where m.user_id = $1 and w.kind = 'team'").bind(user);
    for row in teams.fetch_all(&mut **tx).await.map_err(hide)? {
        all.push(term(tx, row.get(0)).await?);
    }
    Ok(Term::best(all))
}

impl BillingStore for PgStore {
    async fn team_term(&self, team: Uuid) -> Result<Term, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        term(&mut tx, team).await
    }

    async fn account(&self, payer: Payer) -> Result<Option<Account>, Error> {
        let ws = payer.workspace_id();
        let mut tx = self.begin(payer.user_id(), ws).await?;
        let find = sqlx::query(
            "select w.kind = 'team' as team, w.plan <> 'personal' as given, b.trial_until, b.customer, b.subscription is not null as bought, b.yearly, b.seats, b.period_end, b.ending, b.failed,
               (select count(*) from membership where workspace_id = $1) as people, exists (select 1 from app_user where id = $2 and tried_at is not null) as tried
             from workspace w left join billing b on b.workspace_id = w.id where w.id = $1",
        );
        let Some(row) = find.bind(ws).bind(payer.user_id()).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let bought = row.get::<bool, _>("bought").then(|| Bought {
            interval: if row.get("yearly") { Interval::Year } else { Interval::Month },
            seats: row.get("seats"),
            until: row.get("period_end"),
            ending: row.get("ending"),
            failed: row.get("failed"),
        });
        Ok(Some(Account { team: row.get("team"), plan: term(&mut tx, ws).await?.plan, given: row.get("given"), trial_until: row.get("trial_until"), tried: row.get("tried"), customer: row.get("customer"), bought, people: row.get("people") }))
    }

    async fn start_trial(&self, payer: Payer, days: i32) -> Result<(), Error> {
        let mut tx = self.begin(payer.user_id(), payer.workspace_id()).await?;
        let first = sqlx::query("update app_user set tried_at = now() where id = $1 and tried_at is null").bind(payer.user_id()).execute(&mut *tx).await.map_err(hide)?;
        let start = sqlx::query("insert into billing (workspace_id, trial_until) values ($1, now() + $2 * interval '1 day') on conflict (workspace_id) do update set trial_until = excluded.trial_until where billing.trial_until is null");
        let start = start.bind(payer.workspace_id()).bind(days).execute(&mut *tx).await.map_err(hide)?;
        if (first.rows_affected(), start.rows_affected()) != (1, 1) {
            return Err(Error::Stale);
        }
        tx.commit().await.map_err(hide)
    }

    async fn keep_customer(&self, payer: Payer, customer: &str) -> Result<(), Error> {
        let mut tx = self.begin(payer.user_id(), payer.workspace_id()).await?;
        let keep = sqlx::query("insert into billing (workspace_id, customer) values ($1, $2) on conflict (workspace_id) do update set customer = excluded.customer");
        keep.bind(payer.workspace_id()).bind(customer).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn keep_subscription(&self, payer: Payer, subscription: Option<&Subscription>, again: Option<DateTime<Utc>>) -> Result<(), Error> {
        let ws = payer.workspace_id();
        let mut tx = self.begin(payer.user_id(), ws).await?;
        let known = sqlx::query_scalar::<_, Option<DateTime<Utc>>>("select late_since from billing where workspace_id = $1 for update").bind(ws).fetch_optional(&mut *tx).await.map_err(hide)?.flatten();
        let late_since = subscription.filter(|one| one.state != State::Paid).map(|one| known.unwrap_or(one.start));
        let keep = sqlx::query("update billing set subscription = $2, yearly = $3, seats = $4, period_end = $5, ending = $6, failed = $7, paid_until = $8, late_since = $9 where workspace_id = $1");
        let keep = keep
            .bind(ws)
            .bind(subscription.map(|one| &one.id))
            .bind(subscription.is_some_and(|one| one.interval == Interval::Year))
            .bind(subscription.map_or(0, |one| one.seats))
            .bind(subscription.map(|one| one.end))
            .bind(subscription.is_some_and(|one| one.ending))
            .bind(subscription.is_some_and(|one| one.state != State::Paid))
            .bind(subscription.and_then(|one| one.good_until(late_since)))
            .bind(late_since);
        keep.execute(&mut *tx).await.map_err(hide)?;
        if let Some(again) = again {
            // Those for later were for the same question. Without a plan they may still wait for a payment.
            sqlx::query("delete from billing_job where workspace_id = $1 and due_at > now()").bind(ws).execute(&mut *tx).await.map_err(hide)?;
            sqlx::query("insert into billing_job (workspace_id, due_at) values ($1, $2)").bind(ws).bind(again).execute(&mut *tx).await.map_err(hide)?;
        }
        tx.commit().await.map_err(hide)
    }

    async fn expect_payment(&self, payer: Payer) -> Result<(), Error> {
        let ws = payer.workspace_id();
        let mut tx = self.begin(payer.user_id(), ws).await?;
        sqlx::query("delete from billing_job where workspace_id = $1 and due_at > now()").bind(ws).execute(&mut *tx).await.map_err(hide)?;
        // The page can be paid on for a day.
        let add = sqlx::query("insert into billing_job (workspace_id, due_at) select $1, now() + pause from unnest(array[interval '10 minutes', interval '1 hour', interval '25 hours']) as pause");
        add.bind(ws).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn compare_customer(&self, customer: &str) -> Result<bool, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.customer', $1, true)").bind(customer).execute(&mut *tx).await.map_err(hide)?;
        let add = sqlx::query("insert into billing_job (workspace_id) select workspace_id from billing where customer = $1").bind(customer).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)?;
        Ok(add.rows_affected() > 0)
    }

    async fn billing_due(&self, most: i64) -> Result<Vec<Due>, Error> {
        let rows = sqlx::query("select id, workspace_id, failures from billing_job where due_at <= now() order by due_at limit $1").bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        let mut all = BTreeMap::<Uuid, Due>::new();
        for row in &rows {
            let workspace = row.get(1);
            let due = all.entry(workspace).or_insert_with(|| Due { workspace, jobs: vec![], failures: 0 });
            due.jobs.push(row.get(0));
            due.failures = due.failures.max(row.get(2));
        }
        Ok(all.into_values().collect())
    }

    async fn billing_done(&self, due: &Due, pause: Option<Duration>) -> Result<(), Error> {
        // Only what was seen. Whatever came meanwhile stays due.
        let done = match pause {
            None => sqlx::query("delete from billing_job where id = any($1)").bind(&due.jobs),
            Some(pause) => sqlx::query("update billing_job set due_at = now() + $2 * interval '1 second', failures = failures + 1 where id = any($1)").bind(&due.jobs).bind(pause.as_secs() as i32),
        };
        done.execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn customers_to_forget(&self, most: i64) -> Result<Vec<(String, i32)>, Error> {
        let rows = sqlx::query("select customer, failures from billing_ending where due_at <= now() order by due_at limit $1").bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    async fn forget_later(&self, customer: &str) -> Result<(), Error> {
        sqlx::query("insert into billing_ending (customer) values ($1) on conflict do nothing").bind(customer).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn customer_forgotten(&self, customer: &str, pause: Option<Duration>) -> Result<(), Error> {
        let done = match pause {
            None => sqlx::query("delete from billing_ending where customer = $1").bind(customer),
            Some(pause) => sqlx::query("update billing_ending set due_at = now() + $2 * interval '1 second', failures = failures + 1 where customer = $1").bind(customer).bind(pause.as_secs() as i32),
        };
        done.execute(&self.pool).await.map(drop).map_err(hide)
    }
}
