-- A video call that the provider still has to make for the event.
alter table event add column call text check (call in ('meet', 'teams'));
-- What whoever booked chose, for an event that may only come later.
alter table booking add column call text check (call in ('meet', 'teams'));
