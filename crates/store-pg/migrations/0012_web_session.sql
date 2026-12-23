-- Sign-ins in a browser. Only the hash of the cookie is stored, and no token of the sign-in service.
create table web_session (
  key bytea primary key,
  issuer text not null,
  subject text not null,
  name text,
  email text,
  -- When the sign-in service vouched for the user, for comparing with a deletion.
  issued_at bigint not null,
  expires_at timestamptz not null
);
create index on web_session (issuer, subject);
