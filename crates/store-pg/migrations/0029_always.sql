-- Several people of a team at the same appointment. Whoever leads it has the booking of the guest, each of the others one that follows it.
alter table booking add column lead_id uuid;
create index on booking (lead_id) where lead_id is not null;
-- Whoever knows the booking that leads finds the others, also when the team is gone.
create policy beside on booking for select using (lead_id = nullif(current_setting('app.lead', true), '')::uuid);
