-- When the guest is reminded next. The job stays until then, instead of being deleted once everyone was told.
alter table booking_job add column remind_at timestamptz;
