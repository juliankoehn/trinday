use app::booking::{Booking, BookingStore, By, Command, Door, Entry, Fellow, Ledger, Page, Reached, Setup, Status, Visit, first_schedule};
use app::post::Heard;
use app::sync::maker_of;
use app::{Access, Error};
use chrono::{DateTime, NaiveTime, TimeDelta, Utc};
use domain::{Answer, Call, Lang, Offer, Schedule, Visitor, When, moments};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use uuid::Uuid;

use crate::post::{plan, plan_reminders};
use crate::turns::{act_as, still_in, table};
use crate::vault::seal;
use crate::{PgStore, Tx, delete_event, hide, sync, text, to_event, write_event};

pub(crate) const BOOKING: &str = "b.id, coalesce(b.offer_id, b.team_offer_id) as offer_id, b.title, b.visitor, b.status, b.reason, b.starts_at, b.ends_at, b.event_id, b.gone_at is not null as gone, b.undelivered, b.answer, b.said, b.place, b.place_by_guest, b.call, b.answers, b.companions, b.team_id, b.host_name, b.passed_to, b.lead_id";

impl BookingStore for PgStore {
    async fn booking_setup(&self, access: Access) -> Result<Setup, Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        let email = sqlx::query("select email from app_user where id = $1").bind(access.user_id()).fetch_optional(&mut *tx).await.map_err(hide)?;
        let email = email.and_then(|row| row.get::<Option<String>, _>(0)).map(|email| email.as_str().into());
        Ok(Setup { mail: false, teams: false, email, page: page(&mut tx, ws).await?, schedules: schedules(&mut tx, ws).await?, offers: offers(&mut tx, ws, false).await?, bookings: bookings(&mut tx, ws, None).await? })
    }

    async fn set_up(&self, access: Access, command: Command) -> Result<(), Error> {
        let ws = access.workspace_id();
        let mut tx = self.begin(access.user_id(), ws).await?;
        match command {
            Command::SavePage { page, tz, hours } => {
                let save = sqlx::query(
                    "insert into booking_page (workspace_id, user_id, handle, name, ignored, notify, lang) values ($1, $2, $3, $4, $5, $6, $7)
                     on conflict (workspace_id) do update set handle = excluded.handle, name = excluded.name, ignored = excluded.ignored, notify = excluded.notify, lang = excluded.lang",
                );
                save.bind(ws).bind(access.user_id()).bind(&page.handle).bind(page.name.expose().trim()).bind(&page.ignored).bind(page.notify).bind(page.lang.as_str()).execute(&mut *tx).await.map_err(hide)?;
                if schedules(&mut tx, ws).await?.is_empty() {
                    save_schedule(&mut tx, ws, &first_schedule(&tz, &hours)).await?;
                }
            }
            Command::SaveSchedule { schedule } => save_schedule(&mut tx, ws, &schedule).await?,
            Command::DeleteSchedule { id } => {
                let used = sqlx::query("select 1 from booking_offer where workspace_id = $1 and schedule_id = $2 limit 1").bind(ws).bind(id);
                let shared = sqlx::query("select 1 from team_seat where workspace_id = $1 and schedule_id = $2 limit 1").bind(ws).bind(id);
                if used.fetch_optional(&mut *tx).await.map_err(hide)?.is_some() || shared.fetch_optional(&mut *tx).await.map_err(hide)?.is_some() {
                    return Err(Error::Invalid);
                }
                sqlx::query("delete from booking_schedule where workspace_id = $1 and id = $2").bind(ws).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::SaveOffer { offer, was } => {
                if let Some(was) = &was {
                    let stored = sqlx::query("select offer from booking_offer where workspace_id = $1 and id = $2 for update").bind(ws).bind(offer.id);
                    let same = stored.fetch_optional(&mut *tx).await.map_err(hide)?.is_some_and(|row| row.get::<Json<Offer>, _>(0).0 == **was);
                    if !same {
                        return Err(Error::Refused);
                    }
                }
                if let Some(calendar) = offer.calendar_id {
                    let known = sqlx::query("select read_only from calendar where workspace_id = $1 and id = $2").bind(ws).bind(calendar);
                    if known.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?.get::<bool, _>(0) && offer.active {
                        return Err(Error::Invalid);
                    }
                }
                let makers: Vec<&str> = offer.places.iter().filter_map(|place| place.kind.call()).map(maker_of).collect();
                if offer.active && !makers.is_empty() {
                    let provider = sqlx::query("select n.provider from calendar c join connection n on n.workspace_id = c.workspace_id and n.id = c.connection_id where c.workspace_id = $1 and c.id = $2 and c.calls");
                    let provider = provider.bind(ws).bind(offer.calendar_id).fetch_optional(&mut *tx).await.map_err(hide)?;
                    // Another calendar never gets a link.
                    if !provider.is_some_and(|row| makers.iter().all(|maker| *maker == row.get::<&str, _>(0))) {
                        return Err(Error::Invalid);
                    }
                }
                let before = sqlx::query("select offer from booking_offer where workspace_id = $1 and id = $2").bind(ws).bind(offer.id).fetch_optional(&mut *tx).await.map_err(hide)?;
                let reminds_anew = before.is_some_and(|row| row.get::<Json<Offer>, _>(0).0.reminders != offer.reminders);
                let save = sqlx::query(
                    "insert into booking_offer (workspace_id, id, slug, offer, schedule_id, calendar_id) values ($1, $2, $3, $4, $5, $6)
                     on conflict (workspace_id, id) do update set slug = excluded.slug, offer = excluded.offer, schedule_id = excluded.schedule_id, calendar_id = excluded.calendar_id",
                );
                save.bind(ws).bind(offer.id).bind(&offer.slug).bind(Json(&offer)).bind(offer.schedule_id).bind(offer.calendar_id).execute(&mut *tx).await.map_err(hide)?;
                if reminds_anew {
                    plan_reminders(&mut tx, ws, offer.id).await?;
                }
            }
            Command::DeleteOffer { id } => {
                sqlx::query("delete from booking_offer where workspace_id = $1 and id = $2").bind(ws).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::Accept { .. } | Command::Decline { .. } | Command::Cancel { .. } => return Err(Error::Invalid),
        }
        tx.commit().await.map_err(hide)
    }

    async fn visit(&self, handle: &str) -> Result<Option<Door>, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.handle', $1, true)").bind(handle).execute(&mut *tx).await.map_err(hide)?;
        let row = sqlx::query("select user_id, workspace_id from booking_page where handle = $1").bind(handle).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(row.map(|row| match row.get(0) {
            Some(user) => Door::Person(Visit::to(user, row.get(1))),
            None => Door::Team(row.get(1)),
        }))
    }

    async fn visit_with(&self, key: &str) -> Result<Option<(Visit, Uuid)>, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.booking', $1, true)").bind(key).execute(&mut *tx).await.map_err(hide)?;
        let row = sqlx::query("select workspace_id, id, user_id from booking where key = sha256(convert_to($1, 'UTF8'))").bind(key).fetch_optional(&mut *tx).await.map_err(hide)?;
        let Some(row) = row else { return Ok(None) };
        let (ws, id): (Uuid, Uuid) = (row.get(0), row.get(1));
        if let Some(user) = row.get(2) {
            return Ok(Some((Visit::to(user, ws), id)));
        }
        sqlx::query("select set_config('app.workspace_id', $1, true)").bind(ws.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let owner = sqlx::query("select user_id from booking_page where workspace_id = $1").bind(ws).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(owner.map(|owner| (Visit::to(owner.get(0), ws), id)))
    }

    async fn ledger(&self, visit: Visit, now: DateTime<Utc>, all: bool) -> Result<Ledger, Error> {
        let ws = visit.workspace_id();
        let mut tx = self.begin(visit.user_id(), ws).await?;
        // Someone can only be booked with their team.
        let page = page(&mut tx, ws).await?.unwrap_or_else(|| Page { handle: String::new(), name: "".into(), ignored: vec![], notify: true, lang: Lang::default() });
        // All of this week, for the limits.
        let bookings = bookings(&mut tx, ws, Some(now - TimeDelta::days(9))).await?;
        let own: Vec<Uuid> = bookings.iter().filter_map(|booking| booking.event_id).collect();
        let query = format!("select {} from event e where e.workspace_id = $1 and (e.id = any($3) or $4 and not e.calendar_id = any($2) and (e.rule is not null or e.time ->> 'end' >= $5)) order by e.id", sync::EVENT);
        let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(ws).bind(&page.ignored).bind(own).bind(all).bind((now - TimeDelta::days(3)).format("%Y-%m-%d").to_string()).fetch_all(&mut *tx).await.map_err(hide)?;
        let events = rows.iter().map(to_event).collect::<Result<_, _>>().map_err(hide)?;
        let mut hours = schedules(&mut tx, ws).await?;
        let (seats, shared, common) = table(&mut tx, ws, visit.user_id()).await?;
        hours.extend(common);
        Ok(Ledger { seats, shared, page, schedules: hours, offers: offers(&mut tx, ws, true).await?, bookings, events, paused: Default::default() })
    }

    async fn booking(&self, visit: Visit, id: Uuid) -> Result<Option<Booking>, Error> {
        let mut tx = self.begin(visit.user_id(), visit.workspace_id()).await?;
        let query = format!("select {BOOKING} from booking b where b.workspace_id = $1 and b.id = $2");
        let row = sqlx::query(sqlx::AssertSqlSafe(query)).bind(visit.workspace_id()).bind(id).fetch_optional(&mut *tx).await.map_err(hide)?;
        row.as_ref().map(to_booking).transpose().map_err(hide)
    }

    async fn enter(&self, entries: &[(Visit, Entry<'_>)]) -> Result<(), Error> {
        let Some((first, _)) = entries.first() else { return Ok(()) };
        let mut tx = self.begin(first.user_id(), first.workspace_id()).await?;
        for (visit, entry) in entries {
            act_as(&mut tx, *visit).await?;
            self.write_booking(&mut tx, *visit, entry).await?;
        }
        tx.commit().await.map_err(hide)
    }

    async fn party(&self, lead: Uuid) -> Result<Vec<Fellow>, Error> {
        let mut tx = self.begin(Uuid::nil(), Uuid::nil()).await?;
        sqlx::query("select set_config('app.lead', $1, true)").bind(lead.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let rows = sqlx::query("select id, user_id, workspace_id, host_name from booking where lead_id = $1 and (status = 'pending' or status = 'accepted' and gone_at is null) order by given_at, id");
        let rows = rows.bind(lead).fetch_all(&mut *tx).await.map_err(hide)?;
        rows.iter().map(|row| Ok(Fellow { id: row.get(0), visit: Visit::to(row.get(1), row.get(2)), name: text(row, "host_name").map_err(hide)? })).collect()
    }
}

impl PgStore {
    async fn write_booking(&self, tx: &mut Tx, visit: Visit, Entry { booking, key, event, gone, by }: &Entry<'_>) -> Result<(), Error> {
        let (ws, by) = (visit.workspace_id(), *by);
        let status = status_word(booking.status);
        if key.is_some() {
            still_in(tx, booking, visit).await?;
        }
        let write = if key.is_some() {
            "insert into booking (workspace_id, id, status, reason, starts_at, ends_at, event_id, offer_id, title, visitor, by_guest, key, secret, place, place_by_guest, answers, call, team_id, team_offer_id, user_id, host_name, by_team, lead_id, given_at) values ($1, $2, $3, $4, $5, $6, $7, $10, $11, $12, $8, sha256(convert_to($13, 'UTF8')), $14, $15, $16, $17, $18, $19, $20, $21, $22, $9, $23, clock_timestamp())"
        } else {
            // Whom the guest brings is no change of the appointment, so whoever made the last one stays.
            "update booking set status = $3, reason = $4, starts_at = $5, ends_at = $6, event_id = $7,
               by_guest = case when visitor->'companions' is distinct from $11::jsonb->'companions' and (status, starts_at, ends_at) = ($3, $5, $6) then by_guest else $8 end,
               by_team = case when visitor->'companions' is distinct from $11::jsonb->'companions' and (status, starts_at, ends_at) = ($3, $5, $6) then by_team else $9 end, passed_to = $10, visitor = $11, gone_at = null, uid = case when event_id = $7 then uid end where workspace_id = $1 and id = $2"
        };
        let mut query = sqlx::query(write).bind(ws).bind(booking.id).bind(status).bind(booking.reason.expose()).bind(booking.start).bind(booking.end).bind(booking.event_id).bind(by == By::Guest).bind(by == By::Team);
        if key.is_none() {
            query = query.bind(booking.passed_to.expose()).bind(Json(&booking.visitor));
        }
        if let Some(key) = key {
            let secret = seal(&self.user_key(tx, visit.user_id()).await?, booking.id.as_bytes(), key.as_bytes())?;
            let (own, shared) = if booking.team_id.is_some() { (None, booking.offer_id) } else { (booking.offer_id, None) };
            query = query.bind(own).bind(booking.title.expose()).bind(Json(&booking.visitor)).bind(key).bind(secret).bind(booking.place.expose()).bind(booking.place_by_guest).bind(Json(&booking.answers)).bind(booking.call.map(Call::name));
            query = query.bind(booking.team_id).bind(shared).bind(booking.team_id.map(|_| visit.user_id())).bind(booking.host_name.expose()).bind(booking.lead_id);
        }
        query.execute(&mut **tx).await.map_err(hide)?;
        let (mut events, mut calendars) = (vec![], vec![]);
        if let Some(event) = event {
            write_event(tx, ws, event).await?;
            events.push(event.id);
            calendars.push(event.calendar_id);
        }
        if let Some(gone) = gone {
            delete_event(tx, ws, gone.id, gone.version).await?;
            sync::meant(tx, ws, &[gone.id], true).await?;
            events.push(gone.id);
        }
        sync::touch(tx, ws, &events, &calendars).await?;
        // Last, so it does not wait like changes in the calendar.
        plan(tx, visit, booking.id).await
    }
}

pub(crate) fn status_word(status: Status) -> &'static str {
    match status {
        Status::Pending => "pending",
        Status::Accepted => "accepted",
        Status::Declined => "declined",
        Status::Cancelled => "cancelled",
    }
}

async fn page(tx: &mut Tx, ws: Uuid) -> Result<Option<Page>, Error> {
    let row = sqlx::query("select handle, name, ignored, notify, lang from booking_page where workspace_id = $1").bind(ws).fetch_optional(&mut **tx).await.map_err(hide)?;
    row.map(|row| Ok(Page { handle: row.try_get("handle")?, name: text(&row, "name")?, ignored: row.try_get("ignored")?, notify: row.try_get("notify")?, lang: lang(row.try_get("lang")?) })).transpose().map_err(hide)
}

pub(crate) async fn save_schedule(tx: &mut Tx, ws: Uuid, schedule: &Schedule) -> Result<(), Error> {
    let save = sqlx::query(
        "insert into booking_schedule (workspace_id, id, name, tz, weekly, days, home) values ($1, $2, $3, $4, $5, $6, $7)
         on conflict (workspace_id, id) do update set name = excluded.name, tz = excluded.tz, weekly = excluded.weekly, days = excluded.days, home = excluded.home",
    );
    let save = save.bind(ws).bind(schedule.id).bind(schedule.name.expose().trim()).bind(&schedule.tz).bind(Json(&schedule.weekly)).bind(Json(&schedule.days)).bind(schedule.home.expose().trim());
    save.execute(&mut **tx).await.map(drop).map_err(hide)
}

pub(crate) async fn schedules(tx: &mut Tx, ws: Uuid) -> Result<Vec<Schedule>, Error> {
    let rows = sqlx::query("select id, name, tz, weekly, days, home from booking_schedule where workspace_id = $1 order by created_at, id").bind(ws).fetch_all(&mut **tx).await.map_err(hide)?;
    let read = |row: &PgRow| Ok(Schedule { id: row.try_get("id")?, name: text(row, "name")?, tz: row.try_get("tz")?, home: text(row, "home")?, weekly: row.try_get::<Json<_>, _>("weekly")?.0, days: row.try_get::<Json<_>, _>("days")?.0 });
    rows.iter().map(read).collect::<Result<_, _>>().map_err(hide)
}

/// With `open` a calendar that takes no changes counts as none, and so does one that cannot make the call of the offer.
pub(crate) async fn offers(tx: &mut Tx, ws: Uuid, open: bool) -> Result<Vec<Offer>, Error> {
    let rows = sqlx::query("select o.offer, o.calendar_id, coalesce(c.read_only, true), case when c.calls then n.provider end from booking_offer o left join calendar c on c.workspace_id = $1 and c.id = o.calendar_id left join connection n on n.workspace_id = $1 and n.id = c.connection_id where o.workspace_id = $1 order by o.created_at, o.id");
    let rows = rows.bind(ws).fetch_all(&mut **tx).await.map_err(hide)?;
    let read = |row: &PgRow| {
        let offer = Offer { calendar_id: row.try_get(1)?, ..row.try_get::<Json<Offer>, _>(0)?.0 };
        let maker: Option<String> = row.try_get(3)?;
        let able = offer.places.iter().filter_map(|place| place.kind.call()).all(|call| maker.as_deref() == Some(maker_of(call)));
        Ok((offer, row.try_get::<bool, _>(2)? || !able))
    };
    let all: Vec<(Offer, bool)> = rows.iter().map(read).collect::<Result<_, _>>().map_err(hide)?;
    Ok(all.into_iter().map(|(offer, fixed)| Offer { calendar_id: offer.calendar_id.filter(|_| !open || !fixed), ..offer }).collect())
}

/// `since` leaves out those that ended before.
async fn bookings(tx: &mut Tx, ws: Uuid, since: Option<DateTime<Utc>>) -> Result<Vec<Booking>, Error> {
    let query = format!("select {BOOKING} from booking b where b.workspace_id = $1 and ($2::timestamptz is null or b.ends_at > $2) order by b.starts_at, b.id");
    let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(ws).bind(since).fetch_all(&mut **tx).await.map_err(hide)?;
    rows.iter().map(to_booking).collect::<Result<_, _>>().map_err(hide)
}

pub(crate) async fn requests(tx: &mut Tx, ws: Uuid) -> Result<i64, Error> {
    let count = sqlx::query("select count(*) from booking where workspace_id = $1 and status = 'pending' and lead_id is null and ends_at > now()").bind(ws);
    Ok(count.fetch_one(&mut **tx).await.map_err(hide)?.get(0))
}

pub(crate) fn heard(row: &PgRow) -> Result<Vec<Heard>, sqlx::Error> {
    Ok(row.try_get::<Json<_>, _>("companions")?.0)
}

pub(crate) fn to_booking(row: &PgRow) -> Result<Booking, sqlx::Error> {
    let status = match row.try_get("status")? {
        "pending" => Status::Pending,
        "accepted" if !row.try_get("gone")? => Status::Accepted,
        "declined" => Status::Declined,
        // Also when someone deleted the event.
        _ => Status::Cancelled,
    };
    let visitor: Visitor = row.try_get::<Json<_>, _>("visitor")?.0;
    // Others were told too, but do not come along any more.
    let reached = heard(row)?.into_iter().filter(|heard| visitor.companions.iter().any(|one| one.email == heard.email));
    let companions = reached.map(|heard| Reached { email: heard.email, undelivered: heard.undelivered, answer: heard.answer }).collect();
    Ok(Booking {
        id: row.try_get("id")?,
        offer_id: row.try_get("offer_id")?,
        title: text(row, "title")?,
        visitor,
        status,
        reason: text(row, "reason")?,
        start: row.try_get("starts_at")?,
        end: row.try_get("ends_at")?,
        event_id: row.try_get("event_id")?,
        undelivered: row.try_get("undelivered")?,
        answer: row.try_get::<Option<&str>, _>("answer")?.map(|answer| match answer {
            "accepted" => Answer::Accepted,
            "tentative" => Answer::Tentative,
            "declined" => Answer::Declined,
            _ => Answer::Open,
        }),
        said: text(row, "said")?,
        place: text(row, "place")?,
        place_by_guest: row.try_get("place_by_guest")?,
        call: row.try_get::<Option<&str>, _>("call")?.and_then(Call::named),
        answers: row.try_get::<Json<_>, _>("answers")?.0,
        companions,
        team_id: row.try_get("team_id")?,
        host_name: text(row, "host_name")?,
        passed_to: text(row, "passed_to")?,
        lead_id: row.try_get("lead_id")?,
    })
}

/// Keeps the time of a booking the same as that of its event. An event that comes back brings its booking back.
pub(crate) async fn follow(tx: &mut Tx, ws: Uuid, event: Uuid, when: &When, linked: bool) -> Result<(), Error> {
    let midnight = |day: chrono::NaiveDate| day.and_time(NaiveTime::MIN).and_utc();
    let (start, end) = match when {
        When::AllDay { start, end } => (midnight(*start), midnight(*end)),
        When::Timed { .. } => moments(when).ok_or(Error::Invalid)?,
    };
    let follow = sqlx::query("update booking set starts_at = $3, ends_at = $4, gone_at = null, by_guest = false, by_team = false
         where workspace_id = $1 and event_id = $2 and status = 'accepted' and (starts_at <> $3 or ends_at <> $4 or gone_at is not null)");
    follow.bind(ws).bind(event).bind(start).bind(end).execute(&mut **tx).await.map_err(hide)?;
    // The place may be another one too. Whoever drags an event around is not done at once.
    post(tx, ws, event, if linked { 0 } else { 60 }).await
}

/// Someone deleted the event.
pub(crate) async fn gone(tx: &mut Tx, ws: Uuid, event: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("update booking set gone_at = now(), by_guest = false, by_team = false where workspace_id = $1 and event_id = $2 and status = 'accepted' and gone_at is null");
    if gone.bind(ws).bind(event).execute(&mut **tx).await.map_err(hide)?.rows_affected() == 0 {
        return Ok(());
    }
    // It may only be on its way to another calendar, or come back with an undo.
    post(tx, ws, event, 300).await
}

async fn post(tx: &mut Tx, ws: Uuid, event: Uuid, seconds: i32) -> Result<(), Error> {
    let post = sqlx::query(
        "insert into booking_job (workspace_id, booking_id, user_id, due_at)
         select b.workspace_id, b.id, coalesce(b.user_id, p.user_id), now() + $3 * interval '1 second' from booking b left join booking_page p using (workspace_id)
         where b.workspace_id = $1 and b.event_id = $2 and b.status = 'accepted' and coalesce(b.user_id, p.user_id) is not null
           -- The others follow also when it moved to a time that is over.
           and (b.ends_at > now() or b.lead_id is null and b.host_name <> '')
         on conflict (workspace_id, booking_id) do update set due_at = excluded.due_at, failures = 0",
    );
    post.bind(ws).bind(event).bind(seconds).execute(&mut **tx).await.map(drop).map_err(hide)
}

pub(crate) fn lang(tag: &str) -> Lang {
    Lang::try_from(tag.to_owned()).unwrap_or_default()
}

/// Bookings whose event is now another one here: it moved to another calendar at the provider, or the account was connected anew.
pub(crate) async fn find_again(tx: &mut Tx, ws: Uuid) -> Result<(), Error> {
    let learn = sqlx::query(
        "update booking b set uid = substring(r.raw from '\\nUID:([^\\r\\n]+)') from remote r
         where b.workspace_id = $1 and b.status = 'accepted' and b.ends_at > now() and b.gone_at is null
           and r.workspace_id = $1 and r.event_id = b.event_id and r.raw is not null and b.uid is distinct from substring(r.raw from '\\nUID:([^\\r\\n]+)')",
    );
    learn.bind(ws).execute(&mut **tx).await.map_err(hide)?;
    let found = sqlx::query(
        "update booking b set event_id = e.id from remote r join event e on e.workspace_id = $1 and e.id = r.event_id
         where b.workspace_id = $1 and b.status = 'accepted' and b.ends_at > now() and b.uid is not null
           and not exists (select 1 from event o where o.workspace_id = $1 and o.id = b.event_id)
           and r.workspace_id = $1 and substring(r.raw from '\\nUID:([^\\r\\n]+)') = b.uid
         returning e.id, e.time",
    );
    for row in found.bind(ws).fetch_all(&mut **tx).await.map_err(hide)? {
        follow(tx, ws, row.get(0), &row.get::<Json<When>, _>(1).0, false).await?;
    }
    Ok(())
}
