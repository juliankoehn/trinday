-- Mail about bookings. What someone was last told stands next to the booking, so whatever changes it, they hear about it.
alter table app_user add column email text;
update app_user u set email = (select s.email from web_session s where s.issuer = u.issuer and s.subject = u.subject and s.email is not null order by s.issued_at desc limit 1);

alter table booking_page
  add column notify boolean not null default true,
  add column lang text not null default 'en';

alter table booking
  -- The secret of the visitor, encrypted with the key of the user, for the link in every mail.
  add column secret bytea,
  add column told jsonb,
  add column host_told jsonb,
  add column sequence integer not null default 0,
  -- Whether the last change came from the visitor.
  add column by_guest boolean not null default false,
  add column undelivered boolean not null default false,
  -- What their calendar answered, and what they last wrote.
  add column answer text,
  add column said text not null default '';
-- The id is in our invitations and nowhere public, so only an answer to one names it.
create policy answered on booking for select using (id = nullif(current_setting('app.answered', true), '')::uuid);

-- Bookings someone may have to hear about. Only ids and times, as the server looks for them without a user.
create table booking_job (
  workspace_id uuid not null,
  booking_id uuid not null,
  user_id uuid not null,
  due_at timestamptz not null default now(),
  failures integer not null default 0,
  primary key (workspace_id, booking_id),
  foreign key (workspace_id, booking_id) references booking on delete cascade
);
create index on booking_job (due_at);
