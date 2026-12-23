-- Deleted accounts. Keeps tokens from before the deletion from creating the account anew.
create table erasure (
  issuer text not null,
  subject text not null,
  erased_at timestamptz not null default now(),
  -- The sign-in at the provider still has to go.
  pending boolean not null,
  primary key (issuer, subject)
);
