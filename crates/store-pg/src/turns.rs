use std::collections::BTreeMap;

use app::booking::{Booking, By, Entry, Visit};
use app::post::Told;
use app::team::{Role, Seat, Team};
use app::turns::{Chosen, Colleague, Command, Face, Given, Mate, Person, Problem, Shared, Shop, Standing, TeamBooking, TeamPage, TeamSetup, TurnStore};
use app::{Error, sync::maker_of};
use chrono::{DateTime, Utc};
use domain::share::{MOST_HOSTS, Who};
use domain::{Call, Offer, Schedule};
use sqlx::Row;
use sqlx::types::Json;
use uuid::Uuid;

use crate::booking::{BOOKING, lang, save_schedule, schedules, status_word, to_booking};
use crate::post::{plan, plan_reminders};
use crate::team::{enter, open_of};
use crate::vault::{open, seal};
use crate::{PgStore, Tx, delete_event, hide, sync, text, write_event};

type Since = BTreeMap<Uuid, DateTime<Utc>>;

/// Everything after this happens in that workspace.
pub(crate) async fn step_into(tx: &mut Tx, workspace: Uuid) -> Result<(), Error> {
    sqlx::query("select set_config('app.workspace_id', $1, true)").bind(workspace.to_string()).execute(&mut **tx).await.map(drop).map_err(hide)
}

/// The same as whoever that workspace belongs to.
pub(crate) async fn act_as(tx: &mut Tx, visit: Visit) -> Result<(), Error> {
    sqlx::query("select set_config('app.user_id', $1, true)").bind(visit.user_id().to_string()).execute(&mut **tx).await.map_err(hide)?;
    step_into(tx, visit.workspace_id()).await
}

async fn offers(tx: &mut Tx, team: Uuid) -> Result<Vec<Shared>, Error> {
    let rows = sqlx::query("select offer, who, since from team_offer where workspace_id = $1 order by created_at, id").bind(team).fetch_all(&mut **tx).await.map_err(hide)?;
    let read = |row: &sqlx::postgres::PgRow| Ok(Shared { offer: row.try_get::<Json<Offer>, _>(0)?.0, who: row.try_get::<Json<Who>, _>(1)?.0, since: row.try_get::<Json<Since>, _>(2)?.0, team });
    rows.iter().map(read).collect::<Result<_, _>>().map_err(hide)
}

/// How the team looks, seen from inside of it. Nothing for someone who does not belong to it.
async fn face(tx: &mut Tx, team: Uuid, user: Uuid) -> Result<Option<Face>, Error> {
    let find = sqlx::query("select w.name, m.name as person, p.handle from membership m join workspace w on w.id = m.workspace_id left join booking_page p on p.workspace_id = w.id where m.workspace_id = $1 and m.user_id = $2 and w.kind = 'team'");
    let Some(row) = find.bind(team).bind(user).fetch_optional(&mut **tx).await.map_err(hide)? else { return Ok(None) };
    let face = Face { team, name: text(&row, "name").map_err(hide)?, handle: row.get::<Option<String>, _>("handle").unwrap_or_default(), person: text(&row, "person").map_err(hide)? };
    Ok(Some(face))
}

/// The team of a booking, from the workspace it lies in.
pub(crate) async fn face_from(tx: &mut Tx, ws: Uuid, team: Uuid, user: Uuid) -> Result<Option<Face>, Error> {
    step_into(tx, team).await?;
    let found = face(tx, team, user).await?;
    step_into(tx, ws).await?;
    Ok(found)
}

/// The name of a team and the language it writes in, also for those who left it.
pub(crate) async fn sender_from(tx: &mut Tx, ws: Uuid, team: Uuid) -> Result<Option<(domain::Text, Option<String>)>, Error> {
    step_into(tx, team).await?;
    let row = sqlx::query("select w.name, p.lang from workspace w left join booking_page p on p.workspace_id = w.id where w.id = $1 and w.kind = 'team'").bind(team).fetch_optional(&mut **tx).await.map_err(hide)?;
    step_into(tx, ws).await?;
    row.map(|row| Ok((text(&row, "name").map_err(hide)?, row.get("lang")))).transpose()
}

/// The offer of a team, from the workspace of whoever has the booking.
pub(crate) async fn shared_offer(tx: &mut Tx, ws: Uuid, team: Uuid, id: Uuid) -> Result<Option<Offer>, Error> {
    step_into(tx, team).await?;
    let row = sqlx::query("select offer from team_offer where workspace_id = $1 and id = $2").bind(team).bind(id).fetch_optional(&mut **tx).await.map_err(hide)?;
    step_into(tx, ws).await?;
    Ok(row.map(|row| row.get::<Json<Offer>, _>(0).0))
}

struct Chair {
    team: Uuid,
    schedule: Option<Uuid>,
    calendar: Option<Uuid>,
    /// Empty where the provider makes no video calls.
    provider: Option<String>,
    signed_out: bool,
}

/// What someone lets their teams use. Call it in their own workspace.
async fn chairs(tx: &mut Tx, ws: Uuid) -> Result<Vec<Chair>, Error> {
    let rows = sqlx::query(
        "select s.team_id, s.schedule_id, case when c.read_only then null else c.id end, case when c.calls then n.provider end,
           exists (select 1 from connection o join calendar b on b.workspace_id = o.workspace_id and b.connection_id = o.id
             where o.workspace_id = $1 and o.state = 'signIn' and (b.id = s.calendar_id or not b.id = any(coalesce(p.ignored, '{}'))))
         from team_seat s left join booking_page p on p.workspace_id = s.workspace_id
           left join calendar c on c.workspace_id = s.workspace_id and c.id = s.calendar_id
           left join connection n on n.workspace_id = c.workspace_id and n.id = c.connection_id
         where s.workspace_id = $1 order by s.team_id",
    );
    let rows = rows.bind(ws).fetch_all(&mut **tx).await.map_err(hide)?;
    Ok(rows.iter().map(|row| Chair { team: row.get(0), schedule: row.get(1), calendar: row.get(2), provider: row.get(3), signed_out: row.get(4) }).collect())
}

/// Everything of the teams that decides about the time of someone. Ends in their own workspace.
pub(crate) async fn table(tx: &mut Tx, ws: Uuid, user: Uuid) -> Result<(Vec<Standing>, Vec<Offer>, Vec<Schedule>), Error> {
    let (mut seats, mut shared, mut hours) = (vec![], vec![], vec![]);
    for chair in chairs(tx, ws).await? {
        step_into(tx, chair.team).await?;
        if let Some(face) = face(tx, chair.team, user).await? {
            let seat = Standing { face, schedule_id: chair.schedule, calendar_id: chair.calendar, provider: chair.provider, signed_out: chair.signed_out };
            shared.extend(offers(tx, chair.team).await?.iter().map(|one| seat.bind(one)));
            hours.extend(schedules(tx, chair.team).await?);
            seats.push(seat);
        }
    }
    step_into(tx, ws).await?;
    Ok((seats, shared, hours))
}

/// Notes since when each of them takes part. Who is new does not have to catch up.
async fn since(tx: &mut Tx, team: Uuid, who: &Who, before: Option<&Shared>) -> Result<Since, Error> {
    let rows = sqlx::query("select user_id, joined_at, now() from membership where workspace_id = $1 order by joined_at, user_id").bind(team).fetch_all(&mut **tx).await.map_err(hide)?;
    let members: BTreeMap<Uuid, (DateTime<Utc>, DateTime<Utc>)> = rows.iter().map(|row| (row.get(0), (row.get(1), row.get(2)))).collect();
    let known = who.hosts.iter().all(|turn| members.contains_key(&turn.id));
    if !known || who.everyone && members.len() > MOST_HOSTS {
        return Err(Error::Invalid);
    }
    let start = |id: Uuid, joined, now| match before {
        // Those who joined since the last time took part from that day on.
        Some(before) if before.who.turn(id).is_some() => before.since.get(&id).copied().unwrap_or(joined),
        _ => now,
    };
    Ok(members.into_iter().filter(|(id, _)| who.turn(*id).is_some()).map(|(id, (joined, now))| (id, start(id, joined, now))).collect())
}

impl TurnStore for PgStore {
    async fn team_setup(&self, seat: Seat, workspace: Uuid) -> Result<TeamSetup, Error> {
        let (team, user, admin) = (seat.team_id(), seat.user_id(), seat.role() == Role::Admin);
        let mut tx = self.begin(user, team).await?;
        let row = sqlx::query("select w.name, p.handle, p.lang from workspace w left join booking_page p on p.workspace_id = w.id where w.id = $1").bind(team);
        let row = row.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let page = row.get::<Option<String>, _>("handle").map(|handle| TeamPage { handle, lang: lang(row.get("lang")) });
        let name = text(&row, "name").map_err(hide)?;
        let (hours, all) = (schedules(&mut tx, team).await?, offers(&mut tx, team).await?);
        let members = sqlx::query(
            "select m.user_id, m.name, s.workspace_id from membership m left join team_seat s on s.team_id = m.workspace_id and s.user_id = m.user_id where m.workspace_id = $1 order by m.joined_at, m.user_id",
        );
        let members = members.bind(team).fetch_all(&mut *tx).await.map_err(hide)?;
        // Administrators see every appointment once, from whoever leads it.
        let query = format!(
            "select {BOOKING}, b.user_id, coalesce(m.name, b.host_name) as host,
               (select coalesce(jsonb_agg(jsonb_build_object('id', x.id, 'hostId', x.user_id, 'host', coalesce(n.name, x.host_name)) order by x.lead_id is not null, x.given_at, x.id), '[]')
                from booking x left join membership n on n.workspace_id = $1 and n.user_id = x.user_id
                where x.team_id = $1 and x.id <> b.id and coalesce(x.lead_id, x.id) = coalesce(b.lead_id, b.id) and (x.status = 'pending' or x.status = 'accepted' and x.gone_at is null)) as mates
             from booking b left join membership m on m.workspace_id = $1 and m.user_id = b.user_id
             where b.team_id = $1 and (case when $2 then b.lead_id is null else b.user_id = $3 end) order by b.starts_at, b.id"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(team).bind(admin).bind(user).fetch_all(&mut *tx).await.map_err(hide)?;
        let read = |row| {
            // Which event it is only concerns whoever has it.
            Ok(TeamBooking { booking: Booking { event_id: None, ..to_booking(row)? }, host_id: row.try_get("user_id")?, host: text(row, "host")?, mates: row.try_get::<Json<Vec<Mate>>, _>("mates")?.0 })
        };
        let bookings = rows.iter().map(read).collect::<Result<_, sqlx::Error>>().map_err(hide)?;
        let mut people = vec![];
        for row in &members {
            let (id, own): (Uuid, Option<Uuid>) = (row.get(0), row.get(2));
            let you = id == user;
            let (mut problems, mut calls) = (vec![], vec![]);
            if admin || you {
                let chair = match own {
                    Some(own) => {
                        step_into(&mut tx, own).await?;
                        chairs(&mut tx, own).await?.into_iter().find(|chair| chair.team == team)
                    }
                    None => None,
                };
                if chair.as_ref().is_none_or(|chair| chair.schedule.is_none()) {
                    problems.push(Problem::Hours);
                }
                if chair.as_ref().is_none_or(|chair| chair.calendar.is_none()) {
                    problems.push(Problem::Calendar);
                }
                if chair.as_ref().is_some_and(|chair| chair.signed_out) {
                    problems.push(Problem::SignIn);
                }
                let provider = chair.and_then(|chair| chair.provider);
                calls.extend([Call::Meet, Call::Teams].into_iter().filter(|call| provider.as_deref() == Some(maker_of(*call))));
            }
            people.push(Colleague { id, name: text(row, "name").map_err(hide)?, you, problems, calls });
        }
        step_into(&mut tx, workspace).await?;
        let own = sqlx::query("select schedule_id, calendar_id from team_seat where workspace_id = $1 and team_id = $2").bind(workspace).bind(team);
        let own = own.fetch_optional(&mut *tx).await.map_err(hide)?.map_or(Chosen::default(), |row| Chosen { schedule_id: row.get(0), calendar_id: row.get(1) });
        Ok(TeamSetup { team: Team { id: team, name, role: seat.role() }, page, schedules: hours, offers: all, people, seat: own, bookings, mail: false, paused: false, until: None })
    }

    async fn set_team_up(&self, seat: Seat, workspace: Uuid, command: &Command) -> Result<(), Error> {
        let (team, user) = (seat.team_id(), seat.user_id());
        let mut tx = self.begin(user, team).await?;
        if let Command::Sit { schedule_id, calendar_id } = command {
            step_into(&mut tx, workspace).await?;
            if let Some(calendar) = calendar_id {
                let known = sqlx::query("select read_only from calendar where workspace_id = $1 and id = $2").bind(workspace).bind(calendar).fetch_optional(&mut *tx).await.map_err(hide)?;
                if known.ok_or(Error::NotFound)?.get(0) {
                    return Err(Error::Invalid);
                }
            }
            let sit = sqlx::query(
                "insert into team_seat (workspace_id, team_id, user_id, schedule_id, calendar_id) values ($1, $2, $3, $4, $5)
                 on conflict (workspace_id, team_id) do update set schedule_id = excluded.schedule_id, calendar_id = excluded.calendar_id,
                   ready_at = case when team_seat.calendar_id is null or team_seat.schedule_id is null and excluded.schedule_id is not null then now() else team_seat.ready_at end",
            );
            sit.bind(workspace).bind(team).bind(user).bind(schedule_id).bind(calendar_id).execute(&mut *tx).await.map_err(hide)?;
            return tx.commit().await.map_err(hide);
        }
        enter(&mut tx, team).await?;
        // The check was a moment ago.
        let admin = sqlx::query("select 1 from membership where workspace_id = $1 and user_id = $2 and role = 'admin'").bind(team).bind(user);
        admin.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::Stale)?;
        match command {
            Command::SavePage { page } => {
                let save = sqlx::query(
                    "insert into booking_page (workspace_id, user_id, handle, name, lang) values ($1, null, $2, '', $3)
                     on conflict (workspace_id) do update set handle = excluded.handle, lang = excluded.lang",
                );
                save.bind(team).bind(&page.handle).bind(page.lang.as_str()).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::SaveSchedule { schedule } => save_schedule(&mut tx, team, schedule).await?,
            Command::DeleteSchedule { id } => {
                if offers(&mut tx, team).await?.iter().any(|shared| shared.who.schedule_id == Some(*id)) {
                    return Err(Error::Invalid);
                }
                sqlx::query("delete from booking_schedule where workspace_id = $1 and id = $2").bind(team).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::SaveOffer { shared: next, was } => {
                let stored = offers(&mut tx, team).await?.into_iter().find(|shared| shared.offer.id == next.offer.id);
                if let Some(was) = was {
                    if !stored.as_ref().is_some_and(|stored| stored.offer == was.offer && stored.who == was.who) {
                        return Err(Error::Refused);
                    }
                }
                if let Some(id) = next.who.schedule_id {
                    let known = sqlx::query("select 1 from booking_schedule where workspace_id = $1 and id = $2").bind(team).bind(id);
                    known.fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
                }
                let since = since(&mut tx, team, &next.who, stored.as_ref()).await?;
                let save = sqlx::query(
                    "insert into team_offer (workspace_id, id, slug, offer, who, since) values ($1, $2, $3, $4, $5, $6)
                     on conflict (workspace_id, id) do update set slug = excluded.slug, offer = excluded.offer, who = excluded.who, since = excluded.since",
                );
                save.bind(team).bind(next.offer.id).bind(&next.offer.slug).bind(Json(&next.offer)).bind(Json(&next.who)).bind(Json(since)).execute(&mut *tx).await.map_err(hide)?;
                if stored.is_some_and(|stored| stored.offer.reminders != next.offer.reminders) {
                    plan_reminders(&mut tx, team, next.offer.id).await?;
                }
            }
            Command::DeleteOffer { id } => {
                sqlx::query("delete from team_offer where workspace_id = $1 and id = $2").bind(team).bind(id).execute(&mut *tx).await.map_err(hide)?;
            }
            Command::Sit { .. } | Command::Accept { .. } | Command::Decline { .. } | Command::Cancel { .. } | Command::HandOver { .. } => return Err(Error::Invalid),
        }
        tx.commit().await.map_err(hide)
    }

    async fn shop(&self, team: Uuid) -> Result<Shop, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        let row = sqlx::query("select name from workspace where id = $1 and kind = 'team'").bind(team).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::NotFound)?;
        let people = sqlx::query("select m.user_id, m.name, greatest(m.joined_at, s.ready_at), s.workspace_id from membership m left join team_seat s on s.team_id = m.workspace_id and s.user_id = m.user_id where m.workspace_id = $1 order by m.joined_at, m.user_id");
        let people = people.bind(team).fetch_all(&mut *tx).await.map_err(hide)?;
        let read = |row: &sqlx::postgres::PgRow| Ok(Person { id: row.try_get(0)?, name: text(row, "name")?, since: row.try_get(2)?, visit: row.try_get::<Option<Uuid>, _>(3)?.map(|own| Visit::to(row.get(0), own)) });
        let people = people.iter().map(read).collect::<Result<_, sqlx::Error>>().map_err(hide)?;
        Ok(Shop { name: text(&row, "name").map_err(hide)?, offers: offers(&mut tx, team).await?, people })
    }

    async fn given(&self, team: Uuid, since: Option<DateTime<Utc>>) -> Result<Vec<Given>, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        let all = sqlx::query(
            "select id, user_id, team_offer_id, starts_at, given_at, lead_id, visitor ->> 'email' as email from booking
             where team_id = $1 and (status = 'pending' or status = 'accepted' and gone_at is null) and ($2::timestamptz is null or starts_at > $2)",
        );
        let rows = all.bind(team).bind(since).fetch_all(&mut *tx).await.map_err(hide)?;
        rows.iter().map(|row| Ok(Given { id: row.get(0), host: row.get(1), offer: row.get(2), start: row.get(3), at: row.get(4), lead: row.get(5), email: text(row, "email").map_err(hide)? })).collect()
    }

    async fn holder(&self, team: Uuid, booking: Uuid) -> Result<Option<Visit>, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        let row = sqlx::query("select user_id, workspace_id from booking where team_id = $1 and id = $2").bind(team).bind(booking).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(row.map(|row| Visit::to(row.get(0), row.get(1))))
    }

    async fn pass(&self, from: Visit, to: Visit, key: Option<&str>, Entry { booking, event, gone, by, .. }: Entry<'_>, left: By) -> Result<(), Error> {
        let (old, new) = (from.workspace_id(), to.workspace_id());
        let mut tx = self.begin(from.user_id(), old).await?;
        let row = sqlx::query("select secret, told, sequence, undelivered, companions, said, unsaid, last_mail, key = sha256(convert_to($3, 'UTF8')) as held from booking where workspace_id = $1 and id = $2");
        let kept = match key {
            Some(key) => key.to_owned(),
            None => {
                let kept = sqlx::query("select secret from booking where workspace_id = $1 and id = $2").bind(old).bind(booking.id).fetch_optional(&mut *tx).await.map_err(hide)?.ok_or(Error::Stale)?;
                let kept = kept.get::<Option<Vec<u8>>, _>(0).ok_or(Error::Storage("a booking has no secret"))?;
                let kept = open(&self.user_key(&mut tx, from.user_id()).await?, booking.id.as_bytes(), &kept).and_then(|key| String::from_utf8(key).ok());
                kept.ok_or(Error::Storage("the secret of a booking cannot be opened"))?
            }
        };
        let key = kept.as_str();
        let row = row.bind(old).bind(booking.id).bind(key).fetch_optional(&mut *tx).await.map_err(hide)?.filter(|row| row.get("held")).ok_or(Error::Stale)?;
        if let Some(gone) = gone {
            delete_event(&mut tx, old, gone.id, gone.version).await?;
            sync::meant(&mut tx, old, &[gone.id], true).await?;
            sync::touch(&mut tx, old, &[gone.id], &[]).await?;
        }
        // The note gets an id and a secret of its own. Nobody has either, so answers and the link lead to the new one.
        let (note, nobodys) = (Uuid::new_v4(), format!("{}{}", Uuid::new_v4(), Uuid::new_v4()));
        let job = sqlx::query("delete from booking_job where workspace_id = $1 and booking_id = $2 returning remind_at").bind(old).bind(booking.id).fetch_optional(&mut *tx).await.map_err(hide)?;
        let remind_at = job.and_then(|job| job.get::<Option<DateTime<Utc>>, _>(0));
        let leave = sqlx::query(
            "update booking set id = $3, key = sha256(convert_to($4, 'UTF8')), secret = null, status = 'cancelled', reason = '', event_id = null, uid = null, by_guest = $6, by_team = $7, passed_to = $5, note_of = team_id, team_id = null, lead_id = null, unsaid = '', companions = '[]'
             where workspace_id = $1 and id = $2",
        );
        leave.bind(old).bind(booking.id).bind(note).bind(nobodys).bind(booking.host_name.expose()).bind(left == By::Guest).bind(left == By::Team).execute(&mut *tx).await.map_err(hide)?;
        plan(&mut tx, from, note).await?;

        act_as(&mut tx, to).await?;
        // Whoever was there too and leads it now has it only once.
        let beside = sqlx::query("delete from booking b where b.workspace_id = $1 and b.lead_id = $2 returning (select e.id from event e where e.workspace_id = $1 and e.id = b.event_id and e.locked is null and e.rule is null), (select e.version from event e where e.workspace_id = $1 and e.id = b.event_id)");
        for row in beside.bind(new).bind(booking.id).fetch_all(&mut *tx).await.map_err(hide)? {
            let Some((id, version)) = row.get::<Option<Uuid>, _>(0).zip(row.get::<Option<i64>, _>(1)) else { continue };
            delete_event(&mut tx, new, id, version).await?;
            sync::meant(&mut tx, new, &[id], true).await?;
            sync::touch(&mut tx, new, &[id], &[]).await?;
        }
        still_in(&mut tx, booking, to).await?;
        let secret = seal(&self.user_key(&mut tx, to.user_id()).await?, booking.id.as_bytes(), key.as_bytes())?;
        let take = sqlx::query(
            "insert into booking (workspace_id, id, status, reason, starts_at, ends_at, event_id, title, visitor, by_guest, key, secret, place, place_by_guest, answers, call, team_id, team_offer_id, user_id, host_name, told, sequence, undelivered, said, unsaid, last_mail, by_team, lead_id, companions)
             values ($1, $2, $3, '', $4, $5, $6, $7, $8, $25, sha256(convert_to($9, 'UTF8')), $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $26, $27, $28)",
        );
        let take = take.bind(new).bind(booking.id).bind(status_word(booking.status)).bind(booking.start).bind(booking.end).bind(booking.event_id).bind(booking.title.expose()).bind(Json(&booking.visitor)).bind(key).bind(secret);
        let take = take.bind(booking.place.expose()).bind(booking.place_by_guest).bind(Json(&booking.answers)).bind(booking.call.map(Call::name)).bind(booking.team_id).bind(booking.offer_id).bind(to.user_id()).bind(booking.host_name.expose());
        // Older versions did not note whom the guest was told about.
        let told = row.get::<Option<Json<Told>>, _>("told").map(|Json(told)| Json(Told { host: told.host.or(Some(from.user_id())), ..told }));
        let take = take.bind(told).bind(row.get::<i32, _>("sequence")).bind(row.get::<bool, _>("undelivered")).bind(row.get::<String, _>("said")).bind(row.get::<String, _>("unsaid")).bind(row.get::<Option<String>, _>("last_mail")).bind(by == By::Guest).bind(by == By::Team).bind(booking.lead_id).bind(row.get::<sqlx::types::JsonValue, _>("companions"));
        take.execute(&mut *tx).await.map_err(hide)?;
        if let Some(event) = event {
            write_event(&mut tx, new, event).await?;
            sync::touch(&mut tx, new, &[event.id], &[event.calendar_id]).await?;
        }
        plan(&mut tx, to, booking.id).await?;
        // What was planned for the guest stays, whoever has it.
        sqlx::query("update booking_job set remind_at = $3 where workspace_id = $1 and booking_id = $2").bind(new).bind(booking.id).bind(remind_at).execute(&mut *tx).await.map_err(hide)?;
        if let Some(lead) = booking.lead_id {
            // The guest hears from whoever leads who else is there now.
            sqlx::query("select set_config('app.answered', $1, true)").bind(lead.to_string()).execute(&mut *tx).await.map_err(hide)?;
            let row = sqlx::query("select user_id, workspace_id from booking where id = $1 and user_id is not null").bind(lead).fetch_optional(&mut *tx).await.map_err(hide)?;
            if let Some(row) = row {
                let leads = Visit::to(row.get(0), row.get(1));
                act_as(&mut tx, leads).await?;
                plan(&mut tx, leads, lead).await?;
            }
        }
        tx.commit().await.map_err(hide)
    }

    async fn open_of(&self, team: Uuid, user: Uuid) -> Result<Vec<Uuid>, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        Ok(open_of(&mut tx, team, user).await?.into_iter().map(|(id, ..)| id).collect())
    }

    async fn heir(&self, team: Uuid, user: Uuid) -> Result<Option<Visit>, Error> {
        let mut tx = self.begin(Uuid::nil(), team).await?;
        // The one `abandon` makes an administrator, if there is none.
        let next = sqlx::query("select user_id from membership where workspace_id = $1 and user_id <> $2 order by role = 'admin' desc, joined_at, user_id limit 1").bind(team).bind(user);
        let Some(next) = next.fetch_optional(&mut *tx).await.map_err(hide)?.map(|row| row.get::<Uuid, _>(0)) else { return Ok(None) };
        sqlx::query("select set_config('app.user_id', $1, true)").bind(next.to_string()).execute(&mut *tx).await.map_err(hide)?;
        let own = sqlx::query("select workspace_id from membership where user_id = $1 and not team").bind(next).fetch_optional(&mut *tx).await.map_err(hide)?;
        Ok(own.map(|row| Visit::to(next, row.get(0))))
    }
}

/// Fails with `NotFound` for someone who no longer belongs to the team of the booking. Until the end of the transaction nobody
/// can remove them. Ends in their own workspace.
pub(crate) async fn still_in(tx: &mut Tx, booking: &Booking, visit: Visit) -> Result<(), Error> {
    let Some(team) = booking.team_id else { return Ok(()) };
    step_into(tx, team).await?;
    let inside = sqlx::query("select 1 from membership where workspace_id = $1 and user_id = $2 for share").bind(team).bind(visit.user_id());
    let inside = inside.fetch_optional(&mut **tx).await.map_err(hide)?;
    step_into(tx, visit.workspace_id()).await?;
    inside.map(drop).ok_or(Error::NotFound)
}
