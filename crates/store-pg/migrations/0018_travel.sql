-- The address the user sets out from during these hours.
alter table booking_schedule add column home text not null default '';
