-- What the user pays for. Only asked for on a server with plans.
alter table workspace add column plan text not null default 'personal' check (plan in ('personal', 'pro', 'team'));
