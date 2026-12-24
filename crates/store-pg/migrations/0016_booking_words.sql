alter table booking
  -- What the visitor wrote and the user has not been mailed yet.
  add column unsaid text not null default '',
  -- The last mail that was dealt with, as the mailbox may show it again.
  add column last_mail text;
