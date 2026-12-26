-- How the booking page of a person or a team looks to guests.
create table booking_brand (
  workspace_id uuid primary key references workspace on delete cascade,
  color text,
  -- Without the note that the page is made with Trinday.
  plain boolean not null default false,
  logo bytea,
  cover bytea
);
alter table booking_brand enable row level security;
alter table booking_brand force row level security;
create policy own on booking_brand using (workspace_id = app_workspace());
