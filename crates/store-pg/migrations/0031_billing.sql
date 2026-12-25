-- What a workspace has paid for or tries. `workspace.plan` stays as what the owner of the server gives away.
-- Not in `workspace` itself, because every change of a team writes that row, and the two would get in each other's way.
create table billing (
  workspace_id uuid primary key references workspace on delete cascade,
  trial_until timestamptz,
  -- Who pays, as the payment service calls them. No name and no address is kept here.
  customer text unique,
  subscription text,
  yearly boolean not null default false,
  seats bigint not null default 0,
  period_end timestamptz,
  ending boolean not null default false,
  failed boolean not null default false,
  -- Since when payments fail. A new period with another unpaid invoice does not start the time anew.
  late_since timestamptz,
  -- Later than the paid period, so a late message locks nobody out.
  paid_until timestamptz
);
alter table billing enable row level security;
alter table billing force row level security;
create policy own on billing using (workspace_id = app_workspace());
-- What a team paid for counts for everyone in it.
create policy member on billing for select
  using (exists (select 1 from membership m where m.workspace_id = billing.workspace_id and m.user_id = app_user_id()));
-- Messages of the payment service only name the customer.
create policy payer on billing for select using (customer = nullif(current_setting('app.customer', true), ''));

-- Everyone can try a paid plan once.
alter table app_user add column tried_at timestamptz;

-- Workspaces to compare with the payment service. Only ids and times. Rows are added and removed, so a change of a team
-- never waits for one. No reference, because the workspace can be gone by then.
create table billing_job (
  id bigint generated always as identity primary key,
  workspace_id uuid not null,
  due_at timestamptz not null default now(),
  failures integer not null default 0
);
create index on billing_job (due_at);
create index on billing_job (workspace_id);

-- Customers whose workspace is gone. The payment service still has to forget them, which ends what they pay for.
create table billing_ending (
  customer text primary key,
  due_at timestamptz not null default now(),
  failures integer not null default 0
);

-- Here and not in the server, so no way of deleting something can forget it.
create function end_billing() returns trigger language plpgsql as $$
begin
  if old.customer is not null then
    insert into billing_ending (customer) values (old.customer) on conflict do nothing;
  end if;
  return null;
end $$;
create trigger ended after delete on billing for each row execute function end_billing();

-- A team pays for everyone in it.
create function count_seats() returns trigger language plpgsql as $$
declare
  team uuid := case when tg_op = 'DELETE' then old.workspace_id else new.workspace_id end;
begin
  insert into billing_job (workspace_id) select team where exists (select 1 from billing where workspace_id = team and customer is not null);
  return null;
end $$;
create trigger seats after insert or delete on membership for each row execute function count_seats();
