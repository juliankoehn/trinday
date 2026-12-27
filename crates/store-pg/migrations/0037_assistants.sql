-- Programs with an AI that a user let in. Every secret is only stored as its hash.
create table assistant (
  id uuid primary key,
  workspace_id uuid not null references workspace on delete cascade,
  user_id uuid not null references app_user on delete cascade,
  name text not null,
  -- The whole identity the program came with, and where its answer goes.
  client text not null,
  redirect text not null,
  rights text[] not null,
  -- For the one time that the program fetches its keys.
  proof text,
  code bytea unique,
  token bytea unique,
  token_until timestamptz,
  refresh bytea unique,
  -- The refresh key before that one, in case its answer got lost.
  spent bytea unique,
  -- What all refresh keys start with, so an old one is known as such, and what the next ones are made of.
  family bytea unique,
  seed bytea not null default uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid()),
  turned_at timestamptz,
  created_at timestamptz not null default now(),
  used_at timestamptz,
  -- Then it is out, unless it comes back before.
  until timestamptz not null
);
create index on assistant (workspace_id);
alter table assistant enable row level security;
alter table assistant force row level security;
create policy own on assistant using (workspace_id = app_workspace());
-- For whoever holds one of its secrets, and nobody knows yet whose it is.
create policy held on assistant for select using (sha256(convert_to(nullif(current_setting('app.assistant', true), ''), 'UTF8')) in (code, token, family));
create policy over on assistant using (until < now() and current_setting('app.tidy', true) = 'on');
