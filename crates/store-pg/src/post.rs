use std::time::Duration;

use app::Error;
use app::booking::{By, Visit};
use app::post::{Draft, Heard, Job, PostStore, Told};
use chrono::{DateTime, Utc};
use domain::{Answer, Offer, Text, When, moments};
use sqlx::Row;
use sqlx::types::Json;
use uuid::Uuid;

use crate::booking::{BOOKING, heard, lang, to_booking};
use crate::turns::{face_from, sender_from, shared_offer};
use crate::vault::open;
use crate::{PgStore, Tx, hide, text};

impl PostStore for PgStore {
    async fn letters_due(&self, lease: Duration, most: i64) -> Result<Vec<Job>, Error> {
        let take = sqlx::query(
            "update booking_job j set due_at = now() + $1 * interval '1 second' from (
               select workspace_id, booking_id from booking_job where due_at <= now() order by due_at limit $2 for update skip locked
             ) d where j.workspace_id = d.workspace_id and j.booking_id = d.booking_id returning j.user_id, j.workspace_id, j.booking_id, j.due_at, j.failures, j.remind_at",
        );
        let rows = take.bind(lease.as_secs() as i32).bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Job { visit: Visit::to(row.get(0), row.get(1)), booking: row.get(2), until: row.get(3), failures: row.get(4), remind_at: row.get(5) }).collect())
    }

    async fn unaligned(&self, most: i64) -> Result<Vec<Job>, Error> {
        let find = sqlx::query("select user_id, workspace_id, booking_id, due_at, failures, remind_at from booking_job where due_at <= now() and aligned_at is distinct from due_at order by due_at limit $1");
        let rows = find.bind(most).fetch_all(&self.pool).await.map_err(hide)?;
        Ok(rows.iter().map(|row| Job { visit: Visit::to(row.get(0), row.get(1)), booking: row.get(2), until: row.get(3), failures: row.get(4), remind_at: row.get(5) }).collect())
    }

    async fn aligned(&self, job: &Job) -> Result<(), Error> {
        let note = sqlx::query("update booking_job set aligned_at = due_at where workspace_id = $1 and booking_id = $2 and due_at = $3");
        note.bind(job.visit.workspace_id()).bind(job.booking).bind(job.until).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn draft(&self, visit: Visit, booking: Uuid) -> Result<Option<Draft>, Error> {
        let ws = visit.workspace_id();
        let mut tx = self.begin(visit.user_id(), ws).await?;
        let find = format!(
            "select {BOOKING}, b.secret, b.told, b.host_told, b.sequence, b.unsaid, b.by_guest, b.by_team, b.note_of, b.team_offer_id, o.offer, coalesce(e.location, '') as location, e.time as held, coalesce(p.name, '') as host, coalesce(p.notify, true) as notify, p.lang, u.email,
               coalesce(s.tz, (select h.tz from team_seat t join booking_schedule h on h.workspace_id = t.workspace_id and h.id = t.schedule_id where t.workspace_id = $1 and t.team_id = b.team_id), (select tz from booking_schedule where workspace_id = $1 order by created_at, id limit 1), 'UTC') as host_tz
             from booking b left join booking_page p on p.workspace_id = b.workspace_id join app_user u on u.id = coalesce(b.user_id, p.user_id)
               left join event e on e.workspace_id = b.workspace_id and e.id = b.event_id
               left join booking_offer o on o.workspace_id = b.workspace_id and o.id = b.offer_id
               left join booking_schedule s on s.workspace_id = b.workspace_id and s.id = o.schedule_id
             where b.workspace_id = $1 and b.id = $2"
        );
        let Some(row) = sqlx::query(sqlx::AssertSqlSafe(find)).bind(ws).bind(booking).fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(None) };
        let key = match row.get::<Option<Vec<u8>>, _>("secret") {
            Some(secret) => open(&self.user_key(&mut tx, visit.user_id()).await?, booking.as_bytes(), &secret).and_then(|key| String::from_utf8(key).ok()),
            None => None,
        };
        let own = to_booking(&row).map_err(hide)?;
        let team = match own.team_id {
            Some(team) => face_from(&mut tx, ws, team, visit.user_id()).await?,
            None => None,
        };
        let shared: Option<Uuid> = row.get("team_offer_id");
        let offer = match (own.team_id, shared) {
            (Some(team), Some(id)) => shared_offer(&mut tx, ws, team, id).await?,
            _ => row.get::<Option<Json<Offer>>, _>("offer").map(|offer| offer.0),
        };
        let page: Option<String> = row.get("lang");
        let sender = match own.team_id.or(row.get("note_of")) {
            Some(team) => sender_from(&mut tx, ws, team).await?,
            None => None,
        };
        let (sender, spoken) = sender.unzip();
        let host_lang = lang(page.or(spoken.flatten()).as_deref().unwrap_or("en"));
        let (host, with) = match team {
            Some(face) => (face.name, Some(face.person)),
            None if own.team_id.is_some() => (sender.unwrap_or_else(|| own.host_name.clone()), None),
            None => (text(&row, "host").map_err(hide)?, None),
        };
        let in_calendar = match row.get::<Option<Json<When>>, _>("held").map(|held| held.0) {
            Some(held @ When::Timed { .. }) => moments(&held) == Some((own.start, own.end)),
            Some(When::AllDay { .. }) => true,
            None => false,
        };
        let told = |name| row.get::<Option<Json<Told>>, _>(name).map(|told| told.0);
        Ok(Some(Draft {
            booking: own,
            held_place: text(&row, "location").map_err(hide)?,
            // Unless the user wrote another one since, a stranger did.
            location: text(&row, "location").map_err(hide).map(|location| if row.get("place_by_guest") && location.expose() == row.get::<&str, _>("place") { "".into() } else { location })?,
            key,
            told: told("told"),
            host_told: told("host_told"),
            sequence: row.get("sequence"),
            unsaid: text(&row, "unsaid").map_err(hide)?,
            companions: heard(&row).map_err(hide)?,
            by: if row.get("by_guest") { By::Guest } else if row.get("by_team") { By::Team } else { By::Host },
            host,
            with,
            beside: vec![],
            in_calendar,
            goes_on: false,
            host_tz: row.get("host_tz"),
            host_lang,
            reminders: offer.map(|offer| (offer.reminders, offer.reminder_text)),
            host_email: row.get::<Option<&str>, _>("email").filter(|_| row.get("notify")).map(Into::into),
        }))
    }

    async fn told_guest(&self, visit: Visit, booking: Uuid, told: &Told, sequence: i32, arrived: bool) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        // They answer to what they were told, so an older answer no longer counts.
        let note = sqlx::query("update booking set told = $3, sequence = $4, undelivered = not $5, answer = null where workspace_id = $1 and id = $2");
        note.bind(visit.workspace_id()).bind(booking).bind(Json(told)).bind(sequence).bind(arrived).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn told_companion(&self, visit: Visit, booking: Uuid, heard: &Heard) -> Result<(), Error> {
        self.change_companions(visit, booking, |all| {
            all.retain(|one| one.email != heard.email);
            all.push(heard.clone());
        })
        .await
    }

    async fn companion_reminded(&self, visit: Visit, booking: Uuid, email: &Text, at: DateTime<Utc>, done: bool) -> Result<(), Error> {
        self.change_companions(visit, booking, |all| {
            for one in all.iter_mut().filter(|one| one.email == *email) {
                if done { (one.reminded, one.missed) = (Some(at), None) } else { one.missed = Some(at) }
            }
        })
        .await
    }

    async fn companion_answered(&self, visit: Visit, booking: Uuid, email: &Text, answer: Option<Answer>) -> Result<(), Error> {
        self.change_companions(visit, booking, |all| {
            for one in all.iter_mut().filter(|one| one.email == *email) {
                (one.undelivered, one.answer) = (answer.is_none(), answer);
            }
        })
        .await
    }

    async fn told_host(&self, visit: Visit, booking: Uuid, told: &Told) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let note = sqlx::query("update booking set host_told = $3 where workspace_id = $1 and id = $2");
        note.bind(visit.workspace_id()).bind(booking).bind(Json(told)).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn letter_done(&self, job: &Job) -> Result<(), Error> {
        let wait = sqlx::query("update booking_job set due_at = remind_at, failures = 0 where workspace_id = $1 and booking_id = $2 and due_at = $3 and (remind_at > now() or remind_at <> $4 or $4 is null and remind_at is not null)");
        // One that was only planned just now is not lost, even when its time came meanwhile.
        if wait.bind(job.visit.workspace_id()).bind(job.booking).bind(job.until).bind(job.remind_at).execute(&self.pool).await.map_err(hide)?.rows_affected() > 0 {
            return Ok(());
        }
        let done = sqlx::query("delete from booking_job where workspace_id = $1 and booking_id = $2 and due_at = $3");
        done.bind(job.visit.workspace_id()).bind(job.booking).bind(job.until).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn remind_guest_at(&self, job: &Job, at: Option<DateTime<Utc>>) -> Result<(), Error> {
        let note = sqlx::query("update booking_job set remind_at = $3 where workspace_id = $1 and booking_id = $2");
        note.bind(job.visit.workspace_id()).bind(job.booking).bind(at).execute(&self.pool).await.map(drop).map_err(hide)
    }

    /// A reminder does not wait for the trouble with another mail.
    async fn letter_later(&self, job: &Job, pause: Duration) -> Result<(), Error> {
        let later = sqlx::query("update booking_job set due_at = least(now() + $4 * interval '1 second', case when remind_at > now() then remind_at end), failures = failures + 1 where workspace_id = $1 and booking_id = $2 and due_at = $3");
        later.bind(job.visit.workspace_id()).bind(job.booking).bind(job.until).bind(pause.as_secs() as i32).execute(&self.pool).await.map(drop).map_err(hide)
    }

    async fn visit_about(&self, booking: Uuid) -> Result<Option<Visit>, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.answered', $1, true)").bind(booking.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let row = sqlx::query("select workspace_id, user_id from booking where id = $1").bind(booking).fetch_optional(&mut *tx).await.map_err(hide)?;
        let Some((ws, user)) = row.map(|row| (row.get::<Uuid, _>(0), row.get::<Option<Uuid>, _>(1))) else { return Ok(None) };
        if let Some(user) = user {
            return Ok(Some(Visit::to(user, ws)));
        }
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(ws.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let owner = sqlx::query("select user_id from booking_page where workspace_id = $1").bind(ws).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(owner.map(|owner| Visit::to(owner.get(0), ws)))
    }

    async fn undelivered(&self, visit: Visit, booking: Uuid) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let note = sqlx::query("update booking set undelivered = true where workspace_id = $1 and id = $2");
        note.bind(visit.workspace_id()).bind(booking).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn answered(&self, visit: Visit, booking: Uuid, answer: Answer) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let answer = match answer {
            Answer::Accepted => "accepted",
            Answer::Tentative => "tentative",
            Answer::Declined => "declined",
            Answer::Open => "open",
        };
        let note = sqlx::query("update booking set answer = $3 where workspace_id = $1 and id = $2");
        note.bind(visit.workspace_id()).bind(booking).bind(answer).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }

    async fn said(&self, visit: Visit, booking: Uuid, mail: Option<&str>, words: &str) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let note = sqlx::query(
            "update booking set said = $3, last_mail = $4, unsaid = left(case when unsaid = '' then $3 else unsaid || E'\\n\\n' || $3 end, 8000)
             where workspace_id = $1 and id = $2 and ($4 is null or last_mail is distinct from $4)",
        );
        let noted = note.bind(visit.workspace_id()).bind(booking).bind(words).bind(mail).execute(&mut *tx).await.map_err(hide)?;
        if noted.rows_affected() > 0 {
            plan(&mut tx, visit, booking).await?;
        }
        tx.commit().await.map_err(hide)
    }

    async fn remind(&self, visit: Visit, booking: Uuid) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        plan(&mut tx, visit, booking).await?;
        tx.commit().await.map_err(hide)
    }

    async fn passed_on(&self, visit: Visit, booking: Uuid, words: &str) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let note = sqlx::query("update booking set unsaid = '' where workspace_id = $1 and id = $2 and unsaid = $3");
        note.bind(visit.workspace_id()).bind(booking).bind(words).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }
}

impl PgStore {
    async fn change_companions(&self, visit: Visit, booking: Uuid, change: impl FnOnce(&mut Vec<Heard>) + Send) -> Result<(), Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let find = sqlx::query("select companions from booking where workspace_id = $1 and id = $2 for update").bind(visit.workspace_id()).bind(booking);
        // Someone else of the team can have it by now.
        let Some(row) = find.fetch_optional(&mut *tx).await.map_err(hide)? else { return Ok(()) };
        let mut all = heard(&row).map_err(hide)?;
        change(&mut all);
        let note = sqlx::query("update booking set companions = $3 where workspace_id = $1 and id = $2");
        note.bind(visit.workspace_id()).bind(booking).bind(Json(&all)).execute(&mut *tx).await.map_err(hide)?;
        tx.commit().await.map_err(hide)
    }
}

/// Mail about this booking goes out as soon as possible. The link to a video call belongs into it, but only gets some time.
pub(crate) async fn plan(tx: &mut Tx, visit: Visit, booking: Uuid) -> Result<(), Error> {
    let plan = sqlx::query(
        "insert into booking_job (workspace_id, booking_id, user_id, due_at)
         values ($1, $2, $3, now() + case when exists (select 1 from booking b join event e on e.workspace_id = $1 and e.id = b.event_id where b.workspace_id = $1 and b.id = $2 and b.status = 'accepted' and e.call is not null) then interval '2 minutes' else interval '0' end)
         on conflict (workspace_id, booking_id) do update set due_at = excluded.due_at, failures = 0",
    );
    plan.bind(visit.workspace_id()).bind(booking).bind(visit.user_id()).execute(&mut **tx).await.map(drop).map_err(hide)
}

/// The reminders of an offer changed, so its bookings plan the next one anew. Whoever was never told of their booking hears nothing now either.
/// Call it in the workspace of the offer.
pub(crate) async fn plan_reminders(tx: &mut Tx, ws: Uuid, offer: Uuid) -> Result<(), Error> {
    let plan = sqlx::query(
        "insert into booking_job (workspace_id, booking_id, user_id)
         select b.workspace_id, b.id, coalesce(b.user_id, p.user_id) from booking b left join booking_page p using (workspace_id)
         where (b.workspace_id = $1 and b.offer_id = $2 or b.team_id = $1 and b.team_offer_id = $2)
           and b.status = 'accepted' and b.gone_at is null and b.lead_id is null and b.starts_at > now() and b.told is not null and coalesce(b.user_id, p.user_id) is not null
         -- One that has something else to say plans the reminder too. If it is being sent right now, the other time makes it come back.
         on conflict (workspace_id, booking_id) do update
           set due_at = case when booking_job.due_at = booking_job.remind_at then now() else booking_job.due_at + interval '1 microsecond' end",
    );
    plan.bind(ws).bind(offer).execute(&mut **tx).await.map(drop).map_err(hide)
}
