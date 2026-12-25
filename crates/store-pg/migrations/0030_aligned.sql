-- Without a mailbox nobody takes these jobs away, but the others at an appointment follow all the same. This is the `due_at` that was seen to.
alter table booking_job add column aligned_at timestamptz;
