-- Others can book time with a user.
create table booking_page (
  workspace_id uuid primary key references workspace on delete cascade,
  user_id uuid not null references app_user on delete cascade,
  handle text not null unique,
  name text not null,
  -- Calendars that do not make the user busy.
  ignored uuid[] not null default '{}'
);

create table booking_schedule (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  name text not null,
  tz text not null,
  weekly jsonb not null,
  days jsonb not null,
  created_at timestamptz not null default now(),
  primary key (workspace_id, id)
);

create table booking_offer (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  slug text not null,
  -- How it is meant, apart from what other rows are named in.
  offer jsonb not null,
  schedule_id uuid not null,
  calendar_id uuid,
  created_at timestamptz not null default now(),
  primary key (workspace_id, id),
  unique (workspace_id, slug),
  foreign key (workspace_id, schedule_id) references booking_schedule,
  foreign key (workspace_id, calendar_id) references calendar on delete set null (calendar_id)
);

create table booking (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  offer_id uuid,
  -- The visitor has the secret, this is its hash.
  key bytea not null unique,
  title text not null,
  visitor jsonb not null,
  status text not null,
  reason text not null default '',
  starts_at timestamptz not null,
  ends_at timestamptz not null,
  -- The event is what counts. Without it an accepted booking is off.
  event_id uuid,
  created_at timestamptz not null default now(),
  primary key (workspace_id, id),
  foreign key (workspace_id, offer_id) references booking_offer on delete set null (offer_id)
);
create index on booking (workspace_id, ends_at);

alter table booking_page enable row level security;
alter table booking_page force row level security;
create policy own on booking_page using (workspace_id = app_workspace());
-- A visitor finds the one page they name, and the one booking they hold the secret of.
create policy named on booking_page for select using (handle = current_setting('app.handle', true));

alter table booking_schedule enable row level security;
alter table booking_schedule force row level security;
create policy own on booking_schedule using (workspace_id = app_workspace());

alter table booking_offer enable row level security;
alter table booking_offer force row level security;
create policy own on booking_offer using (workspace_id = app_workspace());

alter table booking enable row level security;
alter table booking force row level security;
create policy own on booking using (workspace_id = app_workspace());
create policy held on booking for select using (key = sha256(convert_to(nullif(current_setting('app.booking', true), ''), 'UTF8')));
