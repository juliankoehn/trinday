-- A team offers appointments that its members take in turns.
-- The page of a team belongs to no single person. People and teams share the names.
alter table booking_page alter column user_id drop not null;

create table team_offer (
  workspace_id uuid not null references workspace on delete cascade,
  id uuid not null,
  slug text not null,
  offer jsonb not null,
  -- Who takes it, and by what rules.
  who jsonb not null,
  -- Since when each of them takes part, so that nobody has to catch up with the others.
  since jsonb not null default '{}',
  created_at timestamptz not null default now(),
  primary key (workspace_id, id),
  unique (workspace_id, slug)
);
alter table team_offer enable row level security;
alter table team_offer force row level security;
create policy own on team_offer using (workspace_id = app_workspace());

-- What a member lets the team use. It lies in their own workspace and goes with the membership.
create table team_seat (
  workspace_id uuid not null references workspace on delete cascade,
  team_id uuid not null,
  user_id uuid not null,
  schedule_id uuid,
  calendar_id uuid,
  -- Since when they can be booked. Nobody has to catch up with what the others got before.
  ready_at timestamptz not null default now(),
  primary key (workspace_id, team_id),
  foreign key (team_id, user_id) references membership (workspace_id, user_id) on delete cascade,
  foreign key (workspace_id, schedule_id) references booking_schedule on delete set null (schedule_id),
  foreign key (workspace_id, calendar_id) references calendar on delete set null (calendar_id)
);
create index on team_seat (team_id, user_id);
alter table team_seat enable row level security;
alter table team_seat force row level security;
create policy own on team_seat using (workspace_id = app_workspace());
-- Only ids. What is behind them stays closed.
create policy team on team_seat for select using (team_id = app_workspace());

-- A booking lies with whoever takes it, so that their calendar stays the truth. The team may read it.
alter table booking
  add column team_id uuid references workspace on delete set null,
  add column team_offer_id uuid,
  -- Whose workspace it is. Otherwise the page says so.
  add column user_id uuid,
  -- What the team called them, for when they are gone.
  add column host_name text not null default '',
  -- Who has it now. This one is only a note.
  add column passed_to text not null default '',
  -- Someone else of the team decided about it, so whoever has it has to hear of it.
  add column by_team boolean not null default false,
  -- When whoever has it got it.
  add column given_at timestamptz not null default now();
create index on booking (team_id) where team_id is not null;
create policy team on booking for select using (team_id = app_workspace());
