-- What the user keeps without a paid plan. Whether anything pauses follows from this and the plan each time it is read, so nothing
-- has to be switched back. No reference: a choice that is gone counts as none.
create table plan_choice (
  workspace_id uuid primary key references workspace on delete cascade,
  offer_id uuid,
  source_id uuid,
  target_id uuid
);
alter table plan_choice enable row level security;
alter table plan_choice force row level security;
create policy own on plan_choice using (workspace_id = app_workspace());

-- The server looks at plans of all users, so these have no row-level security and hold nothing but ids and times. No references,
-- because whoever it is about can be gone by then. `owner_id` is a user, or a team when `team` is set.

-- Whose plan to look at, because it changed or is about to end. Rows are only added and removed, so nothing waits for one.
create table plan_look (
  id bigint generated always as identity primary key,
  owner_id uuid not null,
  team boolean not null,
  due_at timestamptz not null default now(),
  failures integer not null default 0
);
create index on plan_look (due_at);
create index on plan_look (owner_id);

-- How it was at the last look.
create table plan_seen (
  owner_id uuid primary key,
  paid boolean not null,
  failed boolean not null,
  -- The end that was announced already.
  told timestamptz
);

-- Mail about the end of a plan. `until` is the end that is announced, and empty when it is over.
create table plan_note (
  id bigint generated always as identity primary key,
  owner_id uuid not null,
  team boolean not null,
  reader_id uuid not null,
  until timestamptz,
  due_at timestamptz not null default now(),
  failures integer not null default 0
);
create index on plan_note (due_at);

-- When this server began to have plans. Whoever was there before got some days to try them.
create table plan_start (started_at timestamptz not null default now());

-- Here and not in the server, so no way of changing a plan can forget it. The plan of a team counts for everyone in it.
create function look_at_plan(workspace uuid) returns void language sql as $$
  insert into plan_look (owner_id, team)
    select user_id, false from membership where workspace_id = workspace
    union all select id, true from workspace w where w.id = workspace and w.kind = 'team';
$$;
create function billing_changed() returns trigger language plpgsql as $$
begin
  if tg_op = 'INSERT' or (old.trial_until, old.paid_until, old.ending, old.failed, old.subscription) is distinct from (new.trial_until, new.paid_until, new.ending, new.failed, new.subscription) then
    perform look_at_plan(new.workspace_id);
  end if;
  return null;
end $$;
create trigger looked_at after insert or update on billing for each row execute function billing_changed();
create function plan_given() returns trigger language plpgsql as $$
begin
  perform look_at_plan(new.id);
  return null;
end $$;
create trigger looked_at after update on workspace for each row when (old.plan is distinct from new.plan) execute function plan_given();
create function team_joined() returns trigger language plpgsql as $$
declare
  one membership := case when tg_op = 'DELETE' then old else new end;
begin
  if one.team then
    insert into plan_look (owner_id, team) values (one.user_id, false);
  end if;
  return null;
end $$;
create trigger looked_at after insert or delete on membership for each row execute function team_joined();

-- Nothing of whoever is gone stays behind.
create function forget_plan() returns trigger language plpgsql as $$
begin
  delete from plan_look where owner_id = old.id;
  delete from plan_seen where owner_id = old.id;
  delete from plan_note where owner_id = old.id or reader_id = old.id;
  return null;
end $$;
create trigger forgotten after delete on app_user for each row execute function forget_plan();
create trigger forgotten after delete on workspace for each row execute function forget_plan();
