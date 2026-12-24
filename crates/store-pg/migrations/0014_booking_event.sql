-- A booking keeps its own time and only ends when someone deletes its event. A calendar that is disconnected takes the
-- event with it, but not the appointment.
alter table booking
  add column gone_at timestamptz,
  -- The UID of the event at the provider. It stays when the event moves to another calendar there, and our id does not.
  add column uid text;
update booking b set gone_at = now()
where b.status = 'accepted' and not exists (select 1 from event e where e.workspace_id = b.workspace_id and e.id = b.event_id);
create index on booking (workspace_id, event_id);
